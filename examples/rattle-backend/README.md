# rattle-backend

Minimal example showing how a Rust host links a backend over RattleKit's C ABI
(`abi/rattlekit.h`) and registers it with `Builder::invoke_handler(Backend::new())`.

## Status: C stub tested, NOT compiled from Rattle

**No Rattle-compiled binary is executed here.** Today, `run.sh` builds and links
`stub/backend_stub.c` (a C test double implementing `abi/rattlekit.h`), **not**
`backend/src/main.rt`.

### Exact blocker for running real Rattle code

Verified against `https://github.com/anthropics/rattle`:

1. **No prebuilt releases.** `https://api.github.com/repos/anthropics/rattle/releases`
   returns `[]`. The compiler (`build/rattle`) must be bootstrapped from source.
2. **x86-64 Linux with AVX2 only (no glibc).** `rattle/README.md` states:
   > Rattle only supports x86-64 Linux. You will need x86-64 Linux with AVX2,
   > 16 GiB of memory, about 10 GB of disk, network access, gcc, and Bazelisk
   > installed as `bazel`.
3. **Bootstrap cost.** `rattle/README.md` states:
   > Bootstrapping the compiler takes four to six hours on 12 cores with 32 GiB
   > of memory.
   On this arm64 host (Docker VM with 17 GiB RAM), Stage 0 (`antt`) built
   natively in 10m 07s (`cargo build --release --package antt`), but Stages 1–5
   require `x86_64-unknown-linux-musl` + AVX2 execution and 32 GiB RAM.
4. **How real linking works.** `rattle/bazel/rules.bzl` defines:
   - `rattle_exports(name, crate)`: C library exporting the symbol names from the
     crate (linked into the host image).
   - `rattle_join(name, crate, image)`: joins the Rattle code into that image.
     Always unproved (`rattle/docs/THREAT_MODEL_DETAILS.md`).

### What is needed to run real Rattle here

On an x86-64 Linux machine with AVX2 and >=32 GiB RAM:
1. Build `rattle`:
   ```sh
   (cd antt && rustup target add x86_64-unknown-linux-musl)
   cd rattle && ./bootstrap.sh
   ```
2. Compile `backend/src/main.rt` via Bazel `rattle_exports` + `rattle_join`
   (replacing `stub/backend_stub.c` in `build.rs`).
3. Run `./run.sh` to dispatch `greet` through the real Rattle-compiled library.

## Run with the C test stub (Linux)

```sh
./run.sh
```

This compiles `stub/backend_stub.c` into `libbackend_stub.a`, links it into
`rattle-backend` (`rattlekit` with `features = ["backend"]`), calls
`Backend::new().handle(Invoke::new(1, "greet", {"name": "world"}))`, prints the
JSON reply, and calls `Backend::shutdown()`.
