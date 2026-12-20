# Benchmarks

Artifact size, build time, startup and memory for RattleKit next to Tauri 2 and Electron.
Measured 2026-12-18. Every cell lists where its number came from.

| Metric | RattleKit 0.0.1 (`examples/instrument`) | Tauri 2 (minimal app) | Electron 38.8.6 (minimal app) |
|---|---|---|---|
| App | Instrument demo: 4 commands, live events, embedded UI | Static one-page HTML, no bundler | Same one-page HTML, `loadFile` |
| Artifact size | **2,202,176 B (2.2 MB)** binary, `ls -l target/release/instrument-host` | **6,296,824 B (6.3 MB)** binary, `ls -l target/release/bench-tauri` (Linux arm64, `strip = true`) | **289 MB** package, `du -sh bench-electron-linux-arm64` (`@electron/packager`; 323 MB before pruning dev deps) |
| Cold build time | **10.6 s** clean release build of the host (97 crates compiled, `cargo build --release`, `Finished in 10.57s`) | **35 s** clean release build (`cargo build --release` into an empty target dir, 254 crates compiled) | **38 s** dependency install (`npm install`: 291 MB `electron`) + **6 s** packaging (`@electron/packager`) |
| Startup | **156 ms** to first frame (in-page `performance.now()` after double `requestAnimationFrame`, median of 3: 154/156/162), **366 ms** launch→first frame from outside, median of 5 | **82 ms** to window (median of 3: 79/82/112), `xdotool search --name Bench` under Xvfb | **123 ms** to window (median of 3: 109/123/160), same method under Xvfb |
| RSS, 10 s after launch | **~71.5 MB** (`ps` RSS, median of 3: 71,472/71,472/71,696 kB) | **~150 MB** (median of 3: 150,336/151,976/152,076 kB) | **~566 MB** across the process tree (median of 3: 564,944/566,232/566,608 kB, 12–16 processes) |

### Same-OS check: Linux arm64 (2026-12-19)

The table above compares across OSes. Re-measured on one OS, in the same `rust:1-bookworm` container,
RattleKit's Instrument example against a minimal Tauri 2 app, both under `Xvfb`:

| Metric | RattleKit (Instrument) | Tauri 2 (minimal) |
|---|---|---|
| Host RSS, 10 s | 156 MB | 152 MB |
| WebKit helpers (WebKitWebProcess + network) | +269 MB + 61 MB | +225 MB + 62 MB |
| Whole tree | ~490 MB | ~442 MB |
| Startup to window (`xdotool search --name`) | 98/99/102/98/118 ms | 82 ms (earlier run) |
| Binary | 2.77 MB (`ls -l`) | 10.8 MB unstripped; 6.3 MB stripped |

Reading: on the same OS and webview, memory is within ~10% of Tauri (both pay for WebKitGTK's content
process), so the macOS-vs-Linux RSS comparison in the table above overstates the gap. The binary size
and build time differences hold.

## How each number was produced

RattleKit, on the host (macOS arm64, Apple M3 Max, 16 CPUs, 64 GB):

```sh
cd examples/instrument/host
RATTLEKIT_CONFIG=../rattlekit.json cargo build --release
ls -l target/release/instrument-host
```

The binary embeds the UI. Startup and RSS were probed with an instrumented copy of the example
(`/tmp`, the repo examples untouched): the frontend calls a `probe` command on load, and a `paint`
command after two animation frames. RSS was read with `ps` 10 s after launch.

The workspace builds clean in **9.7 s** (`CARGO_TARGET_DIR=/tmp/... cargo build --release`, 114 crates,
`real 9.77`), producing a 1.3 MB `rattlekit` CLI binary.

Tauri and Electron ran in Docker on the same machine (Linux arm64 containers, `rust:1-bookworm`,
`node:22-bookworm-slim`). Tauri used `libwebkit2gtk-4.1-dev`; Electron used `@electron/packager`
with the prebuilt Electron 38.8.6. Startup and RSS ran under `Xvfb` with `xdotool`.

## Caveats

- **RSS scope.** RattleKit's ~71 MB is the host process, checked on 2026-12-19 (`ps -axo pid,ppid,rss,comm` while
  the app was up): WKWebView runs its content process inside the host process on this macOS version, so no
  helper process was missed. Tauri's ~150 MB was likewise read from a single PID; Electron's ~566 MB sums
  its process tree. A same-OS measurement of all three would be the fair comparison.
- **Cross-OS comparison.** RattleKit runs natively on macOS (WKWebView). Tauri and Electron ran on Linux arm64
  in containers (WebKitGTK 4.1, Chromium). Same machine and CPU class, different OS and webview.
  Tauri and Electron binaries for macOS were not built here.
- **Startup definitions differ.** RattleKit's 156 ms is first frame, measured in the page.
  Tauri/Electron's window times come from `xdotool` seeing the window under a software X server.
  These are not exactly the same event.
- **Build time is cold-start dominated.** Both Rust builds pull the same crate graph from a warm local
  registry, with no network download.

## Hot-path micro-benchmarks

`cargo bench -p rattlekit` runs `crates/rattlekit/benches/hot_paths.rs` (criterion). Host: macOS arm64 (Apple M3 Max), criterion release profile, 2026-12-18, sample 20, measurement 2 s. These measure the framework's per-request work, not the webview.

| Path | Median |
|---|---|
| Embedded asset, `index.html` | 680 ns |
| Embedded asset, 120 KB `main.js` | 533 ns |
| Embedded asset, 2 MB `app.wasm` | 550 ns |
| SPA fallback (extensionless miss) | 768 ns |
| 404 | 430 ns |
| Dev-dir miss (cached canonical root) | 7.09 µs |
| IPC echo, small payload | 1.42 µs |
| IPC echo, 500-item payload | 258 µs |
| IPC malformed message | 484 ns |
| ACL allow hit (glob window) | 43.8 ns |
| ACL deny wins | 18.7 ns |
| ACL miss (default deny) | 22.5 ns |
| Worker-pool roundtrip, 4 concurrent, 2 workers | 11.1 µs |
| Worker-pool roundtrip, 4 concurrent, 4 workers | 15.7 µs |
| Worker-pool denied command (2 workers) | 7.92 µs |
| Worker-pool 500-item payload (2 workers) | 144 µs |

Reading:

- Asset serving no longer depends on file size: bodies are borrowed (`Cow::Borrowed`) and lookups are a binary search over the table `generate_context!` already sorts (no lock, no allocation). Before that, a 2 MB asset cost 121 µs (a full copy per request) and a 120 KB one 2.0 µs; now both are ~0.5 µs, flat.
- End-to-end invoke round trip (page `window.rattlekit.invoke` -> bridge -> host worker -> handler -> host -> page promise), measured 2026-12-19 on the Instrument example: **median 105 µs, min 105 µs, max 125 µs** per call. WKWebView clamps `performance.now()` to 1 ms, so each sample is 200 sequential awaits (each waiting for its reply) divided by 200, 30 samples. That is about 100x the in-host IPC cost (~1.4 µs): the webview's message hop and the JS event loop dominate, as they do in any webview app.
- A dev-dir miss costs 10x an embedded miss because it still touches the filesystem; embedded misses are pure in-memory comparisons.
- IPC cost scales with payload size (JSON parse + re-serialize), not with message count: a small message is ~1.4 µs, so a 60 fps UI exchanging hundreds of messages per second spends well under a millisecond per frame in the host.
- ACL resolution is tens of nanoseconds even with a glob-matched window and a deny rule, so enforcing it on every invoke is free. The glob-window row moved from 24.4 ns to 43.8 ns because the bench now matches a real glob window (`set*` against `settings`) instead of a literal one.
- Four concurrent roundtrips through the worker pool take **11.1 µs wall time** on 2 workers (thread handoff included; the deliver closure only sends the response to a channel). This is the batch wall time for four messages, not per-message latency: each message overlaps the others, so dividing it by four would not give a per-message cost. A denied command is cheaper than a full one because it never reaches the handler. More workers is not faster for 4 tiny messages: 4 workers measure 15.7 µs, since oversubscription costs more in handoff than it saves.

## Takeaways

- Size: RattleKit's 2.2 MB binary is about a third of Tauri's 6.3 MB (both arm64, both embedding the UI) and about 1/130 of Electron's 289 MB package.
- Memory: at 10 s RattleKit holds ~71 MB in one process, Tauri ~150 MB in one process, Electron ~566 MB across 12–16 processes.
- Build: the RattleKit host builds from scratch in 11 s; Tauri's minimal app takes 35 s; Electron needs 38 s of install plus 6 s of packaging, and ships a prebuilt Chromium.
- Startup: all three reach the screen in well under half a second. RattleKit's 156 ms first frame is not a "3x faster" result: no measured startup number shows a 3x gap.
- All three reuse or embed a browser engine differently: RattleKit and Tauri render in the OS webview (WKWebView on macOS, WebKitGTK on Linux); Electron bundles Chromium, which is most of its size and memory.
