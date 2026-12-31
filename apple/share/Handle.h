#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

/// Run off main. Each exchange copies its input and answers exactly once.
bool exact_share_refresh(const char *app, const char *directory, const char *group,
                         const char *record, uint64_t revision, uint64_t turn, uint64_t milliseconds,
                         void (*exchange)(const char *url, const char *headers, const uint8_t *body,
                                          size_t length, uint64_t milliseconds, void *done));
void exact_share_answer(void *done, uint16_t status, const uint8_t *body, size_t length);

/// A status of 0 is the first call. The outcome is 0 for refused, 1 for done and 2 for send.
size_t exact_share_handle(const uint8_t *ibc, size_t length, const char *name, const char *field,
                          const uint8_t *text, size_t count, uint64_t timeout_ms,
                          uint16_t status, const uint8_t *body, size_t size,
                          uint8_t *reply, size_t capacity, uint8_t *outcome);
