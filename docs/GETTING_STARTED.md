# Getting Started

## Install

Requires a Rust toolchain and the Rattle compiler.

```sh
git clone https://github.com/RONNCC/rattler
cd rattler
cargo install --path crates/rattler-cli
```

## Create an app

```sh
rattler init my-app
cd my-app
```

`rattler init [path]` writes the project template: `rattler.json`, `capabilities/default.json`, a `ui/` frontend, a Rattle `backend/`, and a Rust `host/` binary.

## Develop

```sh
rattler dev
```

Builds the host and backend, then opens the app window. The CLI shells out to `cargo` and `rattle`.

## Build

```sh
rattler build
```

Produces a release build of the host binary with the backend linked in. 0.0.1 has no bundling or installers.

## Check your machine

```sh
rattler doctor
```

Reports whether the tools Rattler needs (`cargo`, `rattle`, platform webview libraries) are present.

## Writing code

Frontend:

```js
const greeting = await window.rattler.invoke("greet", { name: "world" });
window.rattler.listen("note-saved", (payload) => console.log(payload));
```

Commands must be granted in a capability file, or the call is rejected:

```json
{ "identifier": "default", "description": "", "windows": ["main"], "permissions": ["allow-greet"] }
```

See [IPCC.md](IPCC.md) for the protocol, [ABI.md](ABI.md) for the backend contract, and [ARCHITECTURE.md](ARCHITECTURE.md) for crate layout.

## Platform support

| OS | Webview | 0.0.1 |
|----|---------|-------|
| macOS | WKWebView | supported (tested) |
| Linux | WebKitGTK 4.1 | build-supported (GUI untested) |
| Windows | WebView2 | untested |

The webview engine comes from the OS.
