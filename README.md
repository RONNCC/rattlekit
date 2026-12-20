# RattleKit

A framework for building desktop apps with [Rattle](https://github.com/anthropics/rattle), in the spirit of Tauri: a Rust host runtime draws the window and webview, and your app's commands run in the host, written in Rust today and in Rattle once the backend ABI is wired.

> Status: **0.0.1 early work**. APIs change without notice.

The Rattle backend ABI is **experimental and not wired into the default IPC path**: today a Rust `CommandHandler` runs your commands, and linking a Rattle backend over the C ABI is Linux-only. See [`docs/ABI.md`](docs/ABI.md).

## Why RattleKit

RattleKit never bundles a browser: it renders in the OS webview (WKWebView on macOS, WebKitGTK on Linux), so apps stay small and light.

Measured on 2026-12-18 (details, commands and caveats in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)):

- **2.2 MB** host binary for the Instrument example, versus 6.3 MB for a minimal Tauri 2 app and 289 MB for a minimal Electron app (Tauri and Electron were built in Linux arm64 containers; RattleKit ran natively on macOS).
- **Memory: parity with Tauri, not a win.** On one OS (Linux arm64 container, whole process tree) RattleKit is ~490 MB against Tauri's ~442 MB, since both pay for WebKit's content process. The macOS-only numbers (~71 MB host vs Tauri's ~150 MB) compare different webviews and OSes, so they are not a fair gap. The case is size and the build, not memory.
- **11 s** clean release build of the host; Tauri 2's minimal app took 35 s, Electron's install-plus-package took 44 s.
- **156 ms** to first frame for Instrument, measured in the page (99 ms to the window on Linux, by `xdotool`). Tauri's 82 ms is window time under Xvfb: a different event, so startup is comparable across all three, not a RattleKit win.

## How it fits together

```
your app
├── ui/            HTML/CSS/JS frontend
├── backend/       Rattle source (not linked yet: the ABI is experimental)
├── capabilities/  what the webview may call
├── rattlekit.json   framework config
└── host/          Rust binary that registers commands and opens the window
     │
     ├── rattlekit          app runtime: builder, IPC, assets, ACL, events
     ├── rattlekit-runtime  runtime-neutral trait layer (no wry)
     ├── rattlekit-config   rattlekit.json + capability parsing
     └── rattlekit-cli      `rattlekit init|dev|build|doctor`
```

Frontend code calls host commands with `invoke("greet", {...})`. The host replies with JSON, and may push events back to the webview.

Product name: **RattleKit**. Crates and the CLI binary keep the `rattlekit` prefix for now.

## Quick start

```sh
cargo install --path crates/rattlekit-cli
rattlekit init my-app
cd my-app
rattlekit dev
```

`rattlekit doctor` checks the tools on your machine.

## The request path

```
webview  --invoke-->  bridge.js  --ipc-->  host (ACL check)  --worker pool-->  your command
   ^                                                                                  |
   +--  resolve(id, ok, payload)  <-- evaluate_script  <--  per-window response routing
```

What that buys an app:

- **Commands never run on the UI thread.** A slow command cannot freeze the window; the pool is plain threads, no async runtime.
- **Default-deny capabilities.** A command runs only when a capability file allows it for that window label; deny wins. The same file can scope commands per window.
- **Typed shared state.** `Builder::manage(T)` and `Manager::state::<T>()` share any `Send + Sync` value with commands instead of global statics.
- **App errors reach the frontend intact.** `InvokeError::App { code, message, data }` rejects the invoke promise with a structured object, not a generic string.
- **One envelope, both directions.** `{id, command, payload}` in, `resolve(id, ok, payload)` out; the bridge is ~90 lines of vanilla JS.

## Examples

Real apps built on the 0.0.1 runtime, each with its own design system:

| Example | Shows |
|---|---|
| [`examples/hello`](examples/hello) | The smallest app: one command, one event |
| [`examples/instrument`](examples/instrument) | Live events, system info, uptime, sandboxed directory reads |
| [`examples/chat`](examples/chat) | Conversation CRUD, streaming replies over events |
| [`examples/notes`](examples/notes) | Two-pane editor, search, JSON persistence |
| [`examples/build-chain`](examples/build-chain) | The whole build chain end to end (`run.sh`) |

![The Instrument example: paper-instrument design with live tick events](docs/images/instrument.png)

![The Chat example: ink sidebar and warm paper transcript](docs/images/chat.png)

![The Notes example: editorial two-pane notes app](docs/images/notes.png)

## Platform support

| OS | Webview | 0.0.1 |
|----|---------|-------|
| macOS | WKWebView | supported (Rust host); Rattle backend linking is Linux-only for now |
| Linux | WebKitGTK 4.1 | build-supported; window startup measured under Xvfb (docs/BENCHMARKS.md) |
| Windows | WebView2 | untested |

The webview engine comes from the OS; RattleKit never bundles a browser.

## Repository layout

| Crate | What it does |
|-------|--------------|
| `crates/rattlekit` | The app runtime and public API |
| `crates/rattlekit-runtime` | Runtime-neutral traits |
| `crates/rattlekit-runtime-wry` | wry/tao implementation |
| `crates/rattlekit-config` | Config and capability files |
| `crates/rattlekit-macros` | `generate_context!`, `generate_handler!` |
| `crates/rattlekit-build` | build-script helper |
| `crates/rattlekit-cli` | The `rattlekit` command |
| `abi/rattlekit.h` | The C ABI between host and Rattle backend |

## License

Apache-2.0
