# {{name}}

A desktop app built with [Rattler](https://github.com/RONNCC/rattler) and
[Rattle](https://github.com/anthropics/rattle).

## Layout

```
{{name}}/
├── rattler.json        framework config
├── capabilities/       what the webview may call
├── ui/                 HTML/CSS/JS frontend
├── backend/            Rattle backend (command handlers, C ABI exports)
└── host/               Rust binary that links the backend and opens the window
```

## Develop

```sh
rattler dev
```

## Build

```sh
rattler build
```

## Host dependencies

The host pulls the Rattler crates from git:

```toml
rattler = { git = "https://github.com/RONNCC/rattler" }
rattler-build = { git = "https://github.com/RONNCC/rattler" }
```

If you are developing the framework itself, point those at your checkout:

```toml
rattler = { path = "../../../../crates/rattler" }
rattler-build = { path = "../../../../crates/rattler-build" }
```

`../../../../` is the placeholder path from `host/` back to a Rattler repo
root; adjust it to wherever your checkout lives.
