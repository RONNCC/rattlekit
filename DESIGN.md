# RattleKit 0.0.1 design

Tauri-like desktop framework for Rattle. Rust host (tao/wry) owns the window and webview; the app backend is a Rattle static library linked over a C ABI (`abi/rattlekit.h`). Version 0.0.1 until the first working build, 0.1 after.

## Rattle apps

A Rattle app links the `rattlekit` library through `extern "Rust"` (`crates/rattlekit/src/rt`): Rattle owns the state and the main function, renders a widget tree, and reads one command per user action. `rattlekit build` compiles and joins the two without Bazel. The C ABI described below predates this and is not what `init` writes. See [docs/RATTLE.md](docs/RATTLE.md).

## Why these pieces (from research)

Small hosts (pywebview, Neutralino, Wails) converge on: static asset server + one JSON envelope + method-name dispatch table + injected JS bridge. Tauri's extra layers (plugin ACL, isolation, runtime authority) exist for multi-window plugin ecosystems; 0.0.1 keeps only what guards against frontend compromise: local-only origin, default-deny command allowlist, strict CSP.

## Crate responsibilities (dependency direction: config -> runtime -> runtime-wry -> rattlekit -> cli)

- `rattlekit-config`: parse `rattlekit.json` (strict JSON, `$schema` field allowed, deny unknown fields), capability files, resolve capability permissions into an allowlist. Platform overlay merge (RFC 7396) is P2, not 0.0.1.
- `rattlekit-runtime`: runtime-neutral traits only: `Runtime`, `RuntimeHandle`, `WindowDispatch`, `WebviewDispatch`, window/webview attributes (label, title, width, height, url). No wry.
- `rattlekit-runtime-wry`: the tao/wry implementation. Entry `WryRuntime::run(app: Runner)` where `Runner` is a `FnOnce(&RuntimeHandle)` callback the app uses to build windows.
- `rattlekit-macros`: `generate_context!` (reads rattlekit.json at compile time via `RATTLEKIT_CONFIG` env or `rattlekit.json` in CARGO_MANIFEST_DIR, emits `Context` literal with config + embedded assets), `generate_handler![cmd::a, cmd::b]` (dispatch closure over a `&str` command name).
- `rattlekit-build`: `build()` for build.rs: emits `cargo:rerun-if-changed` for config, capabilities, ui dir; `cfg` aliases; copies nothing else in 0.0.1.
- `rattlekit`: app runtime: `Builder` (invoke_handler, assets), `App`, `Manager` (state), `ipc` (envelope, dispatch, response), `acl` (allowlist check), `event` (emit to JS), `abi` (dlopen-free static FFI decls of the Rattle backend), `assets` (custom protocol handler with path traversal defense + MIME + CSP header), `error`.
- `rattlekit-cli`: `rattlekit init [path]`, `dev`, `build`, `doctor`. Shells out to `cargo` and `rattle`. Templates embedded via `include_str!`.

## Public contracts (builders must match exactly)

### rattlekit.json (0.0.1 schema)

```json
{
  "$schema": "https://raw.githubusercontent.com/RONNCC/rattlekit/master/schema/rattlekit.schema.json",
  "productName": "my-app",
  "version": "0.0.1",
  "identifier": "com.example.myapp",
  "build": {
    "beforeDevCommand": "",
    "devUrl": null,
    "beforeBuildCommand": "",
    "frontendDist": "../ui"
  },
  "app": {
    "windows": [{ "label": "main", "title": "my-app", "width": 800, "height": 600, "resizable": true }],
    "security": { "csp": null, "capabilities": [] }
  },
  "bundle": { "active": true, "targets": "all", "icon": [] }
}
```

Defaults: `productName` = crate name, `version` = crate version, `identifier` required, all windows fields optional (label "main", 800x600, resizable), `security.csp` null = builtin strict policy, `security.capabilities` empty = no capability is loaded, so every command is denied.

### Capability file (`capabilities/default.json`)

```json
{ "identifier": "default", "description": "", "windows": ["main"], "permissions": ["allow-greet", "allow-note-save"] }
```

Permission id grammar for 0.0.1: `allow-<command>` or `deny-<command>`, plus `core:default` for the framework's own commands. Deny wins. Default deny: a command not allowed is rejected with a generic error.

### IPC envelope

JS -> host: `window.ipc.postMessage(JSON.stringify({id, command, payload}))`
Host -> JS (response): `window.__RATTLEKIT__.resolve(id, ok, payload)`
Host -> JS (event): `window.__RATTLEKIT__.emit(event, payload)`
The bridge JS is injected via `with_initialization_script`; it defines `window.__RATTLEKIT__` and `window.rattlekit = { invoke(command, payload), listen(event, cb) }`.

### C ABI (abi/rattlekit.h, already written)

Backend exports `rattlekit_app_init`, `rattlekit_app_shutdown`, `rattlekit_dispatch` (two-phase buffer). Host provides `rattlekit_host { user, emit, abi_version }`. The host declares these as `extern "C"` in `crates/rattlekit/src/abi.rs` guarded by feature `backend` (default off) on `target_os = "linux"` only; other platforms (and builds without the feature) compile a stub whose `Backend::dispatch` returns `AbiError::Unsupported` and whose `CommandHandler::handle` returns `InvokeError::Backend`.

## What 0.0.1 deliberately does NOT have

Remote origins, scope validation, JSON5/TOML config, dev server, file watcher/HMR, bundling/installers, tray/menus/dialogs, mobile, updater, plugins, TS type generation. Each is P1/P2. No dev HTTP server: assets always go through the custom protocol.

## Platform support

macOS supported (tested). Linux build-supported, and its window startup has been measured under Xvfb (see [docs/BENCHMARKS.md](docs/BENCHMARKS.md)); it is not yet a daily-driver claim. Windows untested. The webview engine is provided by the OS.

## Versioning

0.0.1 while the codebase is not working yet; bump to 0.1.0 once `rattlekit init && rattlekit dev` works end to end. Semver from then on.
