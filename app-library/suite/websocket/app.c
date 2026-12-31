#include "exact_types.h"

static const uint8_t MSG_OUT[] = "ping-from-app";

typedef struct {
    double next_sock;
    double live_sock;
    double denied_sock;
    uint64_t wait_call;
    int op; /* 1=open, 2=exchange, 3=close, 4=denied */
    char proto[64];
    size_t proto_len;
} App;

static void emit_ws_read(exact_runtime *rt, double sid) {
    exact_buf b; exact_buf_init(&b);
    exact_val_w_list(&b, 3u);
    exact_val_w_f64(&b, (double)EXACT_WS_READ);
    exact_val_w_f64(&b, sid);
    exact_val_w_f64(&b, 1.0);
    exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
    exact_buf_free(&b);
}

static void on_event(void *raw, exact_runtime *rt, int kind, exact_val_r *r, uint32_t fields, const exact_batch *events) {
    App *st = (App *)raw;
    if (kind == EXACT_WS_OPENED && fields == 4u) {
        double sid = 0; exact_str proto = {0};
        if (!exact_val_r_f64(r, &sid) || !exact_val_r_str(r, &proto)) return;
        if (sid == st->live_sock && st->op == 1) {
            if (proto.len < sizeof(st->proto)) {
                memcpy(st->proto, proto.data, proto.len); st->proto_len = proto.len;
            }
            emit_ws_read(rt, sid);
        }
    } else if (kind == EXACT_WS_MESSAGE && fields == 4u) {
        double sid = 0, mk = 0, place = 0; bool has_p = false;
        if (!exact_val_r_f64(r, &sid) || !exact_val_r_f64(r, &mk) || !exact_val_r_opt_tag(r, &has_p)) return;
        if (has_p && !exact_val_r_f64(r, &place)) return;
        exact_bytes buf = has_p ? exact_view_bytes(rt, &events->views[(size_t)place]) : (exact_bytes){ NULL, 0u };
        if (sid == st->live_sock && st->wait_call) {
            exact_call *call = exact_call_by_id(rt, st->wait_call);
            st->wait_call = 0u;
            if (!call) return;
            if (st->op == 1) {
                char *msg = (char *)malloc(st->proto_len + 1u + buf.length);
                memcpy(msg, st->proto, st->proto_len); msg[st->proto_len] = ':';
                if (buf.length) memcpy(msg + st->proto_len + 1u, buf.data, buf.length);
                exact_answer_wsOp(call, (exact_str){ msg, st->proto_len + 1u + buf.length });
                free(msg);
            } else if (st->op == 2) {
                exact_answer_wsOp(call, exact_str_from_bytes(buf));
            }
        }
    } else if (kind == EXACT_WS_CLOSED && fields == 5u) {
        double sid = 0, code = 0; exact_str reason = {0}; bool clean = false;
        if (!exact_val_r_f64(r, &sid) || !exact_val_r_f64(r, &code)
            || !exact_val_r_str(r, &reason) || !exact_val_r_bool(r, &clean)) return;
        if (sid == st->live_sock && st->op == 3 && st->wait_call) {
            exact_call *call = exact_call_by_id(rt, st->wait_call);
            st->wait_call = 0u;
            if (call) {
                char num[24]; size_t nlen = exact_fmt_u64_((uint64_t)code, num);
                size_t total = 7u + nlen + 1u + reason.len;
                char *msg = (char *)malloc(total); size_t at = 0;
                memcpy(msg + at, "closed:", 7u); at += 7u;
                memcpy(msg + at, num, nlen); at += nlen; msg[at++] = ':';
                if (reason.len) { memcpy(msg + at, reason.data, reason.len); at += reason.len; }
                exact_answer_wsOp(call, (exact_str){ msg, at });
                free(msg);
            }
        }
    } else if (kind == EXACT_WS_FAILED && fields == 6u) {
        uint64_t sid = 0; exact_ws_error err = {0};
        if (!exact_ws_read_failed_event(rt, r, &sid, &err)) return;
        exact_call *call = st->wait_call ? exact_call_by_id(rt, st->wait_call) : NULL;
        st->wait_call = 0u;
        if (!call) return;
        if ((double)sid == st->denied_sock && st->op == 4) {
            exact_answer_wsOp(call, exact_str_lit("denied"));
        } else {
            exact_fail_str(call, exact_str_lit("E_SOCKET"), err.message);
        }
    }
}

static void app_open(App *app, exact_runtime *rt) { (void)app; exact_set_event_handler(rt, on_event); }

static void wsOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    app->wait_call = exact_call_id(call);
    exact_buf b; exact_buf_init(&b);
    if (exact_str_eq_cstr(op, "open")) {
        app->op = 1;
        app->live_sock = ++app->next_sock;
        exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_WS_CONNECT);
        exact_val_w_f64(&b, (double)EXACT_SESSION); exact_val_w_f64(&b, app->live_sock);
        exact_val_w_cstr(&b, "wss://chat.example.test/live");
        exact_val_w_list(&b, 0u);
        exact_val_w_list(&b, 1u); exact_val_w_cstr(&b, "chat.v1");
        exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
    } else if (exact_str_eq_cstr(op, "exchange")) {
        app->op = 2;
        exact_val_w_list(&b, 5u); exact_val_w_f64(&b, (double)EXACT_WS_SEND);
        exact_val_w_f64(&b, app->live_sock); exact_val_w_f64(&b, 1.0);
        exact_val_w_f64(&b, (double)EXACT_WS_TEXT);
        exact_work_raw(rt, EXACT_SESSION, &b, MSG_OUT, 13u, true, NULL);
        emit_ws_read(rt, app->live_sock);
    } else if (exact_str_eq_cstr(op, "close")) {
        app->op = 3;
        exact_val_w_list(&b, 4u); exact_val_w_f64(&b, (double)EXACT_WS_CLOSE);
        exact_val_w_f64(&b, app->live_sock); exact_val_w_f64(&b, 4001.0);
        exact_val_w_cstr(&b, "done");
        exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
    } else {
        app->op = 4;
        app->denied_sock = ++app->next_sock;
        exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_WS_CONNECT);
        exact_val_w_f64(&b, (double)EXACT_SESSION); exact_val_w_f64(&b, app->denied_sock);
        exact_val_w_cstr(&b, "wss://evil.example.test/nope");
        exact_val_w_list(&b, 0u); exact_val_w_list(&b, 0u);
        exact_work_raw(rt, EXACT_SESSION, &b, NULL, 0u, false, NULL);
    }
    exact_buf_free(&b);
}

EXACT_EXPORT_APP(App, app_open, NULL, wsOp);
