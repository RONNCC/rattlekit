# Architecture

Rattler 0.0.1 is a Tauri-like desktop framework for apps written in Rattle. A Rust host owns the window and webview; the app backend is a Rattle static library linked over a C ABI.

## Crate layering

Dependency direction, top depends on bottom:

```
                 rattler-cli
                     │
                  rattler
                 ╱   │   ╲
   rattler-runtime-wry │  rattler-macros / rattler-build
                 │     │
         rattler-runtime│
                 ╲     │
              rattler-config
```

| Crate | Responsibility |
|-------|----------------|
| `rattler-config` | Parse `rattler.json` (strict JSON, `$schema` allowed, unknown fields denied), capability files, resolve permissions into an allowlist |
| `rattler-runtime` | Runtime-neutral traits only: `Runtime` (entry point: `new`, `handle`, `run`), `RuntimeBackend` (window/webview creation, `run_on_main_thread`, `evaluate_script`, `event_proxy`), `RuntimeHandle`, plus `WindowId`/`WebviewId` and window/webview attributes (label, title, width, height, url). No wry. |
| `rattler-runtime-wry` | The tao/wry implementation: `WryRuntime` implements `Runtime`, and `WryRuntimeHandle` adds wry-specific operations. `WryRuntime::new().run(|handle: &RuntimeHandle| { ... })` builds windows in the callback. |
| `rattler` | App runtime: `Builder` (invoke_handler, assets), `App`, `Manager` (state), `ipc`, `acl`, `event`, `abi`, `assets`, `error` |
| `rattler-macros` | `generate_context!` (reads config at compile time via `RATTLER_CONFIG` or `rattler.json` in `CARGO_MANIFEST_DIR`, embeds assets and referenced capability files) and `generate_handler!` (dispatch closure over a command name) |
| `rattler-build` | `build()` for build.rs: `cargo:rerun-if-changed` for config, capabilities and the ui dir, and `cargo:identifier` / `cargo:product-name` metadata |
| `rattler-cli` | `rattler init [path]`, `dev`, `build`, `doctor`; shells out to `cargo` and `rattle` |

## Request lifecycle

A frontend call travels one way, and the reply comes back the same path:

1. **ipc** (JS). The injected bridge (`assets/bridge.js`) exposes `window.rattler.invoke(command, payload)`, which posts `{id, command, payload}` as one JSON envelope with `window.ipc.postMessage`.
2. **ipc** (host). The host parses the envelope and looks up the command.
3. **acl**. The allowlist is checked. A command that is not allowed is rejected with a generic error; `deny-` entries win over `allow-`.
4. **backend**. The host calls `rattler_dispatch` in the Rattle backend over the C ABI (two-phase buffer, see [ABI.md](ABI.md)). The backend runs the handler and returns JSON. Backend calls are real only on Linux with the `backend` feature; elsewhere they return an unsupported error.
5. **response**. The host calls `window.__RATTLER__.resolve(id, ok, payload)` in the webview.

Events skip the request path: the host's `emit` callback forwards through `event::emit_to_frontend`, which delivers to the webview as `window.__RATTLER__.emit(event, payload)`.

## Typed commands

`#[rattler::command]` wraps a plain function into an IPC command, so `generate_handler![add]` keeps working:

```rust
#[rattler::command]
fn add(a: u32, b: u32) -> Result<u32, String> {
    Ok(a + b)
}
```

The function is renamed to `add_impl`, and a wrapper `fn add(invoke: Invoke) -> InvokeResponse` is generated. The payload is a JSON object with one field per argument, in declaration order. Two special cases: no arguments ignore the payload, and one argument is the payload itself (`fn save(note: Note)` takes a `Note` object). A payload that does not deserialize returns `InvokeError::InvalidPayload`. `Ok(value)` becomes JSON; `Err(err)` becomes `InvokeError::App` with the error type's short name as `code`, `err.to_string()` as `message`, and the JSON of `err` as `data`.

## Design invariants

- The webview is the OS one (WKWebView, WebKitGTK, WebView2); Rattler never bundles a browser.
- Assets are embedded at compile time (`generate_context!` emits `include_bytes!`) and served over `rattler://`; an explicit `asset_resolver` can replace the embedded set.
- The runtime layer is runtime-neutral traits (`Runtime`, `RuntimeBackend`), and wry is one implementation of them.
- The ACL is default-deny: a command runs only with an allow match, and deny wins over allow.
- The C ABI uses two-phase buffers: call with an empty output buffer to size, then call again with `out_cap >= *out_len`.

## Why the runtime layer is neutral

`rattler-runtime` holds traits and plain attribute structs, not wry types. The app runtime (`rattler`) is written against those traits, so it never names a webview implementation. `rattler-runtime-wry` is the only crate that depends on tao/wry.

That split keeps the host runtime replaceable, lets the trait layer compile without native GUI dependencies, and confines platform webview quirks to one crate. The webview engine itself comes from the OS (WKWebView, WebKitGTK, WebView2); Rattler never bundles a browser.

## Security model

0.0.1 keeps only what guards against frontend compromise:

- **Local-only origin.** The webview only ever loads local assets.
- **Default-deny allowlist.** Every command must be granted by a capability.
- **Strict CSP.** Assets are served with a Content-Security-Policy header; `security.csp` overrides the builtin policy.

Assets are served through a custom protocol handler in `rattler::assets` with path traversal defense and MIME detection. There is no dev HTTP server: assets always go through the custom protocol.

Tauri's extra layers (plugin ACL scopes, isolation patterns, runtime authority) exist for multi-window plugin ecosystems and are not part of 0.0.1.
