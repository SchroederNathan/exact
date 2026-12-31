/* Typed C11 suite program for `resource` (LLP 1279 D2, D6). */
#include "exact_types.h"

typedef struct { int unused; } ResourceApp;

static void greet(ResourceApp *app, exact_call *call, exact_str key) {
    (void)app;
    if (exact_str_eq_cstr(key, "bad")) {
        exact_fail(call, "E_REFUSED", "bad key");
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "hello:");
    exact_buf_append(&out, key.data, key.len);
    exact_answer_greet(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

EXACT_EXPORT(ResourceApp, greet);
