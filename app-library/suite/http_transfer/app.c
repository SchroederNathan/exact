#include "exact_types.h"

typedef struct {
    double next_req;
    uint64_t wait_call;
    double wait_req;
    int op; /* 1=start, 2=find-status, 3=find-read, 4=cancel-start, 5=cancel-do */
    char found_state[32];
    size_t found_state_len;
} App;

static void on_event(void *raw, exact_runtime *rt, int kind, exact_val_r *r, uint32_t fields, const exact_batch *events) {
    App *st = (App *)raw;
    if (kind == EXACT_TRANSFER_RESULT && fields == 6u) {
        double req = 0; bool ok = false;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_bool(r, &ok)) return;
        if (req != st->wait_req || st->wait_call == 0u) return;
        exact_call *call = exact_call_by_id(rt, st->wait_call);
        if (!call) { st->wait_call = 0u; return; }
        if (!ok) {
            if (!exact_val_r_skip(r)) return;
            exact_str c = {0}, m = {0};
            if (exact_val_r_str(r, &c) && exact_val_r_str(r, &m)) {
                st->wait_call = 0u;
                exact_fail_str(call, c, m);
            }
            return;
        }
        if (st->op == 1) {
            /* Wait for EXACT_TRANSFER_EVENT completed. */
        } else if (st->op == 2) {
            bool is_some = false;
            if (!exact_val_r_opt_tag(r, &is_some)) return;
            if (is_some) {
                uint32_t n = 0;
                if (!exact_val_r_list(r, &n) || n != 11u) return;
                for (uint32_t k = 0; k < 4u; k++) if (!exact_val_r_skip(r)) return;
                exact_str s = {0};
                if (!exact_val_r_str(r, &s)) return;
                if (s.len < sizeof(st->found_state)) {
                    memcpy(st->found_state, s.data, s.len); st->found_state_len = s.len;
                }
                st->op = 3; st->wait_req = ++st->next_req;
                exact_buf b; exact_buf_init(&b);
                exact_val_w_list(&b, 7u); exact_val_w_f64(&b, (double)EXACT_FILE);
                exact_val_w_f64(&b, (double)st->wait_call); exact_val_w_f64(&b, st->wait_req);
                exact_val_w_f64(&b, (double)EXACT_FILE_PRIVATE_READ); exact_val_w_cstr(&b, "archive.bin");
                exact_val_w_none(&b); exact_val_w_unit(&b);
                exact_work_raw(rt, st->wait_call, &b, NULL, 0u, false, NULL);
                exact_buf_free(&b);
            } else {
                st->wait_call = 0u;
                exact_fail(call, "E_MISSING", "missing");
            }
        } else if (st->op == 4) {
            st->op = 5; st->wait_req = ++st->next_req;
            exact_buf b; exact_buf_init(&b);
            exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_TRANSFER);
            exact_val_w_f64(&b, (double)st->wait_call); exact_val_w_f64(&b, st->wait_req);
            exact_val_w_f64(&b, (double)EXACT_TRANSFER_CANCEL); exact_val_w_cstr(&b, "bg-2");
            exact_val_w_unit(&b);
            exact_work_raw(rt, st->wait_call, &b, NULL, 0u, false, NULL);
            exact_buf_free(&b);
        } else if (st->op == 5) {
            st->wait_call = 0u;
            exact_answer_transferOp(call, exact_str_lit("cancelled"));
        }
    } else if (kind == EXACT_TRANSFER_EVENT && fields == 9u) {
        exact_str tid = {0}; double ek = 0, done_b = 0, st_code = 200.0; bool has_st = false;
        if (!exact_val_r_str(r, &tid) || !exact_val_r_f64(r, &ek) || !exact_val_r_f64(r, &done_b)
            || !exact_val_r_skip(r) || !exact_val_r_opt_tag(r, &has_st)) return;
        if (has_st && !exact_val_r_f64(r, &st_code)) return;
        if (st->op == 1 && st->wait_call && (int)ek == EXACT_TRANSFER_EVENT_COMPLETED
            && exact_str_eq_cstr(tid, "bg-1")) {
            exact_call *call = exact_call_by_id(rt, st->wait_call);
            st->wait_call = 0u;
            if (call) {
                char s_num[24], b_num[24];
                size_t sn = exact_fmt_u64_((uint64_t)st_code, s_num);
                size_t bn = exact_fmt_u64_((uint64_t)done_b, b_num);
                size_t total = tid.len + 1u + sn + 1u + bn;
                char *msg = (char *)malloc(total); size_t at = 0;
                memcpy(msg + at, tid.data, tid.len); at += tid.len; msg[at++] = ':';
                memcpy(msg + at, s_num, sn); at += sn; msg[at++] = ':';
                memcpy(msg + at, b_num, bn); at += bn;
                exact_answer_transferOp(call, (exact_str){ msg, at });
                free(msg);
            }
        }
    } else if (kind == EXACT_FILE_RESULT && fields == 7u) {
        double req = 0, place = 0; bool ok = false, has_d = false;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_bool(r, &ok) || !exact_val_r_opt_tag(r, &has_d)) return;
        if (has_d && !exact_val_r_f64(r, &place)) return;
        if (ok && st->op == 3 && req == st->wait_req && st->wait_call) {
            exact_call *call = exact_call_by_id(rt, st->wait_call);
            st->wait_call = 0u;
            if (call) {
                exact_bytes db = has_d ? exact_view_bytes(rt, &events->views[(size_t)place]) : (exact_bytes){ NULL, 0u };
                size_t total = 6u + st->found_state_len + 1u + db.length;
                char *msg = (char *)malloc(total); size_t at = 0;
                memcpy(msg + at, "found:", 6u); at += 6u;
                memcpy(msg + at, st->found_state, st->found_state_len); at += st->found_state_len;
                msg[at++] = ':';
                if (db.length) { memcpy(msg + at, db.data, db.length); at += db.length; }
                exact_answer_transferOp(call, (exact_str){ msg, at });
                free(msg);
            }
        }
    }
}

static void app_open(App *app, exact_runtime *rt) { (void)app; exact_set_event_handler(rt, on_event); }

static void transferOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    app->wait_call = exact_call_id(call);
    app->wait_req = ++app->next_req;
    exact_buf b; exact_buf_init(&b);
    if (exact_str_eq_cstr(op, "start")) {
        app->op = 1;
        exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_TRANSFER);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_f64(&b, (double)EXACT_TRANSFER_START_DOWNLOAD); exact_val_w_cstr(&b, "bg-1");
        exact_val_w_list(&b, 4u); exact_val_w_cstr(&b, "GET");
        exact_val_w_cstr(&b, "https://api.example.test/archive.bin");
        exact_val_w_list(&b, 0u); exact_val_w_cstr(&b, "archive.bin");
    } else if (exact_str_eq_cstr(op, "find")) {
        app->op = 2;
        exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_TRANSFER);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_f64(&b, (double)EXACT_TRANSFER_STATUS); exact_val_w_cstr(&b, "bg-1");
        exact_val_w_unit(&b);
    } else {
        app->op = 4;
        exact_val_w_list(&b, 6u); exact_val_w_f64(&b, (double)EXACT_TRANSFER);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_f64(&b, (double)EXACT_TRANSFER_START_DOWNLOAD); exact_val_w_cstr(&b, "bg-2");
        exact_val_w_list(&b, 4u); exact_val_w_cstr(&b, "GET");
        exact_val_w_cstr(&b, "https://api.example.test/slow.bin");
        exact_val_w_list(&b, 0u); exact_val_w_cstr(&b, "slow.bin");
    }
    exact_work_raw(rt, app->wait_call, &b, NULL, 0u, false, NULL);
    exact_buf_free(&b);
}

EXACT_EXPORT_APP(App, app_open, NULL, transferOp);
