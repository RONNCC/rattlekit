# IPCC: the IPC protocol

Every frontend/backend message is one JSON envelope. The bridge JS is injected into the webview with `with_initialization_script`; it defines `window.__RATTLEKIT__` and `window.rattlekit`.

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
window.__RATTLEKIT__.resolve(id, ok, payload)
```

`ok` is a boolean. On success `payload` is the handler's JSON result. On failure it is an error object (below).

Host to JS, event:

```js
window.__RATTLEKIT__.emit(event, payload)
```

## bridge.js API

The injected bridge exposes exactly two calls:

```js
window.rattlekit = {
  invoke(command, payload, options),   // Promise resolving to the handler result
  listen(event, cb),                  // subscribe cb(payload) to backend events
}
```

`invoke` options:

- `timeoutMs`: how long to wait before rejecting with `{ error: "invoke timed out", code: "timeout", command }`. Default 30000. `0` disables the timeout.

`window.__RATTLEKIT__.resolve` and `window.__RATTLEKIT__.emit` are the low-level hooks the host calls; app code uses `window.rattlekit`.

## Error shape

A failed call rejects the promise with an error object carrying a stable `code`:

```json
{ "error": "message", "code": "code" }
```

The framework's codes:

| `code` | `error` | When |
|---|---|---|
| `command_not_found` | `command not found` | unknown command, or one the window's capabilities deny |
| `invalid_payload` | `invalid payload: <serde message>` | the payload does not deserialize into the command's arguments |
| `backend_error` | `backend error` | the command panicked or the backend failed |
| `busy` | `worker queue is full, try again` | the worker queue is full; also carries `"data": null` |
| `timeout` | `invoke timed out` | the bridge gave up waiting; also carries `command` |
| `bad payload` | `payload could not be sent` | the envelope could not be serialized or posted; also carries `command` |

The first four come from the host; `timeout` and `bad payload` are set by the bridge itself.

Two rejections happen before a command runs, and carry no `code` today, only `error`: a message that is not a valid envelope (bad JSON, missing or unknown fields) is answered `{"error":"invalid message"}`, and one over the 8 MiB limit `{"error":"message too large"}`. Both replies are sent only when the raw message names a top-level `id`; otherwise the invoke is left to the bridge's timeout.

An app error (`InvokeError::App`) uses the app's own code and may add `data`:

```json
{ "error": "message", "code": "NOTE_MISSING", "data": { "id": 42 } }
```

The one deliberately opaque case is the allowlist. A denied command is answered exactly like an unknown one (`{"error":"command not found"}`), so a caller cannot probe which commands exist or why it was denied. Every other failure is intentionally detailed, so apps can react: `invalid payload: <serde message>` for a payload that does not deserialize, `backend error` when the backend fails or panics, and the app's `code`, `message` and `data` for a handler's own error.

## Security rules

1. **Origin.** IPC is accepted only from the app's own origin, or the exact dev server origin in a debug build. The bridge is an initialization script, which on macOS and Linux runs in the main frame only (on Windows, wry injects into subframes too), so the origin check is the trust boundary.
2. **Allowlist.** A command runs only if a capability grants `allow-<command>`. `deny-<command>` wins over an allow. Nothing is allowed by default: with no capabilities, every command is denied.
3. **Opaque allowlist errors.** A denied command and an unknown command get the same `{"error":"command not found"}` answer, so a caller cannot probe the command table. Other errors are detailed on purpose (see Error shape).

Permission ids: `allow-<command>`, `deny-<command>`, and `core:default`. `core:default` is reserved for the framework's own host commands and grants none today: `listen`/`emit` are bridge-local, not host commands.
