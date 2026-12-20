#ifndef RATTLEKIT_ABI_H
#define RATTLEKIT_ABI_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

#define RATTLEKIT_ABI_VERSION 1

/* Return codes shared by every ABI function. */
#define RATTLEKIT_OK 0
#define RATTLEKIT_ERR 1
#define RATTLEKIT_BUFFER_TOO_SMALL 2

/* Host-provided callbacks, valid for the lifetime of the app. */
typedef struct rattlekit_host {
  void *user;
  /* Queue an event for the webview. Thread-safe. Returns 0 on success. */
  int (*emit)(void *user, const char *event, size_t event_len,
              const uint8_t *payload, size_t payload_len);
  /* ABI version the host was built against. */
  uint32_t (*abi_version)(void *user);
} rattlekit_host;

/* Exported by the app backend. Host calls init once, shutdown at exit,
   dispatch for every command. Two-phase buffers: call with out == NULL
   to size, then again with out_cap >= *out_len. */
int rattlekit_app_init(const rattlekit_host *host);
void rattlekit_app_shutdown(void);
int rattlekit_dispatch(const char *command, size_t command_len,
                     const uint8_t *payload, size_t payload_len,
                     uint8_t *out, size_t out_cap, size_t *out_len);

#ifdef __cplusplus
}
#endif
#endif /* RATTLEKIT_ABI_H */
