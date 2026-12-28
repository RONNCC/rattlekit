# Getting Started

## Install

Requires a Rust toolchain.

```sh
git clone https://github.com/RONNCC/rattlekit
cd rattlekit
cargo install --path crates/rattlekit-cli
```

## Rattle apps

`rattlekit init my-app` writes a Rattle app. `rattlekit setup` installs the compiler it needs (x86-64 Linux only): see [Writing apps in Rattle](RATTLE.md).

The rest of this page is about **Rust apps**, which run on macOS, Linux and Windows.

## Create a Rust app

```sh
rattlekit init my-app --rust
cd my-app
```

This writes `rattlekit.json`, `capabilities/default.json`, a `ui/` frontend and a Rust `host/` binary.

## Develop

```sh
rattlekit dev
```

Builds the host, then opens the app window.

Running a frontend dev server (Vite, etc.)? Point `build.devUrl` in `rattlekit.json` at it, or pass `rattlekit dev --dev-url http://localhost:5173`. The host then loads that URL in the webview instead of the embedded assets, so hot reload works, and it still injects the IPC bridge. The dev origin is trusted exactly and only in debug builds: only that exact origin (scheme, host, port) is accepted for IPC, and the dev server is trusted as-is, so `build.devUrl` must stay `null` in anything you ship. `--dev-url` wins over `build.devUrl`. With neither set, the embedded frontend is served and must be built first.

## Build

```sh
rattlekit build
```

Produces a release build of the host binary (`cargo build --release`).

On Debian or Ubuntu, `rattlekit bundle` builds the app and packages it as a `.deb` in `target/bundle/`, with a desktop menu entry and the square PNGs listed in `bundle.icon`. There is no macOS or Windows installer yet.

## Check your machine

```sh
rattlekit doctor
```

Reports whether the tools RattleKit needs (`rustc`, `cargo`, the Rattle compiler) are present, and checks the configured frontend directory.

## Writing code

`#[rattlekit::command]` functions need `serde` and `serde_json` as dependencies of the crate that declares them: the generated wrapper deserializes the payload with `serde` and produces JSON with `serde_json`.

Frontend:

```js
const greeting = await window.rattlekit.invoke("greet", { name: "world" });
window.rattlekit.listen("note-saved", (payload) => console.log(payload));
```

Commands must be granted in a capability file, or the call is rejected:

```json
{ "identifier": "default", "description": "", "windows": ["main"], "permissions": ["allow-greet"] }
```

See [IPCC.md](IPCC.md) for the protocol, [ABI.md](ABI.md) for the backend contract, and [ARCHITECTURE.md](ARCHITECTURE.md) for crate layout.

## Platform support

| OS | Webview | 0.0.1 |
|----|---------|-------|
| macOS | WKWebView | Rust apps |
| Linux | WebKitGTK 4.1 | Rattle apps (x86-64) and Rust apps; tested under Xvfb |
| Windows | WebView2 | untested |

The webview engine comes from the OS. The C ABI in [ABI.md](ABI.md) is an older, experimental way to link a backend and is not used by either kind of app.
