# Getting Started

## Install

Requires a Rust toolchain. The Rattle toolchain is optional: it is only used to build a Rattle `backend/` on Linux, and that backend is not linked into the host in 0.0.1.

```sh
git clone https://github.com/RONNCC/rattlekit
cd rattlekit
cargo install --path crates/rattlekit-cli
```

## Create an app

```sh
rattlekit init my-app
cd my-app
```

`rattlekit init [path]` writes the project template: `rattlekit.json`, `capabilities/default.json`, a `ui/` frontend, a Rattle `backend/`, and a Rust `host/` binary.

## Develop

```sh
rattlekit dev
```

Builds the host, then opens the app window. The CLI shells out to `cargo`, and to `rattle` only when there is a Rattle backend to build (`backend/src/main.rt`, Linux only). The backend is built, not linked: the C ABI is experimental and not wired into the IPC path in 0.0.1, so only Rust commands run.

Running a frontend dev server (Vite, etc.)? Point `build.devUrl` in `rattlekit.json` at it, or pass `rattlekit dev --dev-url http://localhost:5173`. The host then loads that URL in the webview instead of the embedded assets, so hot reload works, and it still injects the IPC bridge. The dev origin is trusted exactly and only in debug builds: only that exact origin (scheme, host, port) is accepted for IPC, and the dev server is trusted as-is, so `build.devUrl` must stay `null` in anything you ship. `--dev-url` wins over `build.devUrl`. With neither set, the embedded frontend is served and must be built first.

## Build

```sh
rattlekit build
```

Produces a release build of the host binary (`cargo build --release`). It does not link a Rattle backend: the C ABI is experimental and not wired in 0.0.1, which dispatches only to Rust commands. 0.0.1 has no bundling or installers.

## Check your machine

```sh
rattlekit doctor
```

Reports whether the tools RattleKit needs (`rustc`, `cargo`, `rattle`, `bazel`) are present, and checks the configured frontend directory.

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
| macOS | WKWebView | Rust host supported; Rattle backend linking not available |
| Linux | WebKitGTK 4.1 | build-supported; window startup measured under Xvfb. A Rattle backend is built with the Rattle toolchain but not linked in 0.0.1 |
| Windows | WebView2 | untested |

The webview engine comes from the OS. The Rust host builds on macOS and Linux. Linking a Rattle backend over the C ABI is Linux only and not wired into the IPC path in 0.0.1: the backend is built, never linked, so only Rust commands run. The ABI is the contract for linking one in ([ABI.md](ABI.md)); on other platforms its functions are stubs that return an "unsupported" error (`crates/rattlekit/src/abi.rs`).
