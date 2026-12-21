# build-chain

End-to-end build chain for a RattleKit app. `run.sh` walks every stage from
source to a running host binary and asserts each one, so a break anywhere in
the chain fails the script with the stage name.

```
build-chain/
├── rattlekit.json               app config (window "main", ui/, capabilities)
├── capabilities/default.json  file capability, parsed by the CLI path
├── ui/                       frontend (index.html + main.js), embedded into the host binary
├── host/                      Rust binary that opens the window
│   ├── build.rs               rattlekit_build::build()
│   └── src/main.rs            generate_context! + generate_handler![ping]
└── run.sh                     the chain
```

## Run it

```sh
bash examples/build-chain/run.sh
```

From the repo root on macOS. The host stage needs a display session (the
webview is created on the main thread). Expect one `PASS` line per stage and
`build chain OK`, exit 0.

## Stages

1. **cli**: `cargo build -p rattlekit-cli` and the `rattlekit` binary exists.
2. **host**: `cargo build` of `host/` with `RATTLEKIT_CONFIG` pointing at
   `rattlekit.json`. This runs `rattlekit-build`'s build script (config found,
   `rerun-if-changed` for config, capabilities and UI) and the macros
   (`generate_context!` embeds the config and UI, `generate_handler!` builds
   the `ping` dispatch). Capabilities are parsed here: a bad file or bad
   permission string in `rattlekit.json` or `capabilities/default.json` fails
   the build.
3. **assets**: the UI marker `build-chain-marker-7f3a` from `ui/index.html` is
   found in the host binary, proving `frontendDist` files were compiled in.
4. **smoke**: the host runs under `run_limited` for 15 s (`RATTLEKIT_SMOKE_SECONDS`). Exit 124 (the limit stopped it)
   passes; any other exit means it crashed.
5. **cli-run**: `rattlekit doctor` runs and exits 0 or 1 (1 when the `rattle`
   toolchain is missing), never a panic.

## What it proves

The whole chain hangs together: the CLI compiles, a generated-style app builds
through `rattlekit-build` plus the macros, its frontend really lands in the
binary, and the resulting binary starts, opens its window and keeps running
until it is killed. It does not prove anything about a linked Rattle backend
(`backend/`): that needs the `rattle` toolchain.
