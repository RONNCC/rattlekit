# IPCC: the IPC protocol

Every frontend/backend message is one JSON envelope. The bridge JS is injected into the webview with `with_initialization_script`; it defines `window.__RATTLER__` and `window.rattler`.

## Envelope

JS to host, posted with `window.ipc.postMessage`:

```js
window.ipc.postMessage(JSON.stringify({ id, command, payload }))
```

- `id`: request id, echoed in the response.
- `command`: command name, checked against the allowlist.
- `payload`: any JSON value passed to the handler.

Host to JS, response:

```js
window.__RATTLER__.resolve(id, ok, payload)
```

`ok` is a boolean. On success `payload` is the handler's JSON result. On failure it is an error object (below).

Host to JS, event:

```js
window.__RATTLER__.emit(event, payload)
```

## bridge.js API

The injected bridge exposes exactly two calls:

```js
window.rattler = {
  invoke(command, payload),   // Promise resolving to the handler result
  listen(event, cb),          // subscribe cb(payload) to backend events
}
```

`window.__RATTLER__.resolve` and `window.__RATTLER__.emit` are the low-level hooks the host calls; app code uses `window.rattler`.

## Error shape

A failed call resolves with `ok = false` and a payload of the form:

```json
{ "error": "message" }
```

Errors are generic. A denied command or an unknown command does not reveal whether the command exists or why it was denied.

## Security rules

1. **Origin.** IPC is accepted only from the app's own origin, or the exact dev server origin in a debug build. The bridge is injected into every frame, so the origin check is the trust boundary.
2. **Allowlist.** A command runs only if a capability grants `allow-<command>`. `deny-<command>` wins over an allow. Nothing is allowed by default: with no capabilities, every command is denied.
3. **Generic errors.** Rejections return the same generic error shape, so a caller cannot probe the command table.

Permission ids: `allow-<command>`, `deny-<command>`, and `core:default`. `core:default` is reserved for the framework's own host commands and grants none today: `listen`/`emit` are bridge-local, not host commands.
