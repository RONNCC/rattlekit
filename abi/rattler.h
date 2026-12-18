#ifndef RATTLER_ABI_H
#define RATTLER_ABI_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define RATTLER_ABI_VERSION 1

/* Return codes shared by every ABI function. */
#define RATTLER_OK 0
#define RATTLER_ERR 1
#define RATTLER_BUFFER_TOO_SMALL 2

/* Host-provided callbacks, valid for the lifetime of the app. */
typedef struct rattler_host {
  void *user;
  /* Queue an event for the webview. Thread-safe. Returns 0 on success. */
  int (*emit)(void *user, const char *event, size_t event_len,
              const uint8_t *payload, size_t payload_len);
  /* ABI version the host was built against. */
  uint32_t (*abi_version)(void *user);
} rattler_host;

/* Exported by the app backend. Host calls init once, shutdown at exit,
   dispatch for every command. Two-phase buffers: call with out == NULL
   to size, then again with out_cap >= *out_len. */
int rattler_app_init(const rattler_host *host);
void rattler_app_shutdown(void);
int rattler_dispatch(const char *command, size_t command_len,
                     const uint8_t *payload, size_t payload_len,
                     uint8_t *out, size_t out_cap, size_t *out_len);

#ifdef __cplusplus
}
#endif
#endif /* RATTLER_ABI_H */
