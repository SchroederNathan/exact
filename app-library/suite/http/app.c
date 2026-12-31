/* Typed C11 suite program for `http` (LLP 1279 D2, D6). */
#include "exact_types.h"

typedef struct { int unused; } HttpApp;

static void on_profile(exact_call *call, const exact_http_reply *reply, void *ud) {
    (void)ud;
    if (!reply->ok) {
        exact_fail_str(call, exact_str_lit("E_HTTP"), reply->error);
        return;
    }
    exact_answer_loadProfile(call, exact_str_from_bytes(reply->body));
}

static void loadProfile(HttpApp *app, exact_call *call) {
    (void)app;
    exact_http_req req = exact_http_get("https://api.example.test/profile");
    exact_http_send(call, &req, on_profile, NULL);
}

static void on_save(exact_call *call, const exact_http_reply *reply, void *ud) {
    bool is_denied = ud != NULL;
    if (!reply->ok) {
        exact_fail_str(call, exact_str_lit("E_HTTP"), reply->error);
        return;
    }
    if (is_denied) {
        exact_answer_saveItem(call, exact_str_from_bytes(reply->body));
        return;
    }
    exact_str tag = exact_http_reply_header(reply, "x-tag");
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_fmt_u64(&out, reply->status);
    exact_buf_push(&out, ':');
    exact_buf_append(&out, tag.data, tag.len);
    exact_buf_push(&out, ':');
    exact_buf_append(&out, reply->body.data, reply->body.length);
    exact_answer_saveItem(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void saveItem(HttpApp *app, exact_call *call, exact_str kind) {
    (void)app;
    if (exact_str_eq_cstr(kind, "denied")) {
        exact_http_req req = exact_http_get("https://denied.example.test/nope");
        exact_http_send(call, &req, on_save, (void *)1);
        return;
    }
    exact_http_req req = exact_http_post("https://api.example.test/items");
    exact_http_header(&req, "X-Client", "suite");
    exact_http_json_bytes(&req, (const uint8_t *)"\"tea\"", 5u);
    exact_http_send(call, &req, on_save, NULL);
}

EXACT_EXPORT(HttpApp, loadProfile, saveItem);
