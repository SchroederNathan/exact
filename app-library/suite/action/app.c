/* Typed C11 suite program for `action` (LLP 1279 D2, D6). */
#include "exact_types.h"

typedef struct { int unused; } ActionApp;

static void saveItem(ActionApp *app, exact_call *call, exact_str item) {
    (void)app;
    if (exact_str_eq_cstr(item, "bad")) {
        exact_fail(call, "E_REFUSED", "bad item");
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "saved:");
    exact_buf_append(&out, item.data, item.len);
    exact_answer_saveItem(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

EXACT_EXPORT(ActionApp, saveItem);
