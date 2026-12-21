# C ABI

> Status: **experimental, opt-in.** `abi::Backend` implements `ipc::CommandHandler`, so an app can register `.invoke_handler(Backend::new())` on Linux with the `backend` feature (default off). Other platforms compile a stub that returns `AbiError::Unsupported` / `InvokeError::Backend`. The default IPC path still runs Rust `CommandHandler`s. No compiled Rattle backend is bundled or CI-tested here yet: see [Building the backend](#building-the-backend) and [`examples/rattle-backend`](../examples/rattle-backend/README.md).

The host (Rust) calls the app backend (Rattle) through the C contract in [`abi/rattlekit.h`](../abi/rattlekit.h). The Rust declarations live in `crates/rattlekit/src/abi.rs`.

## Version

`#define RATTLEKIT_ABI_VERSION 1`

The host passes its own version in `rattlekit_host.abi_version`. The backend must refuse to initialize if the host's version does not match the one it was built against.

## Return codes

| Code | Value | Meaning |
|------|-------|---------|
| `RATTLEKIT_OK` | 0 | success |
| `RATTLEKIT_ERR` | 1 | failure |
| `RATTLEKIT_BUFFER_TOO_SMALL` | 2 | output buffer smaller than the result |

## Host struct

Filled in by the host and valid for the lifetime of the app:

```c
typedef struct rattlekit_host {
  void *user;
  int (*emit)(void *user, const char *event, size_t event_len,
              const uint8_t *payload, size_t payload_len);
  uint32_t (*abi_version)(void *user);
} rattlekit_host;
```

- `user`: opaque pointer given back to each callback.
- `emit`: queues an event for the webview. Thread-safe. Returns 0 on success.
- `abi_version`: the ABI version the host was built against.

## Backend functions

```c
int  rattlekit_app_init(const rattlekit_host *host);
void rattlekit_app_shutdown(void);
int  rattlekit_dispatch(const char *command, size_t command_len,
                      const uint8_t *payload, size_t payload_len,
                      uint8_t *out, size_t out_cap, size_t *out_len);
```

The host calls `rattlekit_app_init` once, `rattlekit_dispatch` for every command, and `rattlekit_app_shutdown` at exit.

## Building the backend

Rattle's toolchain is Bazel-driven, and the backend is a **library** with no `main`, so it is built as exports joined into the host image, not as a binary:

- `rattle_exports`: exports the `#[no_mangle] extern "C"` functions (`rattlekit_app_init`, `rattlekit_dispatch`, ...) from the Rattle sources.
- `rattle_join`: links those objects into the host executable or shared object.

The Rattle side writes the C contract by hand with `extern "C"` declarations (as [`examples/rattle-backend/backend/src/main.rt`](../examples/rattle-backend/backend/src/main.rt) does) and mirrors `rattlekit_host` as a `#[repr(C)]` struct. Rattle's `extern "Rust"` path is an alternative for calling Rust items directly, with `rattle shims` generating type-checked Rust shims.

`rattle_join` always produces an unproved build (`rattle/docs/THREAT_MODEL_DETAILS.md`).

Rattle currently targets **x86-64 Linux with AVX2 only** (no glibc), which is why `abi.rs` compiles the real symbols only on `target_os = "linux"`. Upstream (`anthropics/rattle`) publishes no prebuilt compiler releases; bootstrapping `build/rattle` from source takes 4–6 hours on 12 x86-64 cores with 32 GiB RAM. Until a toolchain binary is available, `examples/rattle-backend/` exercises `Backend`'s `CommandHandler` path against a clearly labelled C test stub.

## Two-phase buffer protocol

`rattlekit_dispatch` writes its JSON result through a caller-provided buffer:

1. **Size.** Call with `out == NULL`. The backend sets `*out_len` to the result size in bytes and returns `RATTLEKIT_OK`.
2. **Fill.** Allocate `out_cap >= *out_len` and call again with the same input. The backend writes the result, sets `*out_len`, and returns `RATTLEKIT_OK`.

If `out_cap` is smaller than the result, the backend returns `RATTLEKIT_BUFFER_TOO_SMALL` and `*out_len` holds the required size. Any other failure returns `RATTLEKIT_ERR`.

`command` and `payload` are byte slices with explicit lengths; neither is NUL-terminated.

### The sizing call runs the handler

The size call is not a dry run: the backend has no separate size function, so it runs the handler to learn the result's length. The host calls the handler twice, once to size and once to fill (and may retry the fill if the answer grew, see `dispatch_two_phase` in `abi.rs`).

The handler therefore must obey two rules:

- **Pure on the sizing call.** A handler may be called more than once for one command with no side effect between the calls. It must return the same answer for the same input, and it must not mutate state, emit events, write files or append rows on any call it makes.
- **Non-idempotent work must be safe to repeat, or deferred.** Work that cannot repeat safely (an emit, a write) must be idempotent, or done only once after the final fill call (or after the handler returns), never on the sizing call.

A future ABI version may add a size-only flag so the backend can size without running the handler; v1 has none, so the contract above stands for every backend.

## Threading

- `rattlekit_app_init` is called once and `rattlekit_app_shutdown` at exit; the header fixes no other ordering.
- `emit` is documented as thread-safe: the backend may call it from any thread it runs work on.
- The header does not specify dispatch concurrency, so the backend must tolerate the calls the host makes; the host is the only caller.

## Memory ownership

- **Input buffers are host-owned.** `command` and `payload` are valid only for the duration of the call. The backend must copy anything it needs to keep.
- **Output is backend-owned until the call returns.** The backend writes into `out`; the host owns `out`. The host must copy the result out before returning from its own handling of the call.
- **No allocation crosses the boundary.** Neither side frees memory allocated by the other. `rattlekit_host` stays valid for the app's lifetime, and `user` is owned by the host.

## Example

```c
static int host_emit(void *user, const char *event, size_t event_len,
                     const uint8_t *payload, size_t payload_len) { /* queue */ return 0; }
static uint32_t host_abi_version(void *user) { return RATTLEKIT_ABI_VERSION; }

int main(void) {
  rattlekit_host host = { .user = NULL, .emit = host_emit, .abi_version = host_abi_version };
  if (rattlekit_app_init(&host) != RATTLEKIT_OK) return 1;

  size_t len = 0;
  rattlekit_dispatch("greet", 5, (const uint8_t *)"{}", 2, NULL, 0, &len);
  uint8_t *out = malloc(len);
  rattlekit_dispatch("greet", 5, (const uint8_t *)"{}", 2, out, len, &len);

  fprintf(stdout, "%.*s\n", (int)len, out);
  free(out);
  rattlekit_app_shutdown();
  return 0;
}
```
