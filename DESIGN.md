# RattleKit 0.0.1 design

Tauri-like desktop framework for Rattle. Rust host (tao/wry) owns the window and webview; the app backend is a Rattle static library linked over a C ABI (`abi/rattler.h`). Version 0.0.1 until the first working build, 0.1 after.

## Why these pieces (from research)

Small hosts (pywebview, Neutralino, Wails) converge on: static asset server + one JSON envelope + method-name dispatch table + injected JS bridge. Tauri's extra layers (plugin ACL, isolation, runtime authority) exist for multi-window plugin ecosystems; 0.0.1 keeps only what guards against frontend compromise: local-only origin, default-deny command allowlist, strict CSP.

## Crate responsibilities (dependency direction: config -> runtime -> runtime-wry -> rattler -> cli)

- `rattler-config`: parse `rattler.json` (strict JSON, `$schema` field allowed, deny unknown fields), capability files, resolve capability permissions into an allowlist. Platform overlay merge (RFC 7396) is P2, not 0.0.1.
- `rattler-runtime`: runtime-neutral traits only: `Runtime`, `RuntimeHandle`, `WindowDispatch`, `WebviewDispatch`, window/webview attributes (label, title, width, height, url). No wry.
- `rattler-runtime-wry`: the tao/wry implementation. Entry `WryRuntime::run(app: Runner)` where `Runner` is a `FnOnce(&RuntimeHandle)` callback the app uses to build windows.
- `rattler-macros`: `generate_context!` (reads rattler.json at compile time via `RATTLER_CONFIG` env or `rattler.json` in CARGO_MANIFEST_DIR, emits `Context` literal with config + embedded assets), `generate_handler![cmd::a, cmd::b]` (dispatch closure over a `&str` command name).
- `rattler-build`: `build()` for build.rs: emits `cargo:rerun-if-changed` for config, capabilities, ui dir; `cfg` aliases; copies nothing else in 0.0.1.
- `rattler`: app runtime: `Builder` (invoke_handler, assets), `App`, `Manager` (state), `ipc` (envelope, dispatch, response), `acl` (allowlist check), `event` (emit to JS), `abi` (dlopen-free static FFI decls of the Rattle backend), `assets` (custom protocol handler with path traversal defense + MIME + CSP header), `error`.
- `rattler-cli`: `rattler init [path]`, `dev`, `build`, `doctor`. Shells out to `cargo` and `rattle`. Templates embedded via `include_str!`.

## Public contracts (builders must match exactly)

### rattler.json (0.0.1 schema)

```json
{
  "$schema": "https://raw.githubusercontent.com/RONNCC/rattler/main/schema/rattler.schema.json",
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

Defaults: `productName` = crate name, `version` = crate version, `identifier` required, all windows fields optional (label "main", 800x600, resizable), `security.csp` null = builtin strict policy, `security.capabilities` empty = load `capabilities/*.json` if present else allow nothing.

### Capability file (`capabilities/default.json`)

```json
{ "identifier": "default", "description": "", "windows": ["main"], "permissions": ["allow-greet", "allow-note-save"] }
```

Permission id grammar for 0.0.1: `allow-<command>` or `deny-<command>`; `core:default` expands to the framework's own commands (`core:event:default`: listen/emit). Deny wins. Default deny: a command not allowed is rejected with a generic error.

### IPC envelope

JS -> host: `window.ipc.postMessage(JSON.stringify({id, command, payload}))`
Host -> JS (response): `window.__RATTLER__.resolve(id, ok, payload)`
Host -> JS (event): `window.__RATTLER__.emit(event, payload)`
The bridge JS is injected via `with_initialization_script`; it defines `window.__RATTLER__` and `window.rattler = { invoke(command, payload), listen(event, cb) }`.

### C ABI (abi/rattler.h, already written)

Backend exports `rattler_app_init`, `rattler_app_shutdown`, `rattler_dispatch` (two-phase buffer). Host provides `rattler_host { user, emit, abi_version }`. The host declares these as `extern "C"` in `crates/rattler/src/abi.rs` guarded by feature `backend` (default off), with weak fallbacks: when no backend is linked, `rattler_dispatch` returns a JSON error `{"error":"no backend linked"}`. Always declare on `target_os = "linux"` only; other platforms compile a stub.

## What 0.0.1 deliberately does NOT have

Multi-window IPC addressing, remote origins, scope validation, JSON5/TOML config, dev server, file watcher/HMR, bundling/installers, tray/menus/dialogs, mobile, updater, plugins, TS type generation. Each is P1/P2. No dev HTTP server: assets always go through the custom protocol.

## Platform support

macOS supported (tested). Linux build-supported (GUI untested). Windows untested. The webview engine is provided by the OS.

## Versioning

0.0.1 while the codebase is not working yet; bump to 0.1.0 once `rattler init && rattler dev` works end to end. Semver from then on.
