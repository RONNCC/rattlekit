# RattleKit

A framework for building desktop apps with [Rattle](https://github.com/anthropics/rattle), in the spirit of Tauri: a Rust host runtime draws the window and webview, and your app backend is written in Rattle and linked over a C ABI.

> Status: **0.0.1 early work**. APIs change without notice.

## Why RattleKit

RattleKit never bundles a browser: it renders in the OS webview (WKWebView on macOS, WebKitGTK on Linux), so apps stay small and light.

Measured on 2026-12-18 (details, commands and caveats in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)):

- **2.2 MB** host binary for the Instrument example, versus 6.3 MB for a minimal Tauri 2 app and 289 MB for a minimal Electron app (Tauri and Electron were built in Linux arm64 containers; RattleKit ran natively on macOS).
- **~71 MB** resident memory 10 s after launch, versus ~150 MB (Tauri 2) and ~566 MB (Electron).
- **11 s** clean release build of the host; Tauri 2's minimal app took 35 s, Electron's install-plus-package took 44 s.
- **156 ms** to first frame for Instrument. Startup is comparable across all three; the case is size, memory and the build, not raw speed.

## How it fits together

```
your app
├── ui/            HTML/CSS/JS frontend
├── backend/       Rattle source (command handlers)
├── capabilities/  what the webview may call
├── rattler.json   framework config
└── host/          Rust binary that links the backend and opens the window
     │
     ├── rattler          app runtime: builder, IPC, assets, ACL, events
     ├── rattler-runtime  runtime-neutral trait layer (no wry)
     ├── rattler-config   rattler.json + capability parsing
     └── rattler-cli      `rattler init|dev|build|doctor`
```

Frontend code calls backend commands with `invoke("greet", {...})`. The backend replies with JSON, and may push events back to the webview.

Product name: **RattleKit**. Crates and the CLI binary keep the `rattler` prefix for now.

## Quick start

```sh
cargo install --path crates/rattler-cli
rattler init my-app
cd my-app
rattler dev
```

`rattler doctor` checks the tools on your machine.

## Examples

Real apps built on the 0.0.1 runtime, each with its own design system:

| Example | Shows |
|---|---|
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
| macOS | WKWebView | supported |
| Linux | WebKitGTK 4.1 | build-supported, GUI untested |
| Windows | WebView2 | untested |

The webview engine comes from the OS; RattleKit never bundles a browser.

## Repository layout

| Crate | What it does |
|-------|--------------|
| `crates/rattler` | The app runtime and public API |
| `crates/rattler-runtime` | Runtime-neutral traits |
| `crates/rattler-runtime-wry` | wry/tao implementation |
| `crates/rattler-config` | Config and capability files |
| `crates/rattler-macros` | `generate_context!`, `generate_handler!` |
| `crates/rattler-build` | build-script helper |
| `crates/rattler-cli` | The `rattler` command |
| `abi/rattler.h` | The C ABI between host and Rattle backend |

## License

Apache-2.0
