# `examples/rattle-hello`

Minimal desktop UI written in **Rattle** calling RattleKit's high-level `extern "Rust"` facade (`rattlekit::rt`).

Unlike [`examples/rattle-backend`](../rattle-backend/README.md), this example:
- writes **zero** `unsafe`, `#[repr(C)]`, raw pointers, or two-phase C buffer code;
- lets `rattle shims` type-check every imported function (and `Send + Sync` / `Drop`) against `rustc`;
- opens a real OS webview window on the main thread while a spawned Rattle thread handles IPC commands (`greet`) and emits `tick` events;
- compiles and links without Bazel; `rattlekit build` runs the steps.

## Build and run

```sh
export RATTLE_STAGE=/path/to/rattle/rattle/build/stage2
cargo run -p rattlekit-cli -- dev    # from this folder
```

The terminal prints `RATTLE_UI_IPC: greet received` once the page has called
into Rattle. See [Writing apps in Rattle](../../docs/RATTLE.md) for the
compiler.
