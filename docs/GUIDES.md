# Guides

Short recipes for common RattleKit work. For the protocol see
[IPCC.md](IPCC.md), for the backend contract [ABI.md](ABI.md), and for the
crate layout [ARCHITECTURE.md](ARCHITECTURE.md).

## Typed commands with state

`#[rattlekit::command]` turns a plain function into an IPC command. The
payload is deserialized into the arguments and the result is serialized back:

```rust
use serde::Deserialize;

#[derive(Deserialize)]
struct Note { title: String, body: String }

// One argument: the payload is that argument itself (`{"title":..,"body":..}`).
#[rattlekit::command]
fn save(note: Note) -> Result<u32, SaveError> {
    // ...
}

// Two or more arguments: the payload is an object with one field per argument.
#[rattlekit::command]
fn search(query: String, limit: usize) -> Result<Vec<Note>, SearchError> {
    // ...
}

rattlekit::Builder::new()
    .invoke_handler(rattlekit::generate_handler![save, search])
    .run(rattlekit::generate_context!())
```

- **Payload shape.** Zero arguments ignores the payload. One argument takes
  the payload directly (a bare `3` for `fn inc(n: u32)`, not `{"n": 3}`).
  Two or more take an object with one field per argument, in declaration
  order. Override with `payload = "arg"` or `payload = "object"`.
- **Raw.** `#[command(raw)]` skips parsing: the single argument is the
  `rattlekit::ipc::Invoke`, for commands that read the payload themselves.
- **Errors.** The function returns `Result<T, E>` with `T: Serialize` and
  `E: Serialize + Display`. `Err(e)` reaches the page as
  `InvokeError::App` with `e.to_string()` as `message`, the JSON of `e` as
  `data`, and as `code` the short name of `E` (`Error` for both `a::Error`
  and `b::Error`) or, with `#[command(code = "note_not_found")]`, that string.
- **Dependencies.** The crate needs `serde` (with `derive`), `serde_json`,
  and `rattlekit`.

State is shared with commands through a `Manager`, keyed by type:

```rust
use rattlekit::{ipc::{Invoke, InvokeResponse}, Manager};

struct Greeting { prefix: &'static str }

fn greet(invoke: Invoke, state: &Manager) -> InvokeResponse {
    let name = invoke.payload().get("name").and_then(|v| v.as_str()).unwrap_or("world");
    let greeting = state.state::<Greeting>();
    Ok(serde_json::json!({ "message": format!("{}, {name}!", greeting.prefix) }))
}

fn main() -> rattlekit::Result<()> {
    let state = Manager::new();
    state.add_state(Greeting { prefix: "Hello" });

    rattlekit::Builder::new()
        .manager(state.clone())
        .invoke_handler(move |invoke: Invoke| greet(invoke, &state))
        .run(rattlekit::generate_context!())
}
```

`Builder::manage(value)` inserts into the same manager, so `.manage(Greeting { .. })`
works instead of `add_state`.

`Manager::state::<T>()` panics when nothing of that type was added;
`try_state` returns `Option` instead. In 0.0.1 a command receives state
through a handler closure that captures the `Manager` (as
`examples/hello` does); `#[rattlekit::command]` arguments are payload
arguments only, and `Manager`/`AppHandle` are not injected into them yet.

## Multi-window apps

Each window is an entry in `app.windows` with a unique `label`:

```json
{ "app": { "windows": [
  { "label": "main", "title": "App", "width": 900, "height": 640 },
  { "label": "settings", "title": "Settings", "width": 480, "height": 360 }
] } }
```

- Labels are the routing key: the response and event maps are keyed by
  label, so a duplicate or empty label is a config error at load.
- Capabilities are scoped per window by the `windows` globs in each
  capability file. Give each window its own file (or its own glob), e.g.
  `{"identifier": "settings", "windows": ["settings"], "permissions": ["allow-save_settings"]}`.
  A capability with an empty window list is rejected, and a window matches a
  glob such as `"main"`, `"set*"` or `"*"`. Default deny: a window with no
  matching capability can call nothing.
- Open a window at run time with `AppHandle::create_window` from an
  `on_setup` hook or a command (see `crates/rattlekit/src/app.rs`).

## CSP customization

The `Content-Security-Policy` header is served on HTML responses only. Set
`app.security.csp` in `rattlekit.json`:

```json
{ "app": { "security": { "csp": "default-src 'self'; img-src 'self' data:" } } }
```

- Unset uses the builtin policy (`crates/rattlekit/src/assets.rs`,
  `DEFAULT_CSP`).
- A custom policy is served with the baseline
  `base-uri 'none'; form-action 'none'; object-src 'none'` appended. A
  directive your policy already names is kept as written (browsers take the
  first occurrence), so you can only tighten those, never drop them.
- The IPC path needs `connect-src` to include `ipc:` and
  `http://ipc.localhost` if you override `connect-src`; the default policy
  already does.

## Troubleshooting

**Linux: build fails on `webkit2gtk` / `gtk`.** Install the system libraries
(the set CI uses):

```sh
sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev pkg-config
```

**Linux: no display, or "failed to initialize GTK".** The webview needs an X
server. For a headless machine (CI, a container) run under Xvfb, as the
benchmarks do:

```sh
sudo apt-get install -y xvfb
xvfb-run -a cargo run
```

**macOS: nothing to install.** The webview is WKWebView from the OS; the
Xcode command line tools are enough. `rattlekit doctor` reports which tools
are present.

**`command_not_found` from the page.** Either the command is not in
`generate_handler!`, or the window's capability does not grant
`allow-<command>`. Both answer the same on purpose; check
`capabilities/*.json` and the window label.

**A payload fails with `invalid_payload`.** The payload does not match the
argument shape: one argument takes the value itself, two or more take an
object with one field per argument.
