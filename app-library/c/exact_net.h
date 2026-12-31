/* Streaming HTTP, foreground progress, background transfers, and WebSocket helpers for C11 app
 * code (LLP 1279 step 5b). Included automatically by `exact_app.h`. */
#ifndef EXACT_NET_H
#define EXACT_NET_H

#include "exact_library.h"
#include "exact_slab.h"

/* --- Unified network error kind & structured error types (Item 20) --- */
typedef struct {
    int kind; /* EXACT_NET_ERR_* */
    exact_str message;
} exact_http_error;

typedef struct {
    bool upload;
    uint64_t bytes_done;
    bool has_total;
    uint64_t bytes_total;
} exact_http_progress;

typedef struct {
    int kind; /* EXACT_NET_ERR_* */
    bool has_status;
    uint16_t status;
    const exact_header *headers;
    size_t header_count;
    exact_str message;
} exact_ws_error;

static inline const char *exact_net_error_kind_name(int kind) {
    switch (kind) {
        case EXACT_NET_ERR_TIMEOUT: return "timeout";
        case EXACT_NET_ERR_NO_CONNECTION: return "no_connection";
        case EXACT_NET_ERR_NAME_NOT_FOUND: return "name_not_found";
        case EXACT_NET_ERR_TLS: return "tls";
        case EXACT_NET_ERR_REFUSED_BY_GRANT: return "refused_by_grant";
        case EXACT_NET_ERR_CANCELLED: return "cancelled";
        case EXACT_NET_ERR_HTTP_STATUS: return "http_status";
        case EXACT_NET_ERR_INVALID_INPUT: return "invalid_input";
        case EXACT_NET_ERR_PROTOCOL: return "protocol";
        default: return "other";
    }
}

static inline exact_str exact_headers_find_(
    const exact_header *headers, size_t count, const char *name
) {
    exact_str none = { NULL, 0u };
    if (!headers || !name) return none;
    size_t n = strlen(name);
    for (size_t i = 0; i < count; i++) {
        exact_str k = headers[i].name;
        if (k.len != n) continue;
        bool eq = true;
        for (size_t j = 0; j < n; j++) {
            char a = k.data[j], b = name[j];
            if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
            if (b >= 'A' && b <= 'Z') b = (char)(b - 'A' + 'a');
            if (a != b) { eq = false; break; }
        }
        if (eq) return headers[i].value;
    }
    return none;
}

static inline exact_str exact_http_reply_header(const exact_http_reply *reply, const char *name) {
    if (!reply) { exact_str none = { NULL, 0u }; return none; }
    return exact_headers_find_(reply->headers, reply->header_count, name);
}

static inline void exact_http_send_impl_(
    exact_runtime *rt, uint64_t call_id, const exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    uint64_t req_id = ++rt->next_req;
    exact_pending_req_ *p = (exact_pending_req_ *)calloc(1, sizeof(exact_pending_req_));
    if (!p) abort();
    p->call_id = call_id;
    p->req_id = req_id;
    p->on_reply = on_reply;
    p->on_drop = on_drop;
    p->userdata = userdata;
    p->next = rt->reqs;
    rt->reqs = p;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call_id;
    item->req_id = req_id;
    item->kind = EXACT_SEND;
    exact_val_w_list(&item->record, 8u);
    exact_val_w_f64(&item->record, (double)EXACT_SEND);
    exact_val_w_f64(&item->record, (double)call_id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_str(&item->record, req->method);
    exact_val_w_str(&item->record, req->url);
    if (req->header_count > (size_t)UINT32_MAX) abort();
    exact_val_w_list(&item->record, (uint32_t)req->header_count);
    for (size_t i = 0; i < req->header_count; i++) {
        exact_val_w_list(&item->record, 2u);
        exact_val_w_str(&item->record, req->headers[i].name);
        exact_val_w_str(&item->record, req->headers[i].value);
    }
    if (req->body && req->body_len > 0) {
        item->body = (uint8_t *)malloc(req->body_len);
        if (!item->body) abort();
        memcpy(item->body, req->body, req->body_len);
        item->body_len = req->body_len;
        item->has_body = true;
    } else if (req->body != NULL) {
        item->has_body = true;
        item->body_len = 0;
    }
    item->has_timeout = req->has_timeout;
    item->timeout_ms = req->timeout_ms;
    exact_work_push_(rt, item);
}

static inline void exact_http_send_with_drop(
    exact_call *call, exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_http_send_impl_(call->rt, call->id, req, on_reply, on_drop, userdata);
    exact_http_req_free(req);
}

static inline void exact_http_send(
    exact_call *call, exact_http_req *req, exact_http_cb on_reply, void *userdata
) {
    exact_http_send_with_drop(call, req, on_reply, NULL, userdata);
}

static inline void exact_http_spawn(
    exact_runtime *rt, exact_http_req *req,
    exact_http_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_http_send_impl_(rt, EXACT_SESSION, req, on_reply, on_drop, userdata);
    exact_http_req_free(req);
}

static inline exact_str exact_ws_error_header(const exact_ws_error *err, const char *name) {
    if (!err) { exact_str none = { NULL, 0u }; return none; }
    return exact_headers_find_(err->headers, err->header_count, name);
}

/* --- Safe event decoders for HTTP streaming, progress, transfers, and WebSockets --- */
static inline bool exact_net_decode_headers_(
    exact_runtime *rt, exact_val_r *r, exact_header **out_hdrs, size_t *out_count
) {
    uint32_t hcount = 0;
    if (!exact_val_r_list(r, &hcount)) return false;
    if ((size_t)hcount > SIZE_MAX / sizeof(exact_header)) return false;
    exact_header *hdrs = hcount
        ? (exact_header *)exact_arena_alloc(rt, (size_t)hcount * sizeof(exact_header))
        : NULL;
    for (uint32_t i = 0; i < hcount; i++) {
        uint32_t pair = 0;
        if (!exact_val_r_list(r, &pair) || pair != 2u
            || !exact_val_r_str(r, &hdrs[i].name)
            || !exact_val_r_str(r, &hdrs[i].value)) {
            return false;
        }
    }
    *out_hdrs = hdrs;
    *out_count = (size_t)hcount;
    return true;
}

static inline bool exact_http_read_progress_event(
    exact_val_r *r, uint64_t *req_out, exact_http_progress *out
) {
    double req_f = 0.0, dir_f = 0.0, done_f = 0.0, total_f = 0.0;
    bool has_total = false;
    if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &dir_f)
        || !exact_val_r_f64(r, &done_f) || !exact_val_r_opt_tag(r, &has_total)) {
        return false;
    }
    if (has_total && !exact_val_r_f64(r, &total_f)) return false;
    if (req_f < 0.0 || req_f >= 9e15 || done_f < 0.0 || done_f >= 9e15) return false;
    if (has_total && (total_f < 0.0 || total_f >= 9e15)) return false;
    *req_out = (uint64_t)req_f;
    out->upload = (dir_f == 0.0);
    out->bytes_done = (uint64_t)done_f;
    out->has_total = has_total;
    out->bytes_total = has_total ? (uint64_t)total_f : 0u;
    return true;
}

static inline bool exact_http_read_failed_event(
    exact_val_r *r, uint64_t *req_out, exact_http_error *out
) {
    double req_f = 0.0, kind_f = 0.0;
    exact_str why = { NULL, 0u };
    if (!exact_val_r_f64(r, &req_f) || !exact_val_r_f64(r, &kind_f)
        || !exact_val_r_str(r, &why)) {
        return false;
    }
    if (req_f < 0.0 || req_f >= 9e15 || kind_f < 0.0 || kind_f > 255.0) return false;
    *req_out = (uint64_t)req_f;
    out->kind = (int)kind_f;
    out->message = why;
    return true;
}

static inline bool exact_ws_read_failed_event(
    exact_runtime *rt, exact_val_r *r, uint64_t *sock_out, exact_ws_error *out
) {
    double sid_f = 0.0, kind_f = 0.0, status_f = 0.0;
    exact_str why = { NULL, 0u };
    bool has_status = false;
    exact_header *hdrs = NULL;
    size_t hcount = 0;
    if (!exact_val_r_f64(r, &sid_f) || !exact_val_r_f64(r, &kind_f)
        || !exact_val_r_str(r, &why) || !exact_val_r_opt_tag(r, &has_status)) {
        return false;
    }
    if (has_status && !exact_val_r_f64(r, &status_f)) return false;
    if (!exact_net_decode_headers_(rt, r, &hdrs, &hcount)) return false;
    if (sid_f < 0.0 || sid_f >= 9e15 || kind_f < 0.0 || kind_f > 255.0) return false;
    if (has_status && (status_f < 0.0 || status_f > 65535.0)) return false;
    *sock_out = (uint64_t)sid_f;
    out->kind = (int)kind_f;
    out->has_status = has_status;
    out->status = has_status ? (uint16_t)status_f : 0u;
    out->headers = hdrs;
    out->header_count = hcount;
    out->message = why;
    return true;
}

/* --- Background transfer forget & work emitters --- */
static inline uint64_t exact_transfer_forget(
    exact_runtime *rt, uint64_t call_id, const char *transfer_id
) {
    uint64_t req_id = exact_next_req_id(rt);
    exact_buf b;
    exact_buf_init(&b);
    exact_val_w_list(&b, 6u);
    exact_val_w_f64(&b, (double)EXACT_TRANSFER);
    exact_val_w_f64(&b, (double)call_id);
    exact_val_w_f64(&b, (double)req_id);
    exact_val_w_f64(&b, (double)EXACT_TRANSFER_FORGET);
    exact_val_w_cstr(&b, transfer_id ? transfer_id : "");
    exact_val_w_unit(&b);
    exact_work_raw(rt, call_id, &b, NULL, 0u, false, NULL);
    exact_buf_free(&b);
    return req_id;
}

#endif
