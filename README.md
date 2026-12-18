# RattleKit

A framework for building desktop apps with [Rattle](https://github.com/anthropics/rattle), in the spirit of Tauri: a Rust host runtime draws the window and webview, and your app backend is written in Rattle and linked over a C ABI.

> Status: **0.0.1 early work**. APIs change without notice.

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
