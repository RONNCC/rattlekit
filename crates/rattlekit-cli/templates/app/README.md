# {{name}}

A desktop app built with [RattleKit](https://github.com/RONNCC/rattlekit) and
[Rattle](https://github.com/anthropics/rattle).

## Layout

```
{{name}}/
├── rattlekit.json        framework config
├── capabilities/       what the webview may call
├── ui/                 HTML/CSS/JS frontend
├── backend/            Rattle backend (command handlers, C ABI exports)
└── host/               Rust binary that opens the window and runs the commands
```

`rattlekit dev` and `rattlekit build` compile `backend/`, but the backend
library is **not linked into the host** in 0.0.1: the C ABI is experimental and
not wired in yet, so backend commands do not run. The host's own commands are
what the UI calls.

## Develop

```sh
rattlekit dev
```

## Build

```sh
rattlekit build
```

## Host dependencies

The host pulls the RattleKit crates from git:

```toml
rattlekit = { git = "https://github.com/RONNCC/rattlekit", tag = "v{{version}}" }
rattlekit-build = { git = "https://github.com/RONNCC/rattlekit", tag = "v{{version}}" }
```

If you are developing the framework itself, point those at your checkout:

```toml
rattlekit = { path = "../../../../crates/rattlekit" }
rattlekit-build = { path = "../../../../crates/rattlekit-build" }
```

`../../../../` is the placeholder path from `host/` back to a RattleKit repo
root; adjust it to wherever your checkout lives.
