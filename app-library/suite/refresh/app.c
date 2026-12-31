/* Typed C11 suite program for `refresh` (LLP 1279 step 5c). */
#include "exact_types.h"

typedef struct {
    uint64_t n;
} RefreshApp;

static void app_init(RefreshApp *app, exact_runtime *rt) {
    (void)rt;
    app->n = 1u;
}

static void readCounter(RefreshApp *app, exact_call *call) {
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "count:");
    exact_buf_fmt_u64(&out, app->n);
    exact_answer_readCounter(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void bumpOne(RefreshApp *app, exact_call *call) {
    app->n += 1u;
    exact_refresh(exact_call_runtime(call), "readCounter");
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "bumped:");
    exact_buf_fmt_u64(&out, app->n);
    exact_answer_bumpOne(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void on_refresh_all_timer(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    RefreshApp *app = (RefreshApp *)ud;
    exact_refresh_all(exact_call_runtime(call));
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "bumped-all:");
    exact_buf_fmt_u64(&out, app->n);
    exact_answer_bumpAll(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void bumpAll(RefreshApp *app, exact_call *call) {
    app->n += 1u;
    exact_timer_set(call, 5u, on_refresh_all_timer, NULL, app);
}

EXACT_EXPORT_APP(RefreshApp, app_init, NULL, readCounter, bumpOne, bumpAll);
