# hello

The smallest RattleKit app: one `greet` command.

```
hello/
├── rattlekit.json           app config (window "main", ui/ as frontend)
├── capabilities/default.json  what the webview may call
├── ui/                    HTML/JS frontend
├── backend/src/main.rt    Rattle backend (command handlers)
└── host/                  Rust binary that opens the window
```

## Run it

```sh
cd host
RATTLEKIT_CONFIG=../rattlekit.json cargo run
```

A window opens. Clicking **greet** calls `invoke("greet", { name: "world" })`.
Each greet also emits one `tick` event (`emit_to_frontend`), which the page
appends under the button.

`greet` is a Rust command in `host/src/main.rs`: it replies
`{"message":"Hello, world!"}`, reading the greeting prefix from state
registered with `Builder::manage`.

`backend/src/main.rt` is the same command written for the Rattle backend. It
only builds with the Rattle toolchain, and the C ABI is not wired into the
default IPC path: the Rust host does not link it.

The host reads `RATTLEKIT_CONFIG`, falling back to `rattlekit.json` in its own
directory, so point it at the app root config as above.

## Permissions

`rattlekit.json` references `capabilities/default.json` (`"capabilities": ["default"]`), which allows `allow-greet` for the `main` window. Anything else is denied.

`core:default` is also listed there, but it grants nothing today: `listen` and `emit` are implemented in the bridge JS, not as host commands (`CORE_DEFAULT_COMMANDS` is empty).
