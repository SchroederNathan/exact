#include "exact_types.h"

static bool eq_ci(exact_str a, const char *b) {
    size_t blen = strlen(b);
    if (a.len != blen) return false;
    for (size_t i = 0; i < blen; i++) {
        char c = a.data[i];
        if (c >= 'A' && c <= 'Z') c = (char)(c + 32);
        if (c != b[i]) return false;
    }
    return true;
}

typedef struct {
    double stream_req;
    uint64_t wait_call;
    int wait_op; /* 1=open, 2=next, 3=rest */
    uint32_t head_status;
    char mode[64];
    size_t mode_len;
    uint8_t *acc;
    size_t acc_len;
} App;

static void emit_http_read(exact_runtime *rt, double req) {
    exact_buf b; exact_buf_init(&b);
    exact_val_w_list(&b, 2u);
    exact_val_w_f64(&b, (double)EXACT_HTTP_READ);
    exact_val_w_f64(&b, req);
    exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
    exact_buf_free(&b);
}

static void on_event(void *raw, exact_runtime *rt, int kind, exact_val_r *r, uint32_t fields, const exact_batch *events) {
    App *st = (App *)raw;
    if (kind == EXACT_HTTP_HEAD && fields == 4u) {
        double req = 0, status = 0; uint32_t hcount = 0;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_f64(r, &status) || !exact_val_r_list(r, &hcount)) return;
        st->head_status = (uint32_t)status;
        st->mode_len = 0;
        for (uint32_t h = 0; h < hcount; h++) {
            uint32_t pair = 0; exact_str hn = {0}, hv = {0};
            if (!exact_val_r_list(r, &pair) || pair != 2u || !exact_val_r_str(r, &hn) || !exact_val_r_str(r, &hv)) return;
            if (eq_ci(hn, "x-mode") && hv.len < sizeof(st->mode)) {
                memcpy(st->mode, hv.data, hv.len); st->mode_len = hv.len;
            }
        }
    } else if (kind == EXACT_HTTP_CHUNK && fields == 4u) {
        double req = 0, place = 0; bool has_b = false, done = false;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_opt_tag(r, &has_b)) return;
        if (has_b && !exact_val_r_f64(r, &place)) return;
        if (!exact_val_r_bool(r, &done)) return;
        exact_bytes bytes = has_b ? exact_view_bytes(rt, &events->views[(size_t)place]) : (exact_bytes){ NULL, 0u };
        exact_call *call = st->wait_call ? exact_call_by_id(rt, st->wait_call) : NULL;
        if (!call) return;
        if (st->wait_op == 1) {
            char num[24]; size_t nlen = exact_fmt_u64_(st->head_status, num);
            size_t total = nlen + 1u + st->mode_len + 1u + bytes.length;
            char *msg = (char *)malloc(total ? total : 1u); size_t at = 0;
            memcpy(msg + at, num, nlen); at += nlen; msg[at++] = ':';
            if (st->mode_len) { memcpy(msg + at, st->mode, st->mode_len); at += st->mode_len; }
            msg[at++] = ':';
            if (bytes.length) { memcpy(msg + at, bytes.data, bytes.length); at += bytes.length; }
            st->wait_call = 0u;
            exact_answer_streamOp(call, (exact_str){ msg, at });
            free(msg);
        } else if (st->wait_op == 2) {
            st->wait_call = 0u;
            exact_answer_streamOp(call, exact_str_from_bytes(bytes));
        } else if (st->wait_op == 3) {
            if (bytes.length) {
                st->acc = (uint8_t *)realloc(st->acc, st->acc_len + bytes.length);
                memcpy(st->acc + st->acc_len, bytes.data, bytes.length);
                st->acc_len += bytes.length;
            }
            if (done) {
                size_t total = st->acc_len + 4u;
                char *msg = (char *)malloc(total);
                if (st->acc_len) memcpy(msg, st->acc, st->acc_len);
                memcpy(msg + st->acc_len, ":eof", 4u);
                st->wait_call = 0u;
                exact_answer_streamOp(call, (exact_str){ msg, total });
                free(msg); free(st->acc); st->acc = NULL; st->acc_len = 0u;
            } else {
                emit_http_read(rt, req);
            }
        }
    } else if (kind == EXACT_HTTP_FAILED && fields == 4u) {
        uint64_t req = 0; exact_http_error err = {0};
        if (!exact_http_read_failed_event(r, &req, &err)) return;
        exact_call *call = st->wait_call ? exact_call_by_id(rt, st->wait_call) : NULL;
        st->wait_call = 0u;
        if (call) exact_fail_str(call, exact_str_lit("E_NETWORK"), err.message);
    }
}

static void on_whole_reply(exact_call *call, const exact_http_reply *rep, void *userdata) {
    (void)userdata;
    if (!call) return;
    if (!rep->ok) {
        exact_fail_str(call, exact_str_lit("E_NETWORK"), rep->error);
        return;
    }
    char num[24]; size_t nlen = exact_fmt_u64_(rep->status, num);
    char *msg = (char *)malloc(nlen + 1u + rep->body.length);
    memcpy(msg, num, nlen); msg[nlen] = ':';
    if (rep->body.length) memcpy(msg + nlen + 1u, rep->body.data, rep->body.length);
    exact_answer_streamOp(call, (exact_str){ msg, nlen + 1u + rep->body.length });
    free(msg);
}

static void app_open(App *app, exact_runtime *rt) { (void)app; exact_set_event_handler(rt, on_event); }
static void app_close(App *app) { free(app->acc); }

static void streamOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    if (exact_str_eq_cstr(op, "open")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 1;
        app->stream_req = (double)exact_next_req_id(rt);
        app->head_status = 0u; app->mode_len = 0u;
        exact_buf b; exact_buf_init(&b);
        exact_val_w_list(&b, 10u);
        exact_val_w_f64(&b, (double)EXACT_HTTP_OPEN);
        exact_val_w_f64(&b, (double)EXACT_SESSION);
        exact_val_w_f64(&b, app->stream_req);
        exact_val_w_cstr(&b, "GET");
        exact_val_w_cstr(&b, "https://api.example.test/stream");
        exact_val_w_list(&b, 0u);
        exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_BODY_NONE);
        exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_RESPONSE_STREAM);
        exact_val_w_none(&b);
        exact_val_w_bool(&b, false);
        exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
        exact_buf_free(&b);
    } else if (exact_str_eq_cstr(op, "next")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 2;
        emit_http_read(rt, app->stream_req);
    } else if (exact_str_eq_cstr(op, "rest")) {
        app->wait_call = exact_call_id(call);
        app->wait_op = 3;
        free(app->acc); app->acc = NULL; app->acc_len = 0u;
        emit_http_read(rt, app->stream_req);
    } else {
        exact_http_req req = exact_http_get("https://api.example.test/stream");
        exact_http_send(call, &req, on_whole_reply, app);
    }
}

EXACT_EXPORT_APP(App, app_open, app_close, streamOp);
