/* C11 host services helpers (timers, clock, app life, secrets, files, background) built on
 * `exact_app.h` (LLP 1279 step 5). Included by `exact_app.h` after core runtime declarations;
 * compiles natively and on freestanding wasm32 in C11 and C++20. */
#ifndef EXACT_SERVICES_H
#define EXACT_SERVICES_H

typedef struct {
    bool valid;
    double wall_secs;
    double wall_nanos;
    double mono_secs;
    double mono_nanos;
    uint32_t entropy[8];
} exact_clock_sample;

typedef struct {
    bool ok;
    bool has_data;
    exact_bytes data;
    exact_bytes meta; /* encoded plan value bytes valid for the turn */
    exact_str code;
    exact_str message;
    uint64_t task_id; /* populated for EXACT_LIFE_TASK_RESULT */
    bool has_remaining_ms;
    double remaining_ms;
} exact_svc_reply;

typedef struct {
    bool ok;
    exact_bytes value; /* plan-encoded result/payload bytes valid for the turn */
    const exact_bytes *views;
    size_t view_count;
    exact_str code;
    exact_str message;
} exact_pkg_reply;

typedef void (*exact_timer_cb)(exact_call *call, uint64_t timer_id, void *userdata);
typedef void (*exact_life_cb)(exact_runtime *rt, int kind, uint64_t task_id, void *userdata);
typedef void (*exact_svc_cb)(exact_call *call, const exact_svc_reply *reply, void *userdata);
typedef void (*exact_pkg_cb)(exact_call *call, const exact_pkg_reply *reply, void *userdata);
typedef void (*exact_pkg_event_cb)(
    exact_call *call, int event_kind, const exact_pkg_reply *ev, void *userdata);
typedef void (*exact_stream_demand_cb)(exact_call *call, uint32_t credits, void *userdata);

typedef struct exact_svc_timer_ {
    uint64_t call_id;
    uint64_t timer_id;
    exact_timer_cb on_fire;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_svc_timer_ *next;
} exact_svc_timer_;

typedef struct exact_svc_op_ {
    uint8_t event_kind;
    uint64_t call_id;
    uint64_t req_id;
    exact_svc_cb on_reply;
    exact_pkg_cb on_pkg_reply;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_svc_op_ *next;
} exact_svc_op_;

typedef struct exact_pkg_sub_ {
    uint64_t call_id;
    uint64_t sub_id;
    exact_pkg_event_cb on_event;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_pkg_sub_ *next;
} exact_pkg_sub_;

typedef struct exact_stream_cb_ {
    uint64_t call_id;
    exact_stream_demand_cb on_demand;
    exact_drop_cb on_drop;
    void *userdata;
    struct exact_stream_cb_ *next;
} exact_stream_cb_;

struct exact_svc_state_ {
    exact_clock_sample clock;
    int life_state;
    exact_life_cb life_cb;
    void *life_ud;
    uint64_t next_timer;
    uint64_t next_pkg_sub;
    exact_svc_timer_ *timers;
    exact_svc_op_ *ops;
    exact_pkg_sub_ *pkg_subs;
    exact_stream_cb_ *streams;
};

static inline struct exact_svc_state_ *exact_svc_ensure_(exact_runtime *rt) {
    if (!rt->svc) {
        rt->svc = (struct exact_svc_state_ *)calloc(1, sizeof(struct exact_svc_state_));
        if (!rt->svc) abort();
        rt->svc->life_state = EXACT_LIFE_FOREGROUND;
    }
    return rt->svc;
}

static inline void exact_svc_emit_timer_clear_(exact_runtime *rt, uint64_t timer_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_TIMER_CLEAR;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_TIMER_CLEAR);
    exact_val_w_f64(&item->record, (double)timer_id);
    exact_work_push_(rt, item);
}

static inline exact_clock_sample exact_clock(exact_runtime *rt) {
    if (!rt->svc) {
        exact_clock_sample empty;
        memset(&empty, 0, sizeof(empty));
        return empty;
    }
    return rt->svc->clock;
}

static inline int exact_life_state(exact_runtime *rt) {
    return rt->svc ? rt->svc->life_state : EXACT_LIFE_FOREGROUND;
}

static inline void exact_life_on_event(exact_runtime *rt, exact_life_cb cb, void *userdata) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    svc->life_cb = cb;
    svc->life_ud = userdata;
}

static inline uint64_t exact_timer_set(
    exact_call *call, uint64_t delay_ms,
    exact_timer_cb on_fire, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    uint64_t tid = ++svc->next_timer;
    exact_svc_timer_ *t = (exact_svc_timer_ *)calloc(1, sizeof(exact_svc_timer_));
    if (!t) abort();
    t->call_id = call->id;
    t->timer_id = tid;
    t->on_fire = on_fire;
    t->on_drop = on_drop;
    t->userdata = userdata;
    t->next = svc->timers;
    svc->timers = t;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_TIMER_SET;
    exact_val_w_list(&item->record, 5u);
    exact_val_w_f64(&item->record, (double)EXACT_TIMER_SET);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)tid);
    exact_val_w_f64(&item->record, (double)(delay_ms / 1000u));
    exact_val_w_f64(&item->record, (double)((delay_ms % 1000u) * 1000000u));
    exact_work_push_(rt, item);
    return tid;
}

static inline void exact_timer_clear(exact_runtime *rt, uint64_t timer_id) {
    if (rt->svc) {
        for (exact_svc_timer_ **p = &rt->svc->timers; *p; p = &(*p)->next) {
            if ((*p)->timer_id == timer_id) {
                exact_svc_timer_ *hit = *p;
                *p = hit->next;
                if (hit->on_drop) hit->on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_svc_emit_timer_clear_(rt, timer_id);
}

static inline exact_svc_op_ *exact_svc_push_op_(
    exact_runtime *rt, uint8_t event_kind, uint64_t call_id, uint64_t req_id,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    exact_svc_op_ *op = (exact_svc_op_ *)calloc(1, sizeof(exact_svc_op_));
    if (!op) abort();
    op->event_kind = event_kind;
    op->call_id = call_id;
    op->req_id = req_id;
    op->on_reply = on_reply;
    op->on_drop = on_drop;
    op->userdata = userdata;
    op->next = svc->ops;
    svc->ops = op;
    return op;
}

static inline void exact_life_begin_task(
    exact_call *call, const char *name,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(rt, EXACT_LIFE_TASK_RESULT, call->id, req_id, on_reply, on_drop, userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_LIFE_BEGIN_TASK;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_LIFE_BEGIN_TASK);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_cstr(&item->record, name ? name : "");
    exact_work_push_(rt, item);
}

static inline void exact_life_end_task(exact_runtime *rt, uint64_t task_id) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_LIFE_END_TASK;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_LIFE_END_TASK);
    exact_val_w_f64(&item->record, (double)task_id);
    exact_work_push_(rt, item);
}

static inline void exact_svc_send_view_op_(
    exact_call *call, uint8_t work_kind, uint8_t event_kind, int action, const char *arg,
    const uint8_t *data, size_t data_len, const uint8_t *tail, size_t tail_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(rt, event_kind, call->id, req_id, on_reply, on_drop, userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = work_kind;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)work_kind);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_f64(&item->record, (double)action);
    exact_val_w_cstr(&item->record, arg ? arg : "");
    if (data != NULL) {
        item->has_body = true;
        item->body_len = data_len;
        if (data_len > 0) {
            item->body = (uint8_t *)malloc(data_len);
            if (!item->body) abort();
            memcpy(item->body, data, data_len);
        }
    }
    if (tail && tail_len > 0) {
        item->tail = (uint8_t *)malloc(tail_len);
        if (!item->tail) abort();
        memcpy(item->tail, tail, tail_len);
        item->tail_len = tail_len;
    }
    exact_work_push_(rt, item);
}

static inline void exact_secret_send(
    exact_call *call, int action, const char *key,
    const uint8_t *data, size_t data_len,
    const uint8_t *opts_encoded, size_t opts_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    static const uint8_t empty_list[5] = { EXACT_LIST, 0, 0, 0, 0 };
    const uint8_t *tail = (opts_encoded && opts_len > 0) ? opts_encoded : empty_list;
    size_t tail_len = (opts_encoded && opts_len > 0) ? opts_len : sizeof(empty_list);
    exact_svc_send_view_op_(
        call, EXACT_SECRET, EXACT_SECRET_RESULT, action, key, data, data_len,
        tail, tail_len, on_reply, on_drop, userdata);
}

static inline void exact_file_send(
    exact_call *call, int action, const char *arg,
    const uint8_t *data, size_t data_len,
    const uint8_t *extra_encoded, size_t extra_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    static const uint8_t unit_val[1] = { EXACT_UNIT };
    const uint8_t *tail = (extra_encoded && extra_len > 0) ? extra_encoded : unit_val;
    size_t tail_len = (extra_encoded && extra_len > 0) ? extra_len : sizeof(unit_val);
    exact_svc_send_view_op_(
        call, EXACT_FILE, EXACT_FILE_RESULT, action, arg, data, data_len,
        tail, tail_len, on_reply, on_drop, userdata);
}

static inline void exact_bg_send(
    exact_call *call, int action, const char *task_id,
    const uint8_t *extra_encoded, size_t extra_len,
    exact_svc_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(rt, EXACT_BG_RESULT, call->id, req_id, on_reply, on_drop, userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_BG;
    exact_val_w_list(&item->record, 6u);
    exact_val_w_f64(&item->record, (double)EXACT_BG);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_f64(&item->record, (double)action);
    exact_val_w_cstr(&item->record, task_id ? task_id : "");
    if (extra_encoded && extra_len > 0) {
        exact_buf_append(&item->record, extra_encoded, extra_len);
    } else {
        exact_val_w_unit(&item->record);
    }
    exact_work_push_(rt, item);
}

/* --- Device packages (LLP 1279 step 5c) --- */
static inline void exact_svc_copy_views_(
    exact_work_item_ *item, const exact_bytes *views, size_t view_count
) {
    if (!views || view_count == 0) return;
    item->extra_views = (uint8_t **)calloc(view_count, sizeof(uint8_t *));
    item->extra_view_lens = (size_t *)calloc(view_count, sizeof(size_t));
    if (!item->extra_views || !item->extra_view_lens) abort();
    item->extra_view_count = view_count;
    for (size_t i = 0; i < view_count; i++) {
        item->extra_view_lens[i] = views[i].length;
        if (views[i].length > 0 && views[i].data) {
            item->extra_views[i] = (uint8_t *)malloc(views[i].length);
            if (!item->extra_views[i]) abort();
            memcpy(item->extra_views[i], views[i].data, views[i].length);
        }
    }
}

static inline void exact_package_call(
    exact_call *call, const char *package_name, const char *operation,
    const uint8_t *args_encoded, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_cb on_reply, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_op_ *op = exact_svc_push_op_(
        rt, EXACT_PACKAGE_RESULT, call->id, req_id, NULL, on_drop, userdata);
    op->on_pkg_reply = on_reply;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_PACKAGE_CALL;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_CALL);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_val_w_cstr(&item->record, package_name ? package_name : "");
    exact_val_w_cstr(&item->record, operation ? operation : "");
    if (args_encoded && args_len > 0) {
        exact_buf_append(&item->record, args_encoded, args_len);
    } else {
        exact_val_w_list(&item->record, 0u);
    }
    exact_svc_copy_views_(item, views, view_count);
    exact_work_push_(rt, item);
}

static inline uint64_t exact_package_subscribe(
    exact_call *call, const char *package_name, const char *event_name,
    const uint8_t *args_encoded, size_t args_len,
    const exact_bytes *views, size_t view_count,
    exact_pkg_event_cb on_event, exact_drop_cb on_drop, void *userdata
) {
    exact_runtime *rt = call->rt;
    struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
    uint64_t sub_id = ++svc->next_pkg_sub;
    exact_pkg_sub_ *sub = (exact_pkg_sub_ *)calloc(1, sizeof(exact_pkg_sub_));
    if (!sub) abort();
    sub->call_id = call->id;
    sub->sub_id = sub_id;
    sub->on_event = on_event;
    sub->on_drop = on_drop;
    sub->userdata = userdata;
    sub->next = svc->pkg_subs;
    svc->pkg_subs = sub;

    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_PACKAGE_SUBSCRIBE;
    exact_val_w_list(&item->record, 7u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_SUBSCRIBE);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)sub_id);
    exact_val_w_cstr(&item->record, package_name ? package_name : "");
    exact_val_w_cstr(&item->record, event_name ? event_name : "");
    if (args_encoded && args_len > 0) {
        exact_buf_append(&item->record, args_encoded, args_len);
    } else {
        exact_val_w_list(&item->record, 0u);
    }
    exact_svc_copy_views_(item, views, view_count);
    exact_work_push_(rt, item);
    return sub_id;
}

static inline void exact_package_unsubscribe(exact_runtime *rt, uint64_t sub_id) {
    if (rt->svc) {
        for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; p = &(*p)->next) {
            if ((*p)->sub_id == sub_id) {
                exact_pkg_sub_ *hit = *p;
                *p = hit->next;
                if (hit->on_drop) hit->on_drop(hit->userdata);
                free(hit);
                break;
            }
        }
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_PACKAGE_UNSUBSCRIBE;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_PACKAGE_UNSUBSCRIBE);
    exact_val_w_f64(&item->record, (double)sub_id);
    exact_work_push_(rt, item);
}

/* --- Platform main-thread handles (LLP 1279 step 5c) ---
 * Runs `run(user_data, handles)` on the host's main/UI thread.
 *
 * HANDLE LIFETIME: every non-null pointer inside `handles` (`android_application`,
 * `android_activity`, `java_vm`, `class_loader`, `ios_window_scene`, `ios_window`,
 * `ios_view_controller`, `macos_window`, `windows_hwnd`, `linux_gtk_window`) is borrowed
 * ONLY for the synchronous duration of `run`. Do NOT store, cache, or use any handle after
 * `run` returns.
 *
 * OWNERSHIP: either `run` OR `drop_ctx` is invoked exactly once for `user_data`. */
static inline void exact_platform_main_thread(
    exact_call *call, exact_main_fn run, exact_main_drop_fn drop_ctx, void *user_data,
    exact_svc_cb on_done, exact_drop_cb on_drop, void *done_userdata
) {
#ifdef __wasm__
    (void)run;
    if (drop_ctx) drop_ctx(user_data);
    if (on_done) {
        exact_svc_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false;
        rep.code = exact_str_lit("E_UNSUPPORTED");
        rep.message = exact_str_lit(
            "A web page has no native window, activity, or view controller handles; "
            "use browser APIs or device packages instead.");
        on_done(call, &rep, done_userdata);
    } else if (on_drop) {
        on_drop(done_userdata);
    }
#else
    if (!run || !drop_ctx) {
        if (drop_ctx) drop_ctx(user_data);
        if (on_done) {
            exact_svc_reply rep;
            memset(&rep, 0, sizeof(rep));
            rep.ok = false;
            rep.code = exact_str_lit("E_INVALID_ARG");
            rep.message = exact_str_lit("run and drop_ctx must both be non-null");
            on_done(call, &rep, done_userdata);
        } else if (on_drop) {
            on_drop(done_userdata);
        }
        return;
    }
    exact_runtime *rt = call->rt;
    uint64_t req_id = ++rt->next_req;
    exact_svc_push_op_(
        rt, EXACT_PLATFORM_MAIN_RESULT, call->id, req_id, on_done, on_drop, done_userdata);
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->req_id = req_id;
    item->kind = EXACT_PLATFORM_MAIN;
    item->has_main_closure = true;
    item->main_closure.run = run;
    item->main_closure.drop_ctx = drop_ctx;
    item->main_closure.user_data = user_data;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_PLATFORM_MAIN);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)req_id);
    exact_work_push_(rt, item);
#endif
}

/* --- Streams to a screen (LLP 1279 step 5c, LLP 1172.008 E4) --- */
static inline void exact_stream_open(exact_call *call, int kind, uint32_t capacity) {
    if (!call || call->answered) return;
    exact_runtime *rt = call->rt;
    uint32_t cap = (kind == EXACT_STREAM_EVERY) ? (capacity ? capacity : 64u) : 1u;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_OPEN;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_OPEN);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_val_w_f64(&item->record, (double)kind);
    exact_val_w_f64(&item->record, (double)cap);
    exact_work_push_(rt, item);
}

static inline void exact_stream_on_demand(
    exact_call *call, exact_stream_demand_cb on_demand, exact_drop_cb on_drop, void *userdata
) {
    if (!call) return;
    struct exact_svc_state_ *svc = exact_svc_ensure_(call->rt);
    for (exact_stream_cb_ *s = svc->streams; s; s = s->next) {
        if (s->call_id == call->id) {
            if (s->on_drop) s->on_drop(s->userdata);
            s->on_demand = on_demand;
            s->on_drop = on_drop;
            s->userdata = userdata;
            return;
        }
    }
    exact_stream_cb_ *s = (exact_stream_cb_ *)calloc(1, sizeof(exact_stream_cb_));
    if (!s) abort();
    s->call_id = call->id;
    s->on_demand = on_demand;
    s->on_drop = on_drop;
    s->userdata = userdata;
    s->next = svc->streams;
    svc->streams = s;
}

static inline void exact_stream_emit(
    exact_call *call, const uint8_t *encoded_val, size_t val_len
) {
    if (!call || call->answered) return;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_EMIT;
    exact_val_w_list(&item->record, 3u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT);
    exact_val_w_f64(&item->record, (double)call->id);
    if (encoded_val && val_len > 0) {
        exact_buf_append(&item->record, encoded_val, val_len);
    } else {
        exact_val_w_unit(&item->record);
    }
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_emit_table(exact_call *call, exact_table_ref_ ref) {
    if (!call || call->answered || (!ref.owned && !ref.held)) return;
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->is_bytes_sample = false;
    if (ref.owned) {
        item->kind = EXACT_STREAM_EMIT_VIEW;
        item->owned_table = exact_slab_buf_retain_(ref.owned);
        exact_val_w_list(&item->record, 4u);
        exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_VIEW);
        exact_val_w_f64(&item->record, (double)call->id);
    } else {
        item->kind = EXACT_STREAM_EMIT_HANDLE;
        item->held_table = exact_held_retain_(ref.held);
        exact_val_w_list(&item->record, 4u);
        exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_HANDLE);
        exact_val_w_f64(&item->record, (double)call->id);
        exact_val_w_f64(&item->record, (double)ref.held->handle);
        exact_val_w_bool(&item->record, false);
    }
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_emit_bytes(exact_call *call, const uint8_t *data, size_t len) {
    if (!call || call->answered) return;
    exact_slab_buf_ *buf = (exact_slab_buf_ *)calloc(1, sizeof(exact_slab_buf_));
    if (!buf) abort();
    buf->refs = 1u;
    buf->length = len;
    if (len > 0) {
        buf->bytes = (uint8_t *)malloc(len);
        if (!buf->bytes) abort();
        if (data) memcpy(buf->bytes, data, len);
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_EMIT_VIEW;
    item->is_bytes_sample = true;
    item->owned_table = buf;
    exact_val_w_list(&item->record, 4u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_EMIT_VIEW);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_work_push_(call->rt, item);
}

static inline void exact_stream_end(exact_call *call) {
    if (!call || call->answered) return;
    call->answered = true;
    exact_runtime *rt = call->rt;
    if (rt->svc) {
        for (exact_stream_cb_ **p = &rt->svc->streams; *p; p = &(*p)->next) {
            if ((*p)->call_id == call->id) {
                exact_stream_cb_ *d = *p;
                *p = d->next;
                if (d->on_drop) d->on_drop(d->userdata);
                free(d);
                break;
            }
        }
    }
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = call->id;
    item->kind = EXACT_STREAM_END;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_STREAM_END);
    exact_val_w_f64(&item->record, (double)call->id);
    exact_work_push_(rt, item);
    exact_call_unlink_(rt, call, false);
}

/* --- Resource waking / refresh (LLP 1279 step 5c) --- */
static inline void exact_refresh_many(
    exact_runtime *rt, const char *const *names, size_t count
) {
    exact_work_item_ *item = (exact_work_item_ *)calloc(1, sizeof(exact_work_item_));
    if (!item) abort();
    item->call_id = EXACT_SESSION;
    item->kind = EXACT_REFRESH;
    exact_val_w_list(&item->record, 2u);
    exact_val_w_f64(&item->record, (double)EXACT_REFRESH);
    exact_val_w_list(&item->record, (uint32_t)count);
    for (size_t i = 0; i < count; i++) {
        exact_val_w_cstr(&item->record, names[i] ? names[i] : "");
    }
    exact_work_push_(rt, item);
}

static inline void exact_refresh(exact_runtime *rt, const char *name) {
    if (!name || !name[0]) return;
    exact_refresh_many(rt, &name, 1u);
}

static inline void exact_refresh_all(exact_runtime *rt) {
    exact_refresh_many(rt, NULL, 0u);
}

/* --- Internal turn-emission helpers used by exact_app.h --- */
static inline size_t exact_out_alloc_view_(exact_runtime *rt, size_t *view_cap) {
    if (rt->out_view_count == *view_cap) {
        *view_cap = *view_cap ? *view_cap * 2u : 8u;
        rt->out_views = (exact_view *)realloc(rt->out_views, *view_cap * sizeof(exact_view));
        rt->out_bodies = (uint8_t **)realloc(rt->out_bodies, *view_cap * sizeof(uint8_t *));
        rt->out_slabs = (exact_slab_buf_ **)realloc(rt->out_slabs, *view_cap * sizeof(exact_slab_buf_ *));
        if (!rt->out_views || !rt->out_bodies || !rt->out_slabs) abort();
    }
    return rt->out_view_count++;
}

static inline size_t exact_svc_push_body_view_(
    exact_runtime *rt, uint8_t *data, size_t len, size_t *view_cap
) {
    size_t place = exact_out_alloc_view_(rt, view_cap);
    rt->out_views[place].handle = 0;
    rt->out_views[place].bytes.data = data;
    rt->out_views[place].bytes.length = len;
    rt->out_bodies[place] = data;
    rt->out_slabs[place] = NULL;
    return place;
}

static inline void exact_out_push_body_(
    exact_runtime *rt, exact_work_item_ *item, size_t *view_cap, size_t *body_bytes
) {
    size_t place = exact_svc_push_body_view_(rt, item->body, item->body_len, view_cap);
    item->body = NULL;
    *body_bytes += item->body_len;
    exact_val_w_some(&rt->out_records);
    exact_val_w_f64(&rt->out_records, (double)place);
}

static inline size_t exact_svc_push_slab_view_(
    exact_runtime *rt, exact_slab_buf_ *buf, size_t *view_cap, size_t *body_bytes
) {
    size_t place = exact_out_alloc_view_(rt, view_cap);
    rt->out_bodies[place] = NULL;
#ifdef __wasm__
    rt->out_views[place].handle = 0;
    rt->out_views[place].bytes.data = buf->bytes;
    rt->out_views[place].bytes.length = buf->length;
    rt->out_slabs[place] = buf;
    *body_bytes += buf->length;
#else
    (void)body_bytes;
    rt->out_views[place].handle = (uint64_t)(uintptr_t)buf;
    rt->out_views[place].bytes.data = buf->bytes;
    rt->out_views[place].bytes.length = buf->length;
    rt->out_slabs[place] = NULL;
#endif
    return place;
}

static inline void exact_svc_drain_pending_(exact_runtime *rt) {
    (void)rt;
}

static inline void exact_svc_item_extra_(
    const exact_work_item_ *item, size_t *extra_rec, size_t *extra_body
) {
    if (item->kind == EXACT_SEND || item->kind == EXACT_SECRET || item->kind == EXACT_FILE) {
        *extra_rec += 20u;
    } else if (item->kind == EXACT_ANSWER_VIEW || item->kind == EXACT_PLATFORM_MAIN) {
        *extra_rec += 9u;
    } else if (item->kind == EXACT_STREAM_EMIT_VIEW) {
        *extra_rec += 10u;
    } else if (item->kind == EXACT_PACKAGE_CALL || item->kind == EXACT_PACKAGE_SUBSCRIBE) {
        *extra_rec += 5u + item->extra_view_count * 9u;
        for (size_t i = 0; i < item->extra_view_count; i++) *extra_body += item->extra_view_lens[i];
    }
#ifdef __wasm__
    if ((item->kind == EXACT_ANSWER_VIEW || item->kind == EXACT_STREAM_EMIT_VIEW)
        && item->owned_table) {
        *extra_body += item->owned_table->length;
    }
#endif
}

static inline void exact_svc_emit_work_item_(
    exact_runtime *rt, exact_work_item_ *item, size_t *view_cap, size_t *body_bytes
) {
    if (item->kind == EXACT_SECRET || item->kind == EXACT_FILE) {
        if (item->has_body) {
            exact_out_push_body_(rt, item, view_cap, body_bytes);
        } else {
            exact_val_w_none(&rt->out_records);
        }
        if (item->tail && item->tail_len > 0) {
            exact_buf_append(&rt->out_records, item->tail, item->tail_len);
        }
    } else if (item->kind == EXACT_PACKAGE_CALL || item->kind == EXACT_PACKAGE_SUBSCRIBE) {
        exact_val_w_list(&rt->out_records, (uint32_t)item->extra_view_count);
        for (size_t i = 0; i < item->extra_view_count; i++) {
            size_t place = exact_svc_push_body_view_(
                rt, item->extra_views[i], item->extra_view_lens[i], view_cap);
            item->extra_views[i] = NULL;
            *body_bytes += item->extra_view_lens[i];
            exact_val_w_f64(&rt->out_records, (double)place);
        }
    } else if (item->kind == EXACT_PLATFORM_MAIN && item->has_main_closure) {
        size_t sz = sizeof(exact_main_closure);
        uint8_t *copy = (uint8_t *)malloc(sz);
        if (!copy) abort();
        memcpy(copy, &item->main_closure, sz);
        item->has_main_closure = false; /* ownership transfers to Exact */
        size_t place = exact_svc_push_body_view_(rt, copy, sz, view_cap);
        *body_bytes += sz;
        exact_val_w_f64(&rt->out_records, (double)place);
    } else if (item->kind == EXACT_STREAM_EMIT_VIEW && item->owned_table) {
        size_t place = exact_svc_push_slab_view_(rt, item->owned_table, view_cap, body_bytes);
        item->owned_table = NULL;
        exact_val_w_f64(&rt->out_records, (double)place);
        exact_val_w_bool(&rt->out_records, item->is_bytes_sample);
    } else if (item->kind == EXACT_STREAM_EMIT_HANDLE && item->held_table) {
        exact_held_release_(item->held_table);
        item->held_table = NULL;
    }
}

static inline bool exact_svc_refuse_wasm_(exact_runtime *rt, exact_work_item_ *item) {
    uint8_t ev = 0;
    if (item->kind == EXACT_SECRET) ev = EXACT_SECRET_RESULT;
    else if (item->kind == EXACT_FILE) ev = EXACT_FILE_RESULT;
    else if (item->kind == EXACT_BG) ev = EXACT_BG_RESULT;
    else if (item->kind == EXACT_PACKAGE_CALL) ev = EXACT_PACKAGE_RESULT;
    else if (item->kind == EXACT_PLATFORM_MAIN) ev = EXACT_PLATFORM_MAIN_RESULT;
    else return false;
    exact_svc_op_ *hit = NULL;
    if (rt->svc) {
        for (exact_svc_op_ **p = &rt->svc->ops; *p; p = &(*p)->next) {
            if ((*p)->event_kind == ev && (*p)->req_id == item->req_id) {
                hit = *p; *p = hit->next; break;
            }
        }
    }
    if (!hit) return true;
    exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
    exact_str code = exact_str_lit("E_TOO_LARGE");
    exact_str msg = exact_str_lit("WebAssembly memory limit: payload exceeds 16 MiB batch limit");
    if (ev == EXACT_PACKAGE_RESULT && hit->on_pkg_reply && (hit->call_id == EXACT_SESSION || c)) {
        exact_pkg_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false; rep.code = code; rep.message = msg;
        hit->on_pkg_reply(c, &rep, hit->userdata);
    } else if (hit->on_reply && (hit->call_id == EXACT_SESSION || c)) {
        exact_svc_reply rep;
        memset(&rep, 0, sizeof(rep));
        rep.ok = false; rep.code = code; rep.message = msg;
        hit->on_reply(c, &rep, hit->userdata);
    } else if (hit->on_drop) {
        hit->on_drop(hit->userdata);
    }
    free(hit);
    return true;
}

static inline exact_svc_op_ *exact_svc_take_op_(exact_runtime *rt, uint8_t ev_kind, uint64_t req_id) {
    if (!rt->svc) return NULL;
    for (exact_svc_op_ **p = &rt->svc->ops; *p; p = &(*p)->next) {
        if ((*p)->event_kind == ev_kind && (*p)->req_id == req_id) {
            exact_svc_op_ *hit = *p;
            *p = hit->next;
            return hit;
        }
    }
    return NULL;
}

static inline void exact_svc_drop_call_(exact_runtime *rt, uint64_t call_id) {
    if (!rt->svc) return;
    for (exact_svc_timer_ **p = &rt->svc->timers; *p; ) {
        if ((*p)->call_id == call_id) {
            exact_svc_timer_ *d = *p;
            *p = d->next;
            exact_svc_emit_timer_clear_(rt, d->timer_id);
            if (d->on_drop) d->on_drop(d->userdata);
            free(d);
        } else {
            p = &(*p)->next;
        }
    }
    for (exact_svc_op_ **p = &rt->svc->ops; *p; ) {
        if ((*p)->call_id == call_id) {
            exact_svc_op_ *d = *p;
            *p = d->next;
            if (d->on_drop) d->on_drop(d->userdata);
            free(d);
        } else {
            p = &(*p)->next;
        }
    }
    for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; ) {
        if ((*p)->call_id == call_id) {
            exact_pkg_sub_ *d = *p;
            *p = d->next;
            if (d->on_drop) d->on_drop(d->userdata);
            free(d);
        } else {
            p = &(*p)->next;
        }
    }
    for (exact_stream_cb_ **p = &rt->svc->streams; *p; ) {
        if ((*p)->call_id == call_id) {
            exact_stream_cb_ *d = *p;
            *p = d->next;
            if (d->on_drop) d->on_drop(d->userdata);
            free(d);
        } else {
            p = &(*p)->next;
        }
    }
}

static inline void exact_svc_close_(exact_runtime *rt) {
    if (!rt->svc) return;
    while (rt->svc->timers) {
        exact_svc_timer_ *t = rt->svc->timers;
        rt->svc->timers = t->next;
        if (t->on_drop) t->on_drop(t->userdata);
        free(t);
    }
    while (rt->svc->ops) {
        exact_svc_op_ *op = rt->svc->ops;
        rt->svc->ops = op->next;
        if (op->on_drop) op->on_drop(op->userdata);
        free(op);
    }
    while (rt->svc->pkg_subs) {
        exact_pkg_sub_ *s = rt->svc->pkg_subs;
        rt->svc->pkg_subs = s->next;
        if (s->on_drop) s->on_drop(s->userdata);
        free(s);
    }
    while (rt->svc->streams) {
        exact_stream_cb_ *s = rt->svc->streams;
        rt->svc->streams = s->next;
        if (s->on_drop) s->on_drop(s->userdata);
        free(s);
    }
    free(rt->svc);
    rt->svc = NULL;
}

static inline int exact_svc_handle_event_(
    exact_runtime *rt, const exact_batch *events, int kind, uint32_t fields, exact_val_r *r
) {
    if (kind == EXACT_CLOCK && fields == 6u) {
        double ws = 0.0, wn = 0.0, ms = 0.0, mn = 0.0;
        uint32_t wc = 0;
        if (!exact_val_r_f64(r, &ws) || !exact_val_r_f64(r, &wn)
            || !exact_val_r_f64(r, &ms) || !exact_val_r_f64(r, &mn)
            || !exact_val_r_list(r, &wc)) return -1;
        struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
        svc->clock.wall_secs = ws;
        svc->clock.wall_nanos = wn;
        svc->clock.mono_secs = ms;
        svc->clock.mono_nanos = mn;
        for (uint32_t k = 0; k < wc; k++) {
            double w = 0.0;
            if (!exact_val_r_f64(r, &w)) return -1;
            if (k < 8u) svc->clock.entropy[k] = (uint32_t)w;
        }
        svc->clock.valid = true;
        return 1;
    }
    if (kind == EXACT_TIMER_FIRED && fields == 2u) {
        double tf = 0.0;
        if (!exact_val_r_f64(r, &tf)) return -1;
        uint64_t tid = (uint64_t)tf;
        exact_svc_timer_ *hit = NULL;
        if (rt->svc) {
            for (exact_svc_timer_ **p = &rt->svc->timers; *p; p = &(*p)->next) {
                if ((*p)->timer_id == tid) { hit = *p; *p = hit->next; break; }
            }
        }
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                if (hit->on_fire) hit->on_fire(c, tid, hit->userdata);
            } else if (hit->on_drop) {
                hit->on_drop(hit->userdata);
            }
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_LIFE && fields == 3u) {
        double lkf = 0.0, tidf = 0.0;
        if (!exact_val_r_f64(r, &lkf) || !exact_val_r_f64(r, &tidf)) return -1;
        int lk = (int)lkf;
        struct exact_svc_state_ *svc = exact_svc_ensure_(rt);
        if (lk == EXACT_LIFE_FOREGROUND || lk == EXACT_LIFE_BACKGROUND) svc->life_state = lk;
        if (svc->life_cb) svc->life_cb(rt, lk, (uint64_t)tidf, svc->life_ud);
        return 1;
    }
    if (kind == EXACT_LIFE_TASK_RESULT && fields == 7u) {
        double reqf = 0.0, tidf = 0.0;
        bool ok = false, has_rem = false;
        double rem = 0.0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok) || !exact_val_r_f64(r, &tidf)) return -1;
        if (r->pos < r->len && r->data[r->pos] == EXACT_SOME) {
            r->pos++; has_rem = true;
            if (!exact_val_r_f64(r, &rem)) return -1;
        } else if (r->pos < r->len && r->data[r->pos] == EXACT_NONE) {
            r->pos++;
        } else return -1;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_LIFE_TASK_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok; rep.task_id = (uint64_t)tidf;
                rep.has_remaining_ms = has_rem; rep.remaining_ms = rem;
                rep.code = code; rep.message = msg;
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
            return 1;
        }
        return 2;
    }
    if ((kind == EXACT_SECRET_RESULT || kind == EXACT_FILE_RESULT) && fields == 7u) {
        double reqf = 0.0, placef = 0.0;
        bool ok = false, has_data = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        if (r->pos < r->len && r->data[r->pos] == EXACT_SOME) {
            r->pos++; has_data = true;
            if (!exact_val_r_f64(r, &placef) || (size_t)placef >= events->view_count) return -1;
        } else if (r->pos < r->len && r->data[r->pos] == EXACT_NONE) {
            r->pos++;
        } else return -1;
        size_t meta_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t meta_end = r->pos;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, (uint8_t)kind, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok; rep.has_data = has_data;
                rep.meta.data = r->data + meta_start;
                rep.meta.length = meta_end - meta_start;
                rep.code = code; rep.message = msg;
                if (has_data) {
                    const exact_view *v = &events->views[(size_t)placef];
                    rep.data.length = v->bytes.length;
                    if (v->bytes.length > 0) {
#ifdef __wasm__
                        uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                        if (!exact_view_read(v, 0, v->bytes.length, copy)) { free(hit); return -1; }
                        rep.data.data = copy;
#else
                        rep.data.data = v->bytes.data;
#endif
                    }
                }
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_BG_RESULT && fields == 6u) {
        double reqf = 0.0;
        bool ok = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_BG_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok;
                rep.meta.data = r->data + val_start;
                rep.meta.length = val_end - val_start;
                rep.code = code; rep.message = msg;
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
            return 1;
        }
        return 2;
    }
    if (kind == EXACT_PACKAGE_RESULT && fields == 7u) {
        double reqf = 0.0;
        bool ok = false;
        uint32_t vcount = 0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_list(r, &vcount)) return -1;
        exact_bytes *vlist = vcount
            ? (exact_bytes *)exact_arena_alloc(rt, vcount * sizeof(exact_bytes)) : NULL;
        for (uint32_t k = 0; k < vcount; k++) {
            double pf = 0.0;
            if (!exact_val_r_f64(r, &pf) || (size_t)pf >= events->view_count) return -1;
            const exact_view *v = &events->views[(size_t)pf];
            vlist[k].length = v->bytes.length;
            vlist[k].data = NULL;
            if (v->bytes.length > 0) {
#ifdef __wasm__
                uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                if (!exact_view_read(v, 0, v->bytes.length, copy)) return -1;
                vlist[k].data = copy;
#else
                vlist[k].data = v->bytes.data;
#endif
            }
        }
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_PACKAGE_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_pkg_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok;
                rep.value.data = r->data + val_start;
                rep.value.length = val_end - val_start;
                rep.views = vlist; rep.view_count = vcount;
                rep.code = code; rep.message = msg;
                if (hit->on_pkg_reply) hit->on_pkg_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
        }
        return 1;
    }
    if (kind == EXACT_PACKAGE_EVENT && fields == 7u) {
        double subf = 0.0, evkf = 0.0;
        uint32_t vcount = 0;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &subf) || !exact_val_r_f64(r, &evkf)) return -1;
        size_t val_start = r->pos;
        if (!exact_val_r_skip(r)) return -1;
        size_t val_end = r->pos;
        if (!exact_val_r_list(r, &vcount)) return -1;
        exact_bytes *vlist = vcount
            ? (exact_bytes *)exact_arena_alloc(rt, vcount * sizeof(exact_bytes)) : NULL;
        for (uint32_t k = 0; k < vcount; k++) {
            double pf = 0.0;
            if (!exact_val_r_f64(r, &pf) || (size_t)pf >= events->view_count) return -1;
            const exact_view *v = &events->views[(size_t)pf];
            vlist[k].length = v->bytes.length;
            vlist[k].data = NULL;
            if (v->bytes.length > 0) {
#ifdef __wasm__
                uint8_t *copy = (uint8_t *)exact_arena_alloc(rt, v->bytes.length);
                if (!exact_view_read(v, 0, v->bytes.length, copy)) return -1;
                vlist[k].data = copy;
#else
                vlist[k].data = v->bytes.data;
#endif
            }
        }
        if (!exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        uint64_t sub_id = (uint64_t)subf;
        int ev_kind = (int)evkf;
        exact_pkg_sub_ *hit = NULL;
        if (rt->svc) {
            for (exact_pkg_sub_ **p = &rt->svc->pkg_subs; *p; p = &(*p)->next) {
                if ((*p)->sub_id == sub_id) {
                    hit = *p;
                    if (ev_kind != EXACT_PKG_EVENT_ITEM) *p = hit->next;
                    break;
                }
            }
        }
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_pkg_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = (ev_kind != EXACT_PKG_EVENT_ERROR);
                rep.value.data = r->data + val_start;
                rep.value.length = val_end - val_start;
                rep.views = vlist; rep.view_count = vcount;
                rep.code = code; rep.message = msg;
                if (hit->on_event) hit->on_event(c, ev_kind, &rep, hit->userdata);
            } else if (ev_kind != EXACT_PKG_EVENT_ITEM && hit->on_drop) {
                hit->on_drop(hit->userdata);
            }
            if (ev_kind != EXACT_PKG_EVENT_ITEM) free(hit);
        }
        return 1;
    }
    if (kind == EXACT_PLATFORM_MAIN_RESULT && fields == 5u) {
        double reqf = 0.0;
        bool ok = false;
        exact_str code = { NULL, 0 }, msg = { NULL, 0 };
        if (!exact_val_r_f64(r, &reqf) || !exact_val_r_bool(r, &ok)
            || !exact_val_r_str(r, &code) || !exact_val_r_str(r, &msg)) return -1;
        exact_svc_op_ *hit = exact_svc_take_op_(rt, EXACT_PLATFORM_MAIN_RESULT, (uint64_t)reqf);
        if (hit) {
            exact_call *c = hit->call_id == EXACT_SESSION ? NULL : exact_call_find_(rt, hit->call_id);
            if (hit->call_id == EXACT_SESSION || c != NULL) {
                exact_svc_reply rep;
                memset(&rep, 0, sizeof(rep));
                rep.ok = ok; rep.code = code; rep.message = msg;
                if (hit->on_reply) hit->on_reply(c, &rep, hit->userdata);
            } else if (hit->on_drop) hit->on_drop(hit->userdata);
            free(hit);
        }
        return 1;
    }
    if (kind == EXACT_STREAM_DEMAND && fields == 3u) {
        double callf = 0.0, credf = 0.0;
        if (!exact_val_r_f64(r, &callf) || !exact_val_r_f64(r, &credf)) return -1;
        uint64_t cid = (uint64_t)callf;
        uint32_t credits = (uint32_t)credf;
        if (rt->svc) {
            for (exact_stream_cb_ *s = rt->svc->streams; s; s = s->next) {
                if (s->call_id == cid) {
                    exact_call *c = exact_call_find_(rt, cid);
                    if (c && s->on_demand) s->on_demand(c, credits, s->userdata);
                    break;
                }
            }
        }
        return 1;
    }
    return 0;
}

#endif /* EXACT_SERVICES_H */
