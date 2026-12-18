# Contributing

## Build and test

```sh
cargo build
cargo test
```

CI also runs `cargo fmt --check` and `cargo clippy --workspace -- -D warnings`. Run both before pushing.

## Where things live

| Crate | Path | Responsibility |
| --- | --- | --- |
| `rattler-config` | `crates/rattler-config` | Parse `rattler.json` and capability files into a permission allowlist |
| `rattler-runtime` | `crates/rattler-runtime` | Runtime-neutral traits (`Runtime`, dispatches, window/webview attributes) |
| `rattler-runtime-wry` | `crates/rattler-runtime-wry` | The tao/wry implementation |
| `rattler-macros` | `crates/rattler-macros` | `generate_context!`, `generate_handler!` |
| `rattler-build` | `crates/rattler-build` | `build.rs` support |
| `rattler` | `crates/rattler` | App runtime: builder, IPC, ACL, events, assets, error |
| `rattler-cli` | `crates/rattler-cli` | `rattler init`, `dev`, `build`, `doctor` |

The C ABI lives in `abi/rattler.h`. `DESIGN.md` holds crate responsibilities and public contracts; read it before changing an interface.

Dependency direction is `config -> runtime -> runtime-wry -> rattler -> cli`. Do not add a reverse edge.

## Versioning

The workspace stays at `0.0.1` while the codebase is not working end to end. Bump to `0.1.0` once `rattler init && rattler dev` works, then follow semver.

## Commit style

Conventional Commits:

```
<type>(<scope>): <summary>
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `chore`, `ci`. Scope is the crate name where it applies, e.g. `fix(rattler-config): deny unknown fields`.

## License

Contributions are licensed under Apache-2.0 (see `LICENSE`).
