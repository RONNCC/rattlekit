# Notes

A two-pane notes app on RattleKit: searchable list on the left, editor on the
right. Notes are stored by the Rust host, so they survive a restart.

## What it shows

- Six commands over the IPC bridge: `notes_list`, `note_get`, `note_create`,
  `note_save`, `note_delete`, `notes_search`. Every one is allow-listed in
  `capabilities/default.json`.
- Backend state in a `static Mutex<Store>` in `host/src/main.rs`, persisted as
  JSON after every change.
- Debounced saving (400 ms) in the UI; the "saved" indicator appears only
  after the backend replies.
- Inline delete confirmation, empty and no-results states, focus rings, and
  reduced-motion support.

## Layout

```
notes/
├── rattlekit.json               app config (window "main", 1040x720, ui/ as frontend)
├── capabilities/default.json  what the webview may call
├── host/                      Rust binary: the note store and its commands
│   ├── Cargo.toml
│   ├── build.rs
│   └── src/main.rs
└── ui/                        HTML/CSS/JS frontend
    ├── index.html
    ├── styles.css
    └── main.js
```

## Build and run

```sh
cd host
RATTLEKIT_CONFIG=../rattlekit.json cargo run
```

The bridge is `window.rattlekit.invoke(command, payload)` (a Promise) and
`window.rattlekit.listen(name, cb)`.

## Where notes persist

The host writes `notes.json` into the app's data directory, resolved at startup
from `AppHandle::app_data_dir()` and keyed by the config identifier
(`com.rattlekit.notes`): `~/Library/Application Support/com.rattlekit.notes` on
macOS, `$XDG_DATA_HOME/com.rattlekit.notes` (or `~/.local/share/...`) on Linux,
`%APPDATA%\com.rattlekit.notes` on Windows. Writes go through
`notes.json.tmp` and a rename, so a crash never leaves a half-written file.

Delete that file to start over; the app seeds three notes on the next launch. A
file that exists but is not valid notes data is moved to `notes.json.bak` at
startup and reported on stderr; it is never overwritten.
