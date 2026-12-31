/* Typed C11 suite program for `concurrent` (LLP 1279 D2, D6). */
#include "exact_types.h"

typedef struct {
    exact_str bg;
} ConcurrentApp;

static void app_close(ConcurrentApp *app) {
    exact_str_free(&app->bg);
}

static void fastCall(ConcurrentApp *app, exact_call *call, double n) {
    (void)app;
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "fast:");
    exact_buf_fmt_i64(&out, (int64_t)n);
    exact_answer_fastCall(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void on_slow(exact_call *call, const exact_http_reply *reply, void *ud) {
    (void)ud;
    if (!reply->ok) {
        exact_fail_str(call, exact_str_lit("E_HTTP"), reply->error);
        return;
    }
    exact_answer_slowCall(call, exact_str_from_bytes(reply->body));
}

static void slowCall(ConcurrentApp *app, exact_call *call, exact_str kind) {
    (void)app;
    if (exact_str_eq_cstr(kind, "bad")) {
        exact_fail(call, "E_REFUSED", "bad call");
        return;
    }
    exact_http_req req = exact_http_get("https://api.example.test/slow");
    exact_http_send(call, &req, on_slow, NULL);
}

typedef struct {
    size_t total;
    size_t done;
    bool failed;
    exact_str *bodies;
} fan_state;

typedef struct {
    fan_state *state;
    size_t index;
} fan_slot;

static void fan_state_free(void *raw) {
    fan_state *st = (fan_state *)raw;
    if (!st) return;
    for (size_t i = 0; i < st->total; i++) exact_str_free(&st->bodies[i]);
    free(st->bodies);
    free(st);
}

static void fan_slot_free(void *raw) { free(raw); }

static void on_fan_reply(exact_call *call, const exact_http_reply *reply, void *ud) {
    fan_slot *slot = (fan_slot *)ud;
    fan_state *st = slot->state;
    size_t idx = slot->index;
    free(slot);
    if (st->failed) return;
    if (!reply->ok) {
        st->failed = true;
        exact_fail_str(call, exact_str_lit("E_HTTP"), reply->error);
        fan_state_free(st);
        return;
    }
    st->bodies[idx] = exact_str_dup(exact_str_from_bytes(reply->body));
    st->done++;
    if (st->done < st->total) return;

    exact_buf out;
    exact_buf_init(&out);
    if (st->total < 35u) {
        exact_buf_fmt_u64(&out, st->total);
    } else {
        exact_str a = st->bodies[0], b = st->bodies[17], c = st->bodies[34];
        bool ok = true;
        for (size_t i = 0; i < 17u; i++) if (!exact_str_eq(st->bodies[i], a)) ok = false;
        for (size_t i = 17u; i < 34u; i++) if (!exact_str_eq(st->bodies[i], b)) ok = false;
        for (size_t i = 34u; i < st->total; i++) if (!exact_str_eq(st->bodies[i], c)) ok = false;
        if (!ok) {
            exact_buf_cstr(&out, "mismatch");
        } else {
            exact_buf_fmt_u64(&out, st->total);
            exact_buf_push(&out, ':');
            exact_buf_append(&out, a.data, a.len);
            exact_buf_push(&out, ':');
            exact_buf_append(&out, b.data, b.len);
            exact_buf_push(&out, ':');
            exact_buf_append(&out, c.data, c.len);
        }
    }
    exact_answer_fanOut(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
    fan_state_free(st);
}

static void fanOut(ConcurrentApp *app, exact_call *call, double count) {
    (void)app;
    size_t total = count > 0.0 ? (size_t)count : 0u;
    if (total == 0u) {
        exact_answer_fanOut(call, exact_str_lit("0"));
        return;
    }
    fan_state *st = (fan_state *)calloc(1, sizeof(fan_state));
    st->total = total;
    st->bodies = (exact_str *)calloc(total, sizeof(exact_str));
    exact_call_on_drop(call, fan_state_free, st);

    for (size_t i = 0; i < total; i++) {
        size_t group = i < 17u ? 0u : (i < 34u ? 1u : 2u);
        exact_buf url;
        exact_buf_init(&url);
        exact_buf_cstr(&url, "https://api.example.test/fan/");
        exact_buf_fmt_u64(&url, group);
        exact_buf_push(&url, '/');
        exact_buf_fmt_u64(&url, i);
        exact_buf_push(&url, 0);
        fan_slot *slot = (fan_slot *)malloc(sizeof(fan_slot));
        slot->state = st;
        slot->index = i;
        exact_http_req req = exact_http_get((const char *)url.data);
        exact_http_send_with_drop(call, &req, on_fan_reply, fan_slot_free, slot);
        exact_buf_free(&url);
    }
}

static void on_bg(exact_call *call, const exact_http_reply *reply, void *ud) {
    (void)call;
    ConcurrentApp *app = (ConcurrentApp *)ud;
    if (reply->ok) {
        exact_str_free(&app->bg);
        app->bg = exact_str_dup(exact_str_from_bytes(reply->body));
    }
}

static void startBg(ConcurrentApp *app, exact_call *call) {
    exact_http_req req = exact_http_post("https://api.example.test/bg");
    exact_http_json_bytes(&req, (const uint8_t *)"\"audit\"", 7u);
    exact_http_spawn(exact_call_runtime(call), &req, on_bg, NULL, app);
    exact_answer_startBg(call, exact_str_lit("started"));
}

static void bgState(ConcurrentApp *app, exact_call *call, double n) {
    (void)n;
    exact_answer_bgState(call, app->bg.len ? app->bg : exact_str_lit("idle"));
}

EXACT_EXPORT_APP(ConcurrentApp, NULL, app_close, fastCall, slowCall, fanOut, startBg, bgState);
