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
| `rattlekit-config` | `crates/rattlekit-config` | Parse `rattlekit.json` and capability files into a permission allowlist |
| `rattlekit-runtime` | `crates/rattlekit-runtime` | Runtime-neutral traits (`Runtime`, dispatches, window/webview attributes) |
| `rattlekit-runtime-wry` | `crates/rattlekit-runtime-wry` | The tao/wry implementation |
| `rattlekit-macros` | `crates/rattlekit-macros` | `generate_context!`, `generate_handler!` |
| `rattlekit-build` | `crates/rattlekit-build` | `build.rs` support |
| `rattlekit` | `crates/rattlekit` | App runtime: builder, IPC, ACL, events, assets, error |
| `rattlekit-cli` | `crates/rattlekit-cli` | `rattlekit init`, `dev`, `build`, `doctor` |

The C ABI lives in `abi/rattlekit.h`. `DESIGN.md` holds crate responsibilities and public contracts; read it before changing an interface.

Dependency direction is `config -> runtime -> runtime-wry -> rattlekit -> cli`. Do not add a reverse edge.

## Versioning

The workspace stays at `0.0.1` while the codebase is not working end to end. Bump to `0.1.0` once `rattlekit init && rattlekit dev` works, then follow semver.

`rattlekit init` pins the generated host to `tag = "v<version>"`, so every version bump needs a matching `v<version>` tag pushed: an untagged version generates a host that cannot fetch the framework from git.

## Commit style

Conventional Commits:

```
<type>(<scope>): <summary>
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `chore`, `ci`. Scope is the crate name where it applies, e.g. `fix(rattlekit-config): deny unknown fields`.

## License

Contributions are licensed under Apache-2.0 (see `LICENSE`).
