/*
 * C test stub implementing abi/rattlekit.h.
 *
 * NOT compiled from Rattle: this exists solely to exercise rattlekit's
 * Linux `backend` feature (`abi::Backend` as a `CommandHandler`) and
 * two-phase buffer protocol until a real Rattle compiler (`build/rattle`)
 * is available.
 */
#include "../../../abi/rattlekit.h"

#include <stdio.h>
#include <string.h>

static const rattlekit_host *g_host = NULL;

int rattlekit_app_init(const rattlekit_host *host) {
  if (!host || !host->abi_version) {
    return RATTLEKIT_ERR;
  }
  if (host->abi_version(host->user) != RATTLEKIT_ABI_VERSION) {
    return RATTLEKIT_ERR;
  }
  g_host = host;
  return RATTLEKIT_OK;
}

void rattlekit_app_shutdown(void) {
  g_host = NULL;
}

int rattlekit_dispatch(const char *command, size_t command_len,
                       const uint8_t *payload, size_t payload_len,
                       uint8_t *out, size_t out_cap, size_t *out_len) {
  char buf[256];
  int n;

  (void)payload;
  (void)payload_len;

  if (!out_len) {
    return RATTLEKIT_ERR;
  }

  if (command_len == 5 && memcmp(command, "greet", 5) == 0) {
    n = snprintf(buf, sizeof(buf), "{\"message\":\"hello from C stub\"}");
  } else {
    n = snprintf(buf, sizeof(buf), "{\"error\":\"unknown command\"}");
    if (n < 0 || (size_t)n >= sizeof(buf)) {
      return RATTLEKIT_ERR;
    }
    *out_len = (size_t)n;
    if (out && out_cap >= (size_t)n) {
      memcpy(out, buf, (size_t)n);
    }
    return RATTLEKIT_ERR;
  }

  if (n < 0 || (size_t)n >= sizeof(buf)) {
    return RATTLEKIT_ERR;
  }

  *out_len = (size_t)n;
  if (!out) {
    return RATTLEKIT_OK;
  }
  if (out_cap < (size_t)n) {
    return RATTLEKIT_BUFFER_TOO_SMALL;
  }
  memcpy(out, buf, (size_t)n);
  return RATTLEKIT_OK;
}
