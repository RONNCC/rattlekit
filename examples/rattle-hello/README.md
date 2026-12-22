# `examples/rattle-hello`

Minimal Rattle application calling RattleKit's high-level `extern "Rust"` facade (`rattlekit::rt`).

Unlike [`examples/rattle-backend`](../rattle-backend/README.md), this example:
- writes **zero** `unsafe`, `#[repr(C)]`, raw pointers, or two-phase C buffer code;
- lets `rattle shims` type-check every imported function (and `Send + Sync` / `Drop`) against `rustc`;
- compiles and links without Bazel using `rattle object`, `rattle shims`, `rattle imports`, `cargo rustc`, and `rattle link --unproved`.

## Verified run (`sgbox`, x86-64 AVX2 Linux)

Verified end to end with a Stage 2 `build/rattle` compiler built from `anthropics/rattle` (sha256 `3afba12bb911d5190573d1c0f68495464d0339aaf7f8f4f2093ca90cd20c286c`, unproved):

- `rattle object`, `rattle shims`, and `rattle imports` succeeded on `src/main.rt`.
- `cargo rustc --release --target x86_64-unknown-linux-musl` compiled and type-checked `image/` (`rattle_hello.shims` + `rattle_hello.imports`) against `rattlekit` (`--no-default-features`).
- `rattle link --unproved` produced a **`966K`** executable at `build/rattle_hello`.
- Running `build/rattle_hello` exited **`0`** (passing ACL reject, command enqueue/pop, name check, JSON reply check, event emit check, empty queue check, and `Drop` shims).

## Status

- Verified headless (`rattlekit` with `default-features = false`).
- Next step: wire `rattlekit::rt::App::start` under `--features wry` to open a real WebKitGTK window on Linux desktop.

## Build steps (with a Stage 2+ `rattle` binary)

```sh
R=/path/to/rattle/build/rattle
S=/path/to/rattle/build/stage2
OUT=examples/rattle-hello/build
IMG=examples/rattle-hello/image
mkdir -p "$OUT"

DEPS=""
for c in core os access heap global alloc std; do
  DEPS="$DEPS --interface $S/$c.interface --codegen-interface $S/$c.codegen-interface"
done

"$R" object  --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output "$OUT/rattle_hello.object" --baseline $DEPS \
  examples/rattle-hello/src/main.rt
"$R" shims   --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output "$OUT/rattle_hello.shims" $DEPS \
  examples/rattle-hello/src/main.rt
"$R" imports --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output "$OUT/rattle_hello.imports" \
  "$OUT/rattle_hello.object" "$S"/{core,os,access,heap,global,alloc,std}.object

cp "$OUT/rattle_hello.shims" "$OUT/rattle_hello.imports" "$IMG/"
RUSTFLAGS=$(grep -o -- "-C[^\"]*" /path/to/rattle/bazel/rust.bzl | xargs) \
  cargo rustc --release --target x86_64-unknown-linux-musl \
  --target-dir "$OUT/target" \
  --manifest-path "$IMG/Cargo.toml" --bin image \
  -- -Lnative="$IMG" -Clink-arg=-Wl,--build-id=sha1

"$R" link --unproved --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output "$OUT/rattle_hello" \
  --image "$OUT/target/x86_64-unknown-linux-musl/release/image" \
  "$OUT/rattle_hello.object" "$S"/{core,os,access,heap,global,alloc,std}.object
chmod +x "$OUT/rattle_hello"
"$OUT/rattle_hello"
```
