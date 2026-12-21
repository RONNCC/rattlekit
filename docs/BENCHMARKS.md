# Benchmarks

Same-environment comparison of RattleKit, Tauri 2, and Electron using minimal equivalent apps
(one window, one `greet` command, no plugins, shared UI in `bench/ui/`).

Every number below came from one run of [`bench/run.sh`](../bench/run.sh) in a single Linux
container on commit `d38c841`. Cross-OS comparisons and unmeasured claims (including startup
time and the old `cargo bench` micro-benchmarks) have been removed.

## Results (Linux aarch64, same container)

| Metric | RattleKit | Tauri 2 | Electron |
| --- | --- | --- | --- |
| Release binary / packaged app (bytes) | 1,840,216 | 6,362,360 | 292,444,695 |
| Same, MB (10⁶) | 1.84 | 6.36 | 292.44 |
| Clean release build, median (range) of 3 | 42.0 s (36.6–43.9) | 71.1 s (69.7–76.8) | 1.5 s (1.2–1.5) |
| Crates compiled | 153 | 254 | none (prebuilt) |
| Memory, process tree PSS, median (range) of 5 | 265.7 MiB (258.5–267.8) | 266.9 MiB (261.2–270.9) | 243.3 MiB (242.2–244.7) |
| Processes | 3–3 | 3–3 | 6–6 |

Per-run raw values:

- Build seconds: RattleKit `43.9, 36.6, 42.0`; Tauri 2 `71.1, 69.7, 76.8`; Electron `1.5, 1.2, 1.5`.
- Memory PSS (MiB): RattleKit `265.7, 258.5, 267.8, 260.3, 267.7`; Tauri 2 `270.9, 266.9, 267.1, 261.2, 266.6`; Electron `244.7, 242.8, 244.0, 242.2, 243.3`.
- Range overlap:
  - Build time: **none**.
  - Memory (PSS): **RattleKit / Tauri 2** overlap (marked unreliable; treat as parity).

### Where RattleKit loses

- **Memory (PSS):** On Linux under Xvfb, both RattleKit (`265.7 MiB`) and Tauri 2 (`266.9 MiB`)
  use **more** proportional set size memory than Electron (`243.3 MiB`). WebKitGTK's separate
  web and network processes dominate both WebKit apps. (For context, naive summed RSS — which
  double-counts shared pages — was higher for Electron at median `537.0 MiB` vs `439.8 MiB`
  RattleKit and `435.3 MiB` Tauri 2; PSS is the fairer metric.)
- **Incremental/packaging time vs Electron:** Electron does not compile Rust; packaging its
  prebuilt Chromium binary took `1.5 s`, compared with `42.0 s` for a clean RattleKit release
  build (and `71.1 s` for Tauri 2).
- **Ecosystem parity:** This run compares stripped minimal binaries only. Tauri 2 includes a
  broader plugin/tooling ecosystem not exercised by a one-command app.

### Process breakdown (run 1, PSS in MiB)

- **RattleKit** (3 processes): `bench-rattlekit` 79.3, `WebKitWebProcess` 157.1, `WebKitNetworkProcess` 29.3
- **Tauri 2** (3 processes): `bench-tauri` 79.8, `WebKitWebProcess` 161.7, `WebKitNetworkProcess` 29.3
- **Electron** (6 processes): `bench` 81.9, 62.7, 43.8, 26.5, 15.0, 15.0

## Method

- Apps live under [`bench/`](../bench/):
  - [`bench/rattlekit`](../bench/rattlekit) — RattleKit app with `[profile.release] strip = true`.
  - [`bench/tauri`](../bench/tauri) — Tauri 2.13.1 app with `custom-protocol` enabled and the same `[profile.release] strip = true`.
  - [`bench/electron`](../bench/electron) — Electron 45.8.2 app packaged with `@electron/packager` 20.3.1.
  - [`bench/ui`](../bench/ui) — shared frontend copied into Electron before packaging.
- All builds and measurements run inside the container defined by [`bench/Dockerfile`](../bench/Dockerfile)
  via [`bench/measure.py`](../bench/measure.py).
- **Dependencies** are fetched before timing (`cargo fetch` for both Rust apps: `24.3 s` warm;
  `npm ci` for Electron: `1.4 s` warm, plus an untimed Electron pre-build to cache the zip).
- **Build times** are clean release builds (`cargo build --release --offline` with `-j4` into a
  fresh target dir; `@electron/packager` into a fresh output dir). Runs are rotated/interleaved
  across the three apps so background load hits them equally.
- **Artifact size** is the stripped release binary for RattleKit and Tauri 2 (`stat`), and total
  file bytes of the packaged app directory for Electron (excluding directory metadata).
- **Memory** runs under `Xvfb :99 -screen 0 1280x800x24`. Each app gets one discarded warmup
  launch (to populate WebKit/Chromium/font caches), then 5 interleaved measured launches.
  Each launch waits until the app logs `BENCH_GREET world`, sleeps `10 s`, and sums `Pss` from
  `/proc/<pid>/smaps_rollup` across all processes spawned since launch.

## How to rerun

```sh
bench/run.sh
```

Environment overrides: `BASE=<image>`, `JOBS=4`, `BUILD_RUNS=3`, `MEMORY_RUNS=5`, `DOCKER_ARGS=...`.
Outputs are written to `bench/out/results.md` and `bench/out/results.json`.

## Caveats

- **Busy host during this run.** Other jobs shared the machine while measuring.
  Host load at start was `20.73, 12.25, 10.68` (1/5/15 min). Container 1-minute load averages
  recorded before → after each build:
  - RattleKit: `#1 36.9 -> 38.3`, `#2 17.6 -> 14.6`, `#3 14.0 -> 20.2`
  - Tauri 2: `#1 38.3 -> 27.3`, `#2 27.3 -> 17.6`, `#3 20.2 -> 26.9`
  - Electron: `#1 27.3 -> 27.3`, `#2 17.6 -> 17.6`, `#3 14.6 -> 14.0`
  Container 1-minute load averages before → after each memory run:
  - RattleKit: `#1 21.0 -> 18.7`, `#2 11.2 -> 18.0`, `#3 20.6 -> 21.5`, `#4 18.3 -> 15.7`, `#5 8.6 -> 7.3`
  - Tauri 2: `#1 18.7 -> 17.2`, `#2 14.1 -> 13.1`, `#3 21.5 -> 18.3`, `#4 15.7 -> 12.6`, `#5 11.0 -> 9.4`
  - Electron: `#1 17.2 -> 14.1`, `#2 13.1 -> 11.2`, `#3 18.0 -> 20.6`, `#4 12.6 -> 11.0`, `#5 9.4 -> 8.6`
  Interleaving spreads that load across all three apps, and build ranges did not overlap, but
  re-running on an idle machine will give tighter timings.
- **Linux/Xvfb only.** These numbers apply to Linux `aarch64` with WebKitGTK 2.50.6 and a
  software X server. macOS (WKWebView) and Windows (WebView2) were not measured here.
  (WebKit on macOS also uses separate XPC processes rather than running inside the host.)
- **Electron `--no-sandbox`.** Required because the container runs as root.
- **Startup time not measured.** This harness checks size, clean build time, and settled PSS
  memory only.
- **Hot-path micro-benchmarks omitted.** The previous `cargo bench -p rattlekit` table was
  removed because `cargo bench` was not rerun for this update.
- **Version mismatch between `wry` crates.** RattleKit pulled `wry v0.55.1`; Tauri 2.13.1
  pulled `wry v0.58.2`.

## Versions and machine

- Commit: `d38c841`
- Arch / CPUs / RAM: `aarch64`, 16 CPUs, 17.6 GiB
- OS / kernel: Debian GNU/Linux 12 (bookworm), `7.2.12-orbstack-00394-gbecdd6130068`
- Cargo jobs: `4`
- Build runs / memory runs / settle seconds: `3` / `5` / `10`
- `rustc`: `rustc 1.100.1 (20ddd0171 2026-11-25)`
- `cargo`: `cargo 1.100.1 (3acc79c0c 2026-11-05)`
- `webkit2gtk`: `2.50.6`
- `node`: `v22.24.0`
- `tauri`: `tauri v2.13.1`
- `wry` (RattleKit): `wry v0.55.1`
- `wry` (Tauri 2): `wry v0.58.2`
- `electron`: `45.8.2`
- `@electron/packager`: `20.3.1`
