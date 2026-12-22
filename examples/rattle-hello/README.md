# `examples/rattle-hello`

Minimal Rattle application calling RattleKit's high-level `extern "Rust"` facade (`rattlekit::rt`).

Unlike [`examples/rattle-backend`](../rattle-backend/README.md), this example:
- writes **zero** `unsafe`, `#[repr(C)]`, raw pointers, or two-phase C buffer code;
- lets `rattle shims` type-check every imported function against `rustc`;
- compiles and links without Bazel using `rattle object`, `rattle shims`, `rattle imports`, and `rattle link --unproved`.

> Status: **in progress** — currently exercises the headless `rattlekit::rt` loop (`--no-default-features`). Real WebKitGTK window spawning from `rattlekit::rt::App` will layer on top once the headless `extern "Rust"` link is proven end to end on `sgbox`.

## Build steps (with a stage 2+ `rattle` binary)

```sh
rattle object  --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output build/rattle_hello.object src/main.rt
rattle shims   --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output build/rattle_hello.shims src/main.rt
rattle imports --library-crates core,os,access,heap,global,alloc,std \
  --crate-name rattle_hello --output build/rattle_hello.imports build/rattle_hello.object
# link `#![no_main]` Rust image with `rattlekit` (--no-default-features) + shims + imports
rattle link --unproved --crate-name rattle_hello --output build/rattle_hello \
  --image build/image build/rattle_hello.object
```
