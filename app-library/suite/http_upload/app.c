#include "exact_types.h"

static const uint8_t PART_A[] = "{\"part\":\"A-";
static const uint8_t PART_B[] = "B\"}";
static const uint8_t FILE_DATA[] = "{\"v\":123456}";

typedef struct {
    double next_req;
    uint64_t wait_call;
    double wait_req;
    int op; /* 1=stream, 2=file-write, 3=file-put, 4=range, 5=dl, 6=dl-read */
    int stream_step;
    uint32_t status;
    uint32_t dl_written;
    uint8_t *acc;
    size_t acc_len;
} App;

static void on_event(void *raw, exact_runtime *rt, int kind, exact_val_r *r, uint32_t fields, const exact_batch *events) {
    App *st = (App *)raw;
    if (kind == EXACT_HTTP_BODY_WANT && fields == 3u) {
        double req = 0, max_b = 0;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_f64(r, &max_b)) return;
        if (st->op == 1 && req == st->wait_req) {
            exact_buf pfx, sfx; exact_buf_init(&pfx); exact_buf_init(&sfx);
            exact_val_w_list(&pfx, 4u);
            exact_val_w_f64(&pfx, (double)EXACT_HTTP_BODY_CHUNK);
            exact_val_w_f64(&pfx, req);
            if (st->stream_step == 0) {
                st->stream_step = 1;
                exact_val_w_bool(&sfx, false);
                exact_work_raw(rt, st->wait_call, &pfx, PART_A, 11u, true, &sfx);
            } else if (st->stream_step == 1) {
                st->stream_step = 2;
                exact_val_w_bool(&sfx, true);
                exact_work_raw(rt, st->wait_call, &pfx, PART_B, 3u, true, &sfx);
            }
            exact_buf_free(&pfx); exact_buf_free(&sfx);
        }
    } else if (kind == EXACT_HTTP_HEAD && fields == 4u) {
        double req = 0, status = 0;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_f64(r, &status)) return;
        if (req == st->wait_req) st->status = (uint32_t)status;
    } else if (kind == EXACT_HTTP_CHUNK && fields == 4u) {
        double req = 0, place = 0; bool has_b = false, done = false;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_opt_tag(r, &has_b)) return;
        if (has_b && !exact_val_r_f64(r, &place)) return;
        if (!exact_val_r_bool(r, &done)) return;
        if (has_b) {
            exact_bytes b = exact_view_bytes(rt, &events->views[(size_t)place]);
            if (b.length) {
                st->acc = (uint8_t *)realloc(st->acc, st->acc_len + b.length);
                memcpy(st->acc + st->acc_len, b.data, b.length);
                st->acc_len += b.length;
            }
        }
        if (req == st->wait_req && st->wait_call) {
            if (done) {
                exact_call *call = exact_call_by_id(rt, st->wait_call);
                st->wait_call = 0u;
                if (call) {
                    char num[24]; size_t nlen = exact_fmt_u64_(st->status, num);
                    char *msg = (char *)malloc(nlen + 1u + st->acc_len);
                    memcpy(msg, num, nlen); msg[nlen] = ':';
                    if (st->acc_len) memcpy(msg + nlen + 1u, st->acc, st->acc_len);
                    exact_answer_uploadOp(call, (exact_str){ msg, nlen + 1u + st->acc_len });
                    free(msg);
                }
                free(st->acc); st->acc = NULL; st->acc_len = 0u;
            } else {
                exact_buf b; exact_buf_init(&b);
                exact_val_w_list(&b, 2u); exact_val_w_f64(&b, (double)EXACT_HTTP_READ); exact_val_w_f64(&b, req);
                exact_work_raw(rt, st->wait_call, &b, NULL, 0u, false, NULL);
                exact_buf_free(&b);
            }
        }
    } else if (kind == EXACT_HTTP_FILE_DONE && fields == 3u) {
        double req = 0, written = 0;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_f64(r, &written)) return;
        if (st->op == 5 && req == st->wait_req && st->wait_call) {
            st->dl_written = (uint32_t)written;
            st->op = 6; st->wait_req = ++st->next_req;
            exact_buf b; exact_buf_init(&b);
            exact_val_w_list(&b, 7u); exact_val_w_f64(&b, (double)EXACT_FILE);
            exact_val_w_f64(&b, (double)st->wait_call); exact_val_w_f64(&b, st->wait_req);
            exact_val_w_f64(&b, (double)EXACT_FILE_PRIVATE_READ); exact_val_w_cstr(&b, "saved.txt");
            exact_val_w_none(&b); exact_val_w_unit(&b);
            exact_work_raw(rt, st->wait_call, &b, NULL, 0u, false, NULL);
            exact_buf_free(&b);
        }
    } else if (kind == EXACT_FILE_RESULT && fields == 7u) {
        double req = 0, place = 0; bool ok = false, has_d = false;
        if (!exact_val_r_f64(r, &req) || !exact_val_r_bool(r, &ok) || !exact_val_r_opt_tag(r, &has_d)) return;
        if (has_d && !exact_val_r_f64(r, &place)) return;
        if (!ok) {
            if (!exact_val_r_skip(r)) return;
            exact_str c = {0}, m = {0};
            if (!exact_val_r_str(r, &c) || !exact_val_r_str(r, &m)) return;
            exact_call *call = st->wait_call ? exact_call_by_id(rt, st->wait_call) : NULL;
            st->wait_call = 0u;
            if (call) exact_fail_str(call, c, m);
        } else if (st->op == 2 && req == st->wait_req && st->wait_call) {
            st->op = 3; st->wait_req = ++st->next_req;
            exact_buf b; exact_buf_init(&b);
            exact_val_w_list(&b, 10u); exact_val_w_f64(&b, (double)EXACT_HTTP_OPEN);
            exact_val_w_f64(&b, (double)st->wait_call); exact_val_w_f64(&b, st->wait_req);
            exact_val_w_cstr(&b, "PUT"); exact_val_w_cstr(&b, "https://api.example.test/file-up");
            exact_val_w_list(&b, 0u);
            exact_val_w_list(&b, 4u); exact_val_w_f64(&b, (double)EXACT_HTTP_BODY_FILE);
            exact_val_w_cstr(&b, "up.txt"); exact_val_w_f64(&b, 0.0); exact_val_w_none(&b);
            exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_RESPONSE_STREAM);
            exact_val_w_none(&b); exact_val_w_bool(&b, false);
            exact_work_raw(rt, st->wait_call, &b, NULL, 0u, false, NULL);
            exact_buf_free(&b);
        } else if (st->op == 6 && req == st->wait_req && st->wait_call) {
            exact_call *call = exact_call_by_id(rt, st->wait_call);
            st->wait_call = 0u;
            if (call) {
                exact_bytes db = has_d ? exact_view_bytes(rt, &events->views[(size_t)place]) : (exact_bytes){ NULL, 0u };
                char num[24]; size_t nlen = exact_fmt_u64_(st->dl_written, num);
                char *msg = (char *)malloc(nlen + 1u + db.length);
                memcpy(msg, num, nlen); msg[nlen] = ':';
                if (db.length) memcpy(msg + nlen + 1u, db.data, db.length);
                exact_answer_uploadOp(call, (exact_str){ msg, nlen + 1u + db.length });
                free(msg);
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

static void app_open(App *app, exact_runtime *rt) { (void)app; exact_set_event_handler(rt, on_event); }
static void app_close(App *app) { free(app->acc); }

static void uploadOp(App *app, exact_call *call, exact_str op) {
    exact_runtime *rt = exact_call_runtime(call);
    app->wait_call = exact_call_id(call);
    app->wait_req = ++app->next_req;
    free(app->acc); app->acc = NULL; app->acc_len = 0u;
    exact_buf b; exact_buf_init(&b);
    if (exact_str_eq_cstr(op, "stream")) {
        app->op = 1; app->stream_step = 0;
        exact_val_w_list(&b, 10u); exact_val_w_f64(&b, (double)EXACT_HTTP_OPEN);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_cstr(&b, "POST"); exact_val_w_cstr(&b, "https://api.example.test/stream-up");
        exact_val_w_list(&b, 0u);
        exact_val_w_list(&b, 2u); exact_val_w_f64(&b, (double)EXACT_HTTP_BODY_STREAM); exact_val_w_none(&b);
        exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_RESPONSE_STREAM);
        exact_val_w_none(&b); exact_val_w_bool(&b, false);
        exact_work_raw(rt, app->wait_call, &b, NULL, 0u, false, NULL);
    } else if (exact_str_eq_cstr(op, "file")) {
        app->op = 2;
        exact_buf sfx; exact_buf_init(&sfx);
        exact_val_w_list(&b, 7u); exact_val_w_f64(&b, (double)EXACT_FILE);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_f64(&b, (double)EXACT_FILE_PRIVATE_WRITE); exact_val_w_cstr(&b, "up.txt");
        exact_val_w_unit(&sfx);
        exact_work_raw(rt, app->wait_call, &b, FILE_DATA, 12u, true, &sfx);
        exact_buf_free(&sfx);
    } else if (exact_str_eq_cstr(op, "range")) {
        app->op = 4;
        exact_val_w_list(&b, 10u); exact_val_w_f64(&b, (double)EXACT_HTTP_OPEN);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_cstr(&b, "PUT"); exact_val_w_cstr(&b, "https://api.example.test/range-up");
        exact_val_w_list(&b, 0u);
        exact_val_w_list(&b, 4u); exact_val_w_f64(&b, (double)EXACT_HTTP_BODY_FILE);
        exact_val_w_cstr(&b, "up.txt"); exact_val_w_f64(&b, 5.0); exact_val_w_some(&b); exact_val_w_f64(&b, 6.0);
        exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_RESPONSE_STREAM);
        exact_val_w_none(&b); exact_val_w_bool(&b, false);
        exact_work_raw(rt, app->wait_call, &b, NULL, 0u, false, NULL);
    } else {
        app->op = 5;
        exact_val_w_list(&b, 10u); exact_val_w_f64(&b, (double)EXACT_HTTP_OPEN);
        exact_val_w_f64(&b, (double)app->wait_call); exact_val_w_f64(&b, app->wait_req);
        exact_val_w_cstr(&b, "GET"); exact_val_w_cstr(&b, "https://api.example.test/download");
        exact_val_w_list(&b, 0u);
        exact_val_w_list(&b, 1u); exact_val_w_f64(&b, (double)EXACT_HTTP_BODY_NONE);
        exact_val_w_list(&b, 2u); exact_val_w_f64(&b, (double)EXACT_HTTP_RESPONSE_FILE); exact_val_w_cstr(&b, "saved.txt");
        exact_val_w_none(&b); exact_val_w_bool(&b, false);
        exact_work_raw(rt, app->wait_call, &b, NULL, 0u, false, NULL);
    }
    exact_buf_free(&b);
}

EXACT_EXPORT_APP(App, app_open, app_close, uploadOp);
