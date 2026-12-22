# `examples/rattle-hello`

Minimal desktop UI written in **Rattle** calling RattleKit's high-level `extern "Rust"` facade (`rattlekit::rt`).

Unlike [`examples/rattle-backend`](../rattle-backend/README.md), this example:
- writes **zero** `unsafe`, `#[repr(C)]`, raw pointers, or two-phase C buffer code;
- lets `rattle shims` type-check every imported function (and `Send + Sync` / `Drop`) against `rustc`;
- opens a real OS webview window on the main thread while a spawned Rattle thread handles IPC commands (`greet`) and emits `tick` events;
- compiles and links without Bazel using `rattle object`, `rattle shims`, `rattle imports`, `cargo rustc`, and `rattle link --unproved`.

## Verified runs (`sgbox`, x86-64 AVX2 Linux)

Built with a Stage 2 `build/rattle` compiler from `anthropics/rattle` (sha256 `3afba12bb911d5190573d1c0f68495464d0339aaf7f8f4f2093ca90cd20c286c`, unproved).

### Real WebKitGTK 4.1 UI (`--features gui`)
- `cargo rustc --release --features gui` compiled `image/` against `rattlekit` (`wry` + WebKitGTK 4.1 + GTK3) and `rattle_hello.shims`.
- `rattle link --unproved` produced a **`4.2M`** executable.
- Running under `timeout 8s xvfb-run -a -s "-screen 0 1024x768x24"` printed:
  ```
  RATTLE_UI_IPC: greet received
  RATTLE_UI_IPC: replied + emitted tick
  RUN_RC=124
  ```
  proving live bidirectional JS ↔ Rattle IPC (`window.rattlekit.invoke("greet")` → Rattle worker thread → JSON reply + `tick` event) under strict CSP (`script-src 'self'`, `/app.js`, `/rattlekit.css`).

### Headless self-check (`default-features = false`)
- `cargo rustc --release --target x86_64-unknown-linux-musl` + `rattle link --unproved` produced a **`966K`** executable.
- Running it exited **`0`** (ACL reject, enqueue/pop, name check, JSON reply, event emit, empty queue, and `Drop` shims).

## Build steps (with a Stage 2+ `rattle` binary)

```sh
R=/path/to/rattle/build/rattle
S=/path/to/rattle/build/stage2
OUT=examples/rattle-hello/build-gui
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
  cargo rustc --release --features gui \
  --target-dir "$OUT/target" \
  --manifest-path "$IMG/Cargo.toml" --bin image \
  -- -Lnative="$IMG" -Clink-arg=-Wl,--build-id=sha1

"$R" link --unproved --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output "$OUT/rattle_hello" \
  --image "$OUT/target/release/image" \
  "$OUT/rattle_hello.object" "$S"/{core,os,access,heap,global,alloc,std}.object
chmod +x "$OUT/rattle_hello"
"$OUT/rattle_hello"
```
