# Instrument

The flagship example and the app the benchmarks measure: a paper-instrument
dashboard where every value on screen comes from a real command or event.
Four commands, a live event feed, an uptime meter and a sandboxed directory
listing.

![The Instrument example: paper-instrument design with live tick events](../../docs/images/instrument.png)

## What it shows

- **Commands over the IPC bridge.** `window.rattlekit.invoke(command, payload)`
  (a Promise) calls four host commands, each allow-listed in
  `capabilities/default.json`:
  - `greet` takes `{ name }` from the form and replies
    `{ message: "Hello, <name>!" }`.
  - `system_info` replies `{ os, arch, family, cpus, host }`: the target
    constants, the core count, and the hostname (`HOSTNAME`, `COMPUTERNAME`,
    or `uname -n`).
  - `uptime` replies `{ seconds }`, seconds since the app started. The page
    fetches it once and then renders locally from `performance.now()`,
    re-syncing every 30 s and on tab focus.
  - `read_dir` takes `{ path }` and lists a directory, but only inside the
    process working directory: the path is canonicalized before the prefix
    check, so `..` and symlinks cannot escape.
- **Events.** A plain thread in `main` emits `tick` once a second with
  `rattlekit::event::emit_to_frontend("tick", json!({ "n": n }))`. The page
  subscribes with `window.rattlekit.listen("tick", cb)` and keeps the last 50
  in a scrolling feed.
- **Stale state.** If `uptime` fails three times the numeral goes stale and
  stops pretending to be live, until a resync succeeds.
- **Graceful degradation.** Without the bridge (opened in a plain browser)
  the page shows a "backend unreachable" notice instead of blank fields.

## Layout

```
instrument/
├── rattlekit.json             app config (window "main", 980x720, ui/ as frontend)
├── capabilities/default.json  what the webview may call
├── host/                      Rust binary: the commands and the tick thread
│   ├── Cargo.toml
│   ├── build.rs
│   └── src/main.rs
└── ui/                        HTML/CSS/JS frontend
    ├── index.html
    ├── styles.css
    └── main.js
```

The commands are written with `#[rattlekit::command]`: `greet`, `system_info`,
`uptime`, and `read_dir` deserialize their JSON object payload directly and
return `Result<serde_json::Value, String>`. `generate_handler![greet,
system_info, uptime, read_dir]` dispatches to them.

## Run it

From this directory:

```sh
rattlekit dev
```

Or run the host directly:

```sh
cd host
RATTLEKIT_CONFIG=../rattlekit.json cargo run
```

`rattlekit dev` walks up to `rattlekit.json`, builds the host with `cargo`,
and opens the window. The host itself reads `RATTLEKIT_CONFIG`, falling back
to `rattlekit.json` in its own directory. A window opens; the ledger fills in,
the tick feed starts, and the uptime numeral counts.

Release build (the one the benchmarks measure):

```sh
cd host
RATTLEKIT_CONFIG=../rattlekit.json cargo build --release
```

The bridge is `window.rattlekit.invoke(command, payload)` and
`window.rattlekit.listen(name, cb)`; `window.rattlekit.windowLabel` is the
window's config label.

## Permissions

`rattlekit.json` references `capabilities/default.json`
(`"capabilities": ["default"]`), which grants the `main` window
`allow-greet`, `allow-system_info`, `allow-uptime` and `allow-read_dir`.
Anything else is denied, and a denied command is answered like an unknown one
(see [docs/IPCC.md](../../docs/IPCC.md)).

## CSP

`rattlekit.json` sets `"csp": "default-src 'self'"`. The runtime appends its
baseline (`base-uri 'none'; form-action 'none'; object-src 'none'`) to every
custom policy, so the served header is
`default-src 'self'; base-uri 'none'; form-action 'none'; object-src 'none'`.
