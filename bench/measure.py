"""Build and measure the three bench apps. Runs inside bench/Dockerfile (see run.sh)."""

import json
import os
import platform
import shutil
import signal
import statistics
import subprocess
import time
from pathlib import Path

BENCH = Path(__file__).resolve().parent
OUT = Path("/out")
JOBS = os.environ.get("JOBS", "4")
BUILD_RUNS = int(os.environ.get("BUILD_RUNS", "3"))
MEMORY_RUNS = int(os.environ.get("MEMORY_RUNS", "5"))
SETTLE_SECONDS = 10

APPS = ["rattlekit", "tauri", "electron"]
NAMES = {"rattlekit": "RattleKit", "tauri": "Tauri 2", "electron": "Electron"}
ARCH = {"aarch64": "arm64", "x86_64": "x64"}[platform.machine()]
PACKAGE = Path(f"/tmp/electron-out/bench-linux-{ARCH}")
BINARIES = {
    "rattlekit": Path("/tmp/target-rattlekit/release/bench-rattlekit"),
    "tauri": Path("/tmp/target-tauri/release/bench-tauri"),
    "electron": PACKAGE / "bench",
}


def sh(command, cwd=BENCH, **env):
    result = subprocess.run(
        command, cwd=cwd, shell=True, text=True, env={**os.environ, **env},
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if result.returncode:
        raise SystemExit(f"{command} failed:\n{result.stdout[-5000:]}")
    return result.stdout.strip()


def rotated(run):
    """Interleave: each run starts with a different app, so noise hits all alike."""
    return APPS[run % len(APPS):] + APPS[: run % len(APPS)]


def build(app):
    """Clean release build with every dependency already downloaded."""
    if app == "electron":
        shutil.rmtree(PACKAGE.parent, ignore_errors=True)
        # The local binary, not npx: npx may consult the registry for a version check.
        command = (
            f"./node_modules/.bin/electron-packager . bench "
            f"--platform=linux --arch={ARCH} --out={PACKAGE.parent}"
        )
        cwd, env = BENCH / "electron", {}
    else:
        target = f"/tmp/target-{app}"
        shutil.rmtree(target, ignore_errors=True)
        command = "cargo build --release --offline"
        cwd, env = BENCH / app, {"CARGO_TARGET_DIR": target, "CARGO_BUILD_JOBS": JOBS}
    start = time.monotonic()
    output = sh(command, cwd, **env)
    seconds = time.monotonic() - start
    crates = sum(line.lstrip().startswith("Compiling ") for line in output.splitlines())
    return seconds, crates


def size(app):
    if app != "electron":
        return BINARIES[app].stat().st_size
    return sum(f.lstat().st_size for f in PACKAGE.rglob("*") if not f.is_dir())


def pids():
    return {int(p) for p in os.listdir("/proc") if p.isdigit()}


def memory(pid):
    """(PSS kB, RSS kB, name) of one process, or None once it has exited."""
    try:
        fields = dict(
            line.split(":", 1)
            for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()[1:]
        )
        name = Path(f"/proc/{pid}/comm").read_text().strip()
        return int(fields["Pss"].split()[0]), int(fields["Rss"].split()[0]), name
    except (FileNotFoundError, ProcessLookupError, KeyError):
        return None


def run_app(app):
    log = Path(f"/tmp/{app}.log")
    command = [str(BINARIES[app])]
    if app == "electron":
        command.append("--no-sandbox")  # required when running as root
    # Every process that appears from here on belongs to the app, including
    # helpers that re-parent away from it. Nothing else runs in the container.
    before = pids()
    with log.open("w") as sink:
        child = subprocess.Popen(command, stdout=sink, stderr=sink, start_new_session=True)
    try:
        deadline = time.monotonic() + 60
        while "BENCH_GREET world" not in log.read_text(errors="replace"):
            if child.poll() is not None or time.monotonic() > deadline:
                raise SystemExit(f"{app} never called greet:\n{log.read_text(errors='replace')}")
            time.sleep(0.1)
        time.sleep(SETTLE_SECONDS)
        processes = [m for m in map(memory, pids() - before) if m]
        if child.poll() is not None:
            raise SystemExit(f"{app} exited early:\n{log.read_text(errors='replace')}")
    finally:
        for pid in pids() - before:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        child.wait()
        time.sleep(1)
    return {
        "pss_kb": sum(p[0] for p in processes),
        "rss_sum_kb": sum(p[1] for p in processes),
        "processes": sorted([p[2], p[0]] for p in processes),
    }


def summary(values):
    return statistics.median(values), min(values), max(values)


def overlapping(samples):
    """Pairs of apps whose measured ranges overlap, so their order is not settled."""
    return [
        f"{NAMES[a]} / {NAMES[b]}"
        for i, a in enumerate(APPS)
        for b in APPS[i + 1:]
        if max(min(samples[a]), min(samples[b])) <= min(max(samples[a]), max(samples[b]))
    ]


def main():
    print("fetching dependencies", flush=True)
    installs = {}
    start = time.monotonic()
    sh("cargo fetch", BENCH / "rattlekit")
    sh("cargo fetch", BENCH / "tauri")
    installs["cargo fetch, both Rust apps"] = time.monotonic() - start
    shutil.copytree(BENCH / "ui", BENCH / "electron" / "ui", dirs_exist_ok=True)
    start = time.monotonic()
    sh("npm ci --no-audit --no-fund", BENCH / "electron")
    installs["npm ci, Electron"] = time.monotonic() - start
    build("electron")  # downloads and caches the Electron zip, untimed

    builds = {app: [] for app in APPS}
    crates = {}
    loads = []
    for run in range(BUILD_RUNS):
        for app in rotated(run):
            before = os.getloadavg()[0]
            seconds, compiled = build(app)
            after = os.getloadavg()[0]
            builds[app].append(seconds)
            crates[app] = compiled
            loads.append([app, run + 1, round(before, 1), round(after, 1)])
            print(f"build {run + 1} {app}: {seconds:.1f}s load {before:.1f} -> {after:.1f}", flush=True)

    sizes = {app: size(app) for app in APPS}

    xvfb = subprocess.Popen(
        ["Xvfb", ":99", "-screen", "0", "1280x800x24", "-nolisten", "tcp"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    os.environ["DISPLAY"] = ":99"
    time.sleep(2)
    # One discarded launch per app: the first run creates WebKit/Chromium
    # caches and font caches on disk, which would otherwise hit one app first.
    for app in APPS:
        run_app(app)
    runs = {app: [] for app in APPS}
    for run in range(MEMORY_RUNS):
        for app in rotated(run):
            before = round(os.getloadavg()[0], 1)
            result = run_app(app)
            result["load_before"] = before
            result["load"] = round(os.getloadavg()[0], 1)
            runs[app].append(result)
            print(f"memory {run + 1} {app}: {result['pss_kb'] / 1024:.1f} MiB PSS", flush=True)
    xvfb.kill()

    package_versions = json.loads((BENCH / "electron" / "package.json").read_text())["devDependencies"]
    versions = {
        "commit": os.environ.get("COMMIT", "unknown"),
        "arch": platform.machine(),
        "cpus": os.cpu_count(),
        "cpu_model": next(
            (line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
             if line.startswith("model name")),
            "unknown",
        ),
        "cargo_jobs": JOBS,
        "build_runs": BUILD_RUNS,
        "memory_runs": MEMORY_RUNS,
        "settle_seconds": SETTLE_SECONDS,
        "memory_gib": round(os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / 2**30, 1),
        "os": platform.freedesktop_os_release()["PRETTY_NAME"],
        "kernel": platform.release(),
        "rustc": sh("rustc --version"),
        "cargo": sh("cargo --version"),
        "webkit2gtk": sh("pkg-config --modversion webkit2gtk-4.1"),
        "node": sh("node --version"),
        "tauri": sh("cargo tree --offline --depth 1 --prefix none | grep '^tauri v'", BENCH / "tauri"),
        "wry_rattlekit": sh("cargo tree --offline --prefix none | grep -m1 '^wry v'", BENCH / "rattlekit"),
        "wry_tauri": sh("cargo tree --offline --prefix none | grep -m1 '^wry v'", BENCH / "tauri"),
        **package_versions,
        "host_load_at_start": os.environ.get("HOST_LOAD", ""),
    }

    def row(label, cells):
        return f"| {label} | " + " | ".join(cells) + " |"

    def spread(values, scale, digits, unit):
        median, low, high = (v / scale for v in summary(values))
        return f"{median:.{digits}f} {unit} ({low:.{digits}f}–{high:.{digits}f})"

    pss = {app: [r["pss_kb"] for r in runs[app]] for app in APPS}
    count = {app: [len(r["processes"]) for r in runs[app]] for app in APPS}
    table = [
        row("Metric", [NAMES[a] for a in APPS]),
        row("---", ["---"] * len(APPS)),
        row("Release binary / packaged app (bytes)", [f"{sizes[a]:,}" for a in APPS]),
        row("Same, MB (10^6)", [f"{sizes[a] / 1e6:.2f}" for a in APPS]),
        row(f"Clean release build, median (range) of {BUILD_RUNS}", [spread(builds[a], 1, 1, "s") for a in APPS]),
        row("Crates compiled", [str(crates[a]) if a != "electron" else "none (prebuilt)" for a in APPS]),
        row(f"Memory, process tree PSS, median (range) of {MEMORY_RUNS}", [spread(pss[a], 1024, 1, "MiB") for a in APPS]),
        row("Processes", [f"{min(count[a])}–{max(count[a])}" for a in APPS]),
    ]
    notes = [
        f"Build time ranges overlapping (unreliable): {', '.join(overlapping(builds)) or 'none'}",
        f"Memory ranges overlapping (unreliable): {', '.join(overlapping(pss)) or 'none'}",
        "Build seconds per run: "
        + "; ".join(f"{NAMES[a]} {', '.join(f'{v:.1f}' for v in builds[a])}" for a in APPS),
        "Memory PSS MiB per run: "
        + "; ".join(f"{NAMES[a]} {', '.join(f'{v / 1024:.1f}' for v in pss[a])}" for a in APPS),
        "1-minute load before -> after each build: "
        + "; ".join(f"{a} #{n} {b} -> {c}" for a, n, b, c in loads),
        "1-minute load before -> after each memory run: "
        + "; ".join(
            f"{a} #{n + 1} {r['load_before']} -> {r['load']}"
            for a in APPS for n, r in enumerate(runs[a])
        ),
        "Dependency install, network warm and excluded from build times: "
        + "; ".join(f"{k} {v:.1f} s" for k, v in installs.items()),
        "Electron has no compile step; its build time is packaging a prebuilt Chromium.",
        "Electron was launched with --no-sandbox because it runs as root in the container.",
    ]
    processes = [
        f"- {NAMES[a]} (first run): "
        + ", ".join(f"{name} {kb / 1024:.1f}" for name, kb in runs[a][0]["processes"])
        for a in APPS
    ]
    report = "\n".join(
        table + [""] + notes + ["", "PSS by process, MiB:"] + processes
        + ["", "Versions and machine:"] + [f"- {k}: {v}" for k, v in versions.items()]
    ) + "\n"

    OUT.mkdir(exist_ok=True)
    (OUT / "results.md").write_text(report)
    (OUT / "results.json").write_text(json.dumps(
        {"versions": versions, "sizes": sizes, "builds": builds, "loads": loads,
         "installs": installs, "memory": runs}, indent=1
    ))
    print(report)


if __name__ == "__main__":
    main()
