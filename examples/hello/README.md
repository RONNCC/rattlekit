# hello

The smallest Rattler app: one `greet` command and one `tick` event.

```
hello/
├── rattler.json           app config (window "main", ui/ as frontend)
├── capabilities/default.json  what the webview may call
├── ui/                    HTML/JS frontend
├── backend/src/main.rt    Rattle backend (command handlers)
└── host/                  Rust binary that opens the window
```

## Run it

```sh
cd host
RATTLER_CONFIG=../rattler.json cargo run
```

A window opens. Clicking **greet** calls `invoke("greet", { name: "world" })`.

Without a linked backend, `greet` returns the ABI fallback error
(`no backend linked`), and the page shows it.

With the Rattle toolchain, `backend/src/main.rt` is compiled to a static
library and linked into the host, so `greet` replies
`{"message":"Hello, world!"}` and emits a `tick` event the page listens for.
The host reads `RATTLER_CONFIG`, falling back to `rattler.json` in its own
directory, so point it at the app root config as above.

## Permissions

`rattler.json` references `capabilities/default.json` (`"capabilities": ["default"]`), which allows `allow-greet` and `core:default` (listen/emit) for the `main` window. Anything else is denied.
