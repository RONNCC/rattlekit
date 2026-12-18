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
| `rattler-runtime` | Runtime-neutral traits only: `Runtime`, `RuntimeHandle`, `WindowDispatch`, `WebviewDispatch`, plus window/webview attributes (label, title, width, height, url). No wry. |
| `rattler-runtime-wry` | The tao/wry implementation. Entry `WryRuntime::run(app: Runner)`, where `Runner` is an `FnOnce(&RuntimeHandle)` the app uses to build windows. |
| `rattler` | App runtime: `Builder` (invoke_handler, assets), `App`, `Manager` (state), `ipc`, `acl`, `event`, `abi`, `assets`, `error` |
| `rattler-macros` | `generate_context!` (reads config at compile time via `RATTLER_CONFIG` or `rattler.json` in `CARGO_MANIFEST_DIR`, embeds assets) and `generate_handler!` (dispatch closure over a command name) |
| `rattler-build` | `build()` for build.rs: `cargo:rerun-if-changed` for config, capabilities and the ui dir; `cfg` aliases |
| `rattler-cli` | `rattler init [path]`, `dev`, `build`, `doctor`; shells out to `cargo` and `rattle` |

## Request lifecycle

A frontend call travels one way, and the reply comes back the same path:

1. **ipc** (JS). The injected bridge exposes `window.rattler.invoke(command, payload)`, which posts `{id, command, payload}` as one JSON envelope with `window.ipc.postMessage`.
2. **ipc** (host). The host parses the envelope and looks up the command.
3. **acl**. The allowlist is checked. A command that is not allowed is rejected with a generic error; `deny-` entries win over `allow-`.
4. **backend**. The host calls `rattler_dispatch` in the Rattle backend over the C ABI (two-phase buffer, see [ABI.md](ABI.md)). The backend runs the handler and returns JSON.
5. **response**. The host calls `window.__RATTLER__.resolve(id, ok, payload)` in the webview.

Events skip the request path: the backend or host calls the host `emit` callback, and the host forwards it as `window.__RATTLER__.emit(event, payload)`.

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
