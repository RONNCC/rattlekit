# RattleKit

Build small desktop apps with Rust, the OS's own webview, and [Rattle](https://github.com/anthropics/rattle).

RattleKit is a framework in the spirit of Tauri. You write the app in Rattle: state, screen and logic, with built-in widgets and no HTML or JavaScript. A Rust library underneath draws the window and the OS webview. See [Writing apps in Rattle](docs/RATTLE.md). The same runtime also takes Rust apps with an HTML frontend.

> Status: **0.0.1, early work**. APIs change without notice.

**[The site](https://ronncc.github.io/rattlekit/)** · [Writing apps in Rattle](docs/RATTLE.md) · [Getting started](docs/GETTING_STARTED.md) · [Guides](docs/GUIDES.md) · [Architecture](docs/ARCHITECTURE.md) · [ABI](docs/ABI.md) · [Benchmarks](docs/BENCHMARKS.md)

## Why RattleKit

It never bundles a browser: it renders in the OS webview (WKWebView on macOS, WebKitGTK on Linux), so apps stay small and light.

Measured in the same Linux aarch64 container with minimal equivalent apps (details and caveats in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)):

- **1.84 MB** stripped release binary, versus 6.36 MB for Tauri 2 and 292.44 MB for a packaged Electron app.
- **42.0 s** clean release build (range 36.6–43.9 s, 153 crates), versus 71.1 s (69.7–76.8 s, 254 crates) for Tauri 2; Electron has no compile step and packages its prebuilt Chromium in 1.5 s.
- **Memory is not a win on Linux:** under Xvfb, whole-process-tree PSS was 265.7 MiB (range 258.5–267.8 MiB) for RattleKit and 266.9 MiB (261.2–270.9 MiB) for Tauri 2, versus 243.3 MiB (242.2–244.7 MiB) for Electron.

What that buys an app:

- **Commands never run on the UI thread.** A slow command cannot freeze the window. The pool is plain threads, no async runtime.
- **Default-deny capabilities.** A command runs only when a capability file allows it for that window label, and the same file scopes commands per window.
- **Typed shared state.** `Builder::manage(T)` and `Manager::state::<T>()` share any `Send + Sync` value with commands instead of global statics.
- **Errors reach the frontend intact.** `InvokeError::App { code, message, data }` rejects the invoke promise with a structured object, not a generic string.
- **One envelope, both directions.** `{id, command, payload}` in, `resolve(id, ok, payload)` out, over a ~90-line vanilla JS bridge.

## Quick start

```sh
cargo install --path crates/rattlekit-cli
rattlekit init my-app
cd my-app
export RATTLE_STAGE=/path/to/rattle/rattle/build/stage2
rattlekit dev
```

Rattle runs on x86-64 Linux only and its compiler is [built from source](docs/RATTLE.md#the-toolchain). On macOS or Windows, `rattlekit init --rust` writes a Rust app instead. `rattlekit doctor` checks the tools on your machine.

## How an app is laid out

```
my-app/
├── src/main.rt      your app: state, view, update
├── src/ui.rt        the RattleKit API
├── image/           the Rust half that gets linked in
└── rattlekit.json   name and identifier
```

A Rust app (`--rust`) has `ui/`, `capabilities/` and `host/` instead. Its frontend calls host commands with `invoke("greet", { name })`; the host replies with JSON and may push events back.

## The request path

```
webview  --invoke-->  bridge.js  --ipc-->  host (ACL check)  --worker pool-->  your command
   ^                                                                                  |
   +--  resolve(id, ok, payload)  <-- evaluate_script  <--  per-window response routing
```

## The UI kit

[`ui/rattlekit.css`](ui/rattlekit.css) is the shared baseline for app frontends: type, spacing, radius and motion tokens, light and dark color, an unstyled page that already reads like an app, and reduced-motion support. An app overrides the tokens and layers its own design system on top; each example has its own. It ships inside the crate as `rattlekit::assets::UI_CSS`, and `rattlekit init` copies it into new apps. Edit it at `crates/rattlekit/ui/rattlekit.css` and run `scripts/sync-ui.sh` to copy it to the root and the site.

## Examples

Real apps on the 0.0.1 runtime, each with its own design system:

| Example | Shows |
|---|---|
| [`examples/rattle-todo`](examples/rattle-todo) | **Rattle.** Widgets, lists, saved data, a shortcut, a dialog · [README](examples/rattle-todo/README.md) |
| [`examples/rattle-hello`](examples/rattle-hello) | **Rattle** answering its own HTML page · [README](examples/rattle-hello/README.md) |
| [`examples/hello`](examples/hello) | The smallest app: one command, one event |
| [`examples/instrument`](examples/instrument) | Live events, system info, uptime, sandboxed directory reads · [README](examples/instrument/README.md) |
| [`examples/chat`](examples/chat) | Conversation CRUD, streaming replies over events |
| [`examples/notes`](examples/notes) | Two-pane editor, search, JSON persistence |
| [`examples/build-chain`](examples/build-chain) | The whole build chain end to end (`run.sh`) |

![The Instrument example: paper-instrument design with live tick events](docs/images/instrument.png)

![The Chat example: ink sidebar and warm paper transcript](docs/images/chat.png)

![The Notes example: editorial two-pane notes app](docs/images/notes.png)

## Platform support

| OS | Webview | 0.0.1 |
|----|---------|-------|
| macOS | WKWebView | Rust apps only: Rattle does not run here |
| Linux | WebKitGTK 4.1 | Rattle apps (x86-64) and Rust apps; tested under Xvfb |
| Windows | WebView2 | untested |

The webview comes from the OS; RattleKit never bundles a browser.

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
| `crates/rattlekit/src/rt` | The API Rattle apps are written against |
| `ui/rattlekit.css` | The shared UI kit |
| `docs/site` | The site published to GitHub Pages |

Dependency direction is `config -> runtime -> runtime-wry -> rattlekit -> cli`; do not add a reverse edge.

## License

Apache-2.0
