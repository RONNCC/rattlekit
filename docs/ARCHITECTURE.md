# Architecture

RattleKit 0.0.1 is a Tauri-like desktop framework for apps written in Rattle. A Rust host owns the window and webview. The C ABI for a Rattle backend is experimental and not wired in 0.0.1: the host dispatches only to Rust commands.

## Crate layering

Dependency direction, top depends on bottom:

```
                 rattlekit-cli
                     │
                  rattlekit
                 ╱   │   ╲
   rattlekit-runtime-wry │  rattlekit-macros / rattlekit-build
                 │     │
         rattlekit-runtime│
                 ╲     │
              rattlekit-config
```

| Crate | Responsibility |
|-------|----------------|
| `rattlekit-config` | Parse `rattlekit.json` (strict JSON, `$schema` allowed, unknown fields denied), capability files, resolve permissions into an allowlist |
| `rattlekit-runtime` | Runtime-neutral traits only: `Runtime` (entry point: `new`, `handle`, `run`), `RuntimeBackend` (window/webview creation, `run_on_main_thread`, `evaluate_script`, `event_proxy`), `RuntimeHandle`, plus `WindowId`/`WebviewId` and window/webview attributes (label, title, width, height, url). No wry. |
| `rattlekit-runtime-wry` | The tao/wry implementation: `WryRuntime` implements `Runtime`, and `WryRuntimeHandle` adds wry-specific operations. `WryRuntime::new()?.run(\|handle: &RuntimeHandle\| { ... })` builds windows in the callback. |
| `rattlekit` | App runtime: `Builder` (invoke_handler, assets), `App`, `Manager` (state), `ipc`, `acl`, `event`, `abi`, `assets`, `error` |
| `rattlekit-macros` | `generate_context!` (reads config at compile time via `RATTLEKIT_CONFIG` or `rattlekit.json` in `CARGO_MANIFEST_DIR`, embeds assets and referenced capability files) and `generate_handler!` (dispatch closure over a command name) |
| `rattlekit-build` | `build()` for build.rs: `cargo:rerun-if-changed` for config, capabilities and the ui dir |
| `rattlekit-cli` | `rattlekit init [path]`, `dev`, `build`, `doctor`; shells out to `cargo` and `rattle` |

## Request lifecycle

A frontend call travels one way, and the reply comes back the same path:

1. **ipc** (JS). The injected bridge (`assets/bridge.js`) exposes `window.rattlekit.invoke(command, payload, options)`, which posts `{id, command, payload}` as one JSON envelope with `window.ipc.postMessage`.
2. **ipc** (host). The host parses the envelope and looks up the command.
3. **acl**. The allowlist is checked. A command that is not allowed is rejected with a generic error; `deny-` entries win over `allow-`.
4. **backend**. The `CommandHandler` runs the command in the host process and returns JSON. 0.0.1 dispatches only to Rust typed commands. The Rattle backend C ABI (`rattlekit_dispatch`, two-phase buffer, see [ABI.md](ABI.md)) is experimental and not wired into the default IPC path: no build calls it. The Linux backend exists behind the `backend` feature; elsewhere the ABI functions are stubs that return `Unsupported`.
5. **response**. The host calls `window.__RATTLEKIT__.resolve(id, ok, payload)` in the webview.

Events skip the request path: the host's `emit` callback forwards through `event::emit_to_frontend`, which delivers to the webview as `window.__RATTLEKIT__.emit(event, payload)`.

## Typed commands

`#[rattlekit::command]` wraps a plain function into an IPC command, so `generate_handler![add]` keeps working:

```rust
#[rattlekit::command]
fn add(a: u32, b: u32) -> Result<u32, String> {
    Ok(a + b)
}
```

`add` keeps its name and signature, so Rust code still calls `add(1, 2)`; the macro adds a hidden `__cmd__add(invoke: Invoke) -> InvokeResponse` wrapper that `generate_handler!` dispatches to. The payload shape follows the argument count: no arguments ignore the payload, one argument is the payload itself (`fn save(note: Note)` takes a `Note` object), and two or more arguments are a JSON object with one field per argument, in declaration order. `payload = "arg"` or `payload = "object"` overrides that, and `#[command(raw)]` passes the `Invoke` straight through. A payload that does not deserialize returns `InvokeError::InvalidPayload`. `Ok(value)` becomes JSON; `Err(err)` becomes `InvokeError::App` with the error type's short name as `code`, `err.to_string()` as `message`, and the JSON of `err` as `data`.

## Design invariants

- The webview is the OS one (WKWebView, WebKitGTK, WebView2); RattleKit never bundles a browser.
- Assets are embedded at compile time (`generate_context!` emits `include_bytes!`) and served over `rattlekit://`; an explicit `asset_resolver` can replace the embedded set.
- The runtime layer is runtime-neutral traits (`Runtime`, `RuntimeBackend`), and wry is one implementation of them.
- The ACL is default-deny: a command runs only with an allow match, and deny wins over allow.
- The C ABI uses two-phase buffers: call with an empty output buffer to size, then call again with `out_cap >= *out_len`.

## Why the runtime layer is neutral

`rattlekit-runtime` holds traits and plain attribute structs, not wry types. The app runtime (`rattlekit`) is written against those traits, so it never names a webview implementation. `rattlekit-runtime-wry` is the only crate that depends on tao/wry.

That split keeps the host runtime replaceable, lets the trait layer compile without native GUI dependencies, and confines platform webview quirks to one crate. The webview engine itself comes from the OS (WKWebView, WebKitGTK, WebView2); RattleKit never bundles a browser.

## Security model

0.0.1 keeps only what guards against frontend compromise:

- **Origin is the trust boundary.** The bridge is injected as an initialization script, which on macOS and Linux wry runs in the main frame only (not subframes), so any page loaded in that frame can call it. The host therefore accepts IPC only from the app's own origin (`rattlekit://localhost`) or, in development, the exact dev server origin. Anything else is dropped before dispatch.
- **Dev URL is debug-only.** `rattlekit dev` (or `build.devUrl`) points the webview at a frontend dev server instead of the embedded assets. Only that exact origin (scheme, host, port) is trusted, and only while it is configured. `build.devUrl` must be `null` in a shipped build: the dev server is trusted as-is, so never ship a `rattlekit.json` with it set.
- **Default-deny allowlist.** Every command must be granted by a capability.
- **Strict CSP.** Assets are served with a Content-Security-Policy header; `security.csp` overrides the builtin policy. The builtin policy is `script-src 'self'`, so an inline `<script>` in an app page is blocked: put scripts in their own file. `style-src` allows inline styles.

Assets are served through a custom protocol handler in `rattlekit::assets` with path traversal defense and MIME detection. A normal run has no dev HTTP server: assets go through the custom protocol. Only `rattlekit dev` with a dev URL loads over HTTP.

## Commands and capabilities

0.0.1 has one command system: **Rust typed commands**, `#[rattlekit::command]` functions dispatched by `generate_handler!` in the host process (see above). Each runs through the ACL, keyed by command name.

The **Rattle ABI** (commands implemented in the Rattle backend and called over the C ABI, see [ABI.md](ABI.md)) is experimental and not wired in 0.0.1. When it is wired, it will go through the same ACL.

`app.security.capabilities` entries are either a file reference or inline JSON. A reference resolves by file name under `capabilities/` next to `rattlekit.json`: `"capabilities/default.json"` and the bare `"default"` both name `capabilities/default.json`. `generate_context!` embeds each referenced file at compile time (keyed by file stem); inline capabilities are handled at runtime.

Permission ids are `allow-<command>`, `deny-<command>` and `core:default`. `core:default` is reserved for the framework's own host commands and currently grants nothing: `event:listen`/`event:emit` are bridge-local, not host commands.

Tauri's extra layers (plugin ACL scopes, isolation patterns, runtime authority) exist for multi-window plugin ecosystems and are not part of 0.0.1.
