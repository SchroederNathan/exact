/* Low-level WebAssembly carrier boundary fixture in C. */
#include "exact_library.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

__attribute__((import_module("exact"), import_name("wake")))
extern void exact_wasm_wake(uint64_t opening);

__attribute__((import_module("exact"), import_name("read")))
extern int32_t exact_wasm_read(uint64_t handle, size_t from, size_t length, uint8_t *into);

__attribute__((no_builtin("memcpy")))
void *memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = dst;
    const uint8_t *s = src;
    for (size_t i = 0; i < n; i++) d[i] = s[i];
    return dst;
}

__attribute__((no_builtin("memset")))
void *memset(void *dst, int c, size_t n) {
    uint8_t *d = dst;
    for (size_t i = 0; i < n; i++) d[i] = (uint8_t)c;
    return dst;
}

__attribute__((no_builtin("memcmp")))
static int memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *p = a, *q = b;
    for (size_t i = 0; i < n; i++) {
        if (p[i] != q[i]) return (int)p[i] - (int)q[i];
    }
    return 0;
}

static size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

static uint8_t reserve_area[128 * 1024] __attribute__((aligned(8)));
static uint8_t out_buf[128 * 1024] __attribute__((aligned(8)));
static size_t out_len;
static uint32_t out_records;
static exact_view out_views[2] __attribute__((aligned(8)));
static uint32_t reserve_mode; /* 0: normal, 1: return 0, 2: unaligned, 3: out of bounds */
static uint64_t saved_handle;
static bool fill_forever;
static bool release_pending_handle;
static uint64_t release_handle;

typedef struct {
    const uint8_t *at, *end;
    bool wrong;
} in_t;

static void take(in_t *in, void *to, size_t n) {
    if ((size_t)(in->end - in->at) < n) {
        in->wrong = true;
        memset(to, 0, n);
        return;
    }
    memcpy(to, in->at, n);
    in->at += n;
}

static uint32_t take_count(in_t *in, uint8_t tag) {
    uint8_t found;
    uint32_t count;
    take(in, &found, 1);
    in->wrong |= found != tag;
    take(in, &count, 4);
    return in->wrong ? 0 : count;
}

static double take_number(in_t *in) {
    uint8_t found;
    double n;
    take(in, &found, 1);
    in->wrong |= found != EXACT_NUMBER;
    take(in, &n, 8);
    return n;
}

static bool take_bool(in_t *in) {
    uint8_t found, v;
    take(in, &found, 1);
    in->wrong |= found != EXACT_BOOL;
    take(in, &v, 1);
    return v != 0;
}

static exact_bytes take_text(in_t *in) {
    uint32_t len = take_count(in, EXACT_TEXT);
    exact_bytes b = {in->at, len};
    if ((size_t)(in->end - in->at) < len) {
        in->wrong = true;
        b.length = 0;
    }
    in->at += b.length;
    return b;
}

static bool is(exact_bytes s, const char *lit) {
    return s.length == strlen(lit) && memcmp(s.data, lit, s.length) == 0;
}

static void put(const void *p, size_t n) {
    memcpy(out_buf + out_len, p, n);
    out_len += n;
}

static void put_u8(uint8_t v) { put(&v, 1); }

static void put_count(uint8_t tag, uint32_t c) {
    put_u8(tag);
    put(&c, 4);
}

static void put_num(double n) {
    put_u8(EXACT_NUMBER);
    put(&n, 8);
}

static void answer_num(double call, double v) {
    out_records++;
    put_count(EXACT_LIST, 3);
    put_num(EXACT_ANSWER);
    put_num(call);
    put_num(v);
}

typedef struct {
    exact_host host;
} app_t;

static app_t instance_app;

static uint8_t exports_bytes[64];
static exact_library lib_table = {
    EXACT_LIBRARY_VERSION, sizeof(exact_library), {exports_bytes, 5}, NULL, 0,
    NULL, NULL, NULL, NULL, NULL
};

__attribute__((export_name("exact_library")))
const exact_library *exact_wasm_library(void) {
    /* Empty list: [6, 0, 0, 0, 0] */
    exports_bytes[0] = EXACT_LIST;
    return &lib_table;
}

__attribute__((export_name("exact_reserve")))
void *exact_reserve(size_t length) {
    if (reserve_mode == 1) return NULL;
    if (reserve_mode == 2) return reserve_area + 1;
    if (reserve_mode == 3) return (void *)(__builtin_wasm_memory_size(0) * 65536u - 4u);
    if (length > sizeof reserve_area) return NULL;
    return reserve_area;
}

__attribute__((export_name("exact_open")))
void *exact_open(const exact_host *host) {
    instance_app.host = *host;
    return &instance_app;
}

__attribute__((export_name("exact_turn")))
int32_t exact_turn(void *open, const exact_batch *events, exact_batch *work) {
    (void)open;
    out_len = 0;
    out_records = 0;
    put_count(EXACT_LIST, 0);

    if (fill_forever) {
        for (uint32_t i = 0; i < EXACT_WASM_RECORDS; i++) {
            out_records++;
            put_count(EXACT_LIST, 2);
            put_num(EXACT_KEEP);
            put_num(1.0);
        }
        memcpy(out_buf + 1, &out_records, 4);
        work->records = (exact_bytes){out_buf, out_len};
        work->views = NULL;
        work->view_count = 0;
        return 0;
    }

    in_t in = {events->records.data, events->records.data + events->records.length, false};
    uint32_t count = take_count(&in, EXACT_LIST);
    for (uint32_t i = 0; i < count; i++) {
        uint32_t fields = take_count(&in, EXACT_LIST);
        if (!fields) return 2;
        int kind = (int)take_number(&in);
        if (kind == EXACT_OPENED) {
            (void)take_bool(&in);
        } else if (kind == EXACT_CLOCK) {
            (void)take_number(&in);
            (void)take_number(&in);
            (void)take_number(&in);
            (void)take_number(&in);
            uint32_t words = take_count(&in, EXACT_LIST);
            for (uint32_t w = 0; w < words; w++) (void)take_number(&in);
        } else if (kind == EXACT_KEPT) {
            uint64_t h = (uint64_t)take_number(&in);
            bool ok = take_bool(&in);
            if (ok && release_pending_handle && h == release_handle) {
                out_records++;
                put_count(EXACT_LIST, 2);
                put_num(EXACT_RELEASE);
                put_num((double)h);
                release_pending_handle = false;
            }
        } else if (kind == EXACT_DROPPED) {
            (void)take_number(&in);
        } else if (kind == EXACT_CALL) {
            double call = take_number(&in);
            exact_bytes source = take_text(&in);
            uint32_t argc = take_count(&in, EXACT_LIST);
            double args[4] = {0, 0, 0, 0};
            for (uint32_t a = 0; a < argc && a < 4; a++) args[a] = take_number(&in);
            uint32_t tcount = take_count(&in, EXACT_LIST);
            exact_view view = {0, {NULL, 0}};
            if (tcount == 1) {
                size_t place = (size_t)take_number(&in);
                if (place < events->view_count) view = events->views[place];
            }
            if (in.wrong) return 2;

            if (is(source, "layout")) {
                const size_t layout[] = {
                    sizeof(exact_bytes),
                    offsetof(exact_bytes, length),
                    sizeof(exact_view),
                    offsetof(exact_view, bytes),
                    sizeof(exact_batch),
                    offsetof(exact_batch, views),
                    offsetof(exact_batch, view_count),
                    sizeof(exact_host),
                    offsetof(exact_host, context),
                    offsetof(exact_host, wake),
                    sizeof(exact_library),
                    offsetof(exact_library, exports),
                    offsetof(exact_library, functions),
                    offsetof(exact_library, function_count),
                    offsetof(exact_library, open),
                    offsetof(exact_library, turn),
                    offsetof(exact_library, release),
                    offsetof(exact_library, close),
                    offsetof(exact_library, drop_view),
                    EXACT_WASM_RECORDS,
                    EXACT_WASM_BYTES,
                };
                out_records++;
                put_count(EXACT_LIST, 3);
                put_num(EXACT_ANSWER);
                put_num(call);
                put_count(EXACT_LIST, 21);
                for (uint32_t k = 0; k < 21; k++) put_num((double)layout[k]);
            } else if (is(source, "fill")) {
                fill_forever = true;
                for (uint32_t k = 0; k < EXACT_WASM_RECORDS; k++) {
                    out_records++;
                    put_count(EXACT_LIST, 2);
                    put_num(EXACT_KEEP);
                    put_num((double)view.handle);
                }
            } else if (is(source, "trap")) {
                __builtin_trap();
            } else if (is(source, "fail")) {
                return 3;
            } else if (is(source, "grow")) {
                size_t prev_pages = __builtin_wasm_memory_grow(0, 4);
                if (prev_pages == (size_t)-1) return 4;
                /* Write the work batch inside the newly grown memory region. */
                uint8_t *grown = (uint8_t *)(prev_pages * 65536u);
                out_records = 1;
                out_len = 0;
                put_count(EXACT_LIST, 1);
                put_count(EXACT_LIST, 3);
                put_num(EXACT_ANSWER);
                put_num(call);
                put_num((double)(prev_pages + 4));
                memcpy(grown, out_buf, out_len);
                work->records = (exact_bytes){grown, out_len};
                work->views = NULL;
                work->view_count = 0;
                return 0;
            } else if (is(source, "remember")) {
                saved_handle = view.handle;
                answer_num(call, (double)saved_handle);
            } else if (is(source, "keep_then_release")) {
                saved_handle = view.handle;
                release_handle = view.handle;
                release_pending_handle = true;
                out_records++;
                put_count(EXACT_LIST, 2);
                put_num(EXACT_KEEP);
                put_num((double)view.handle);
                answer_num(call, (double)view.handle);
            } else if (is(source, "read_probe")) {
                /* args: [mode, from, len] */
                int mode = (int)args[0];
                uint32_t from = (uint32_t)args[1];
                uint32_t len = (uint32_t)args[2];
                uint8_t scratch[64];
                uint64_t handle = (mode == 0 || mode == 3) ? view.handle
                                : (mode == 1) ? 999999ULL
                                              : saved_handle;
                uint8_t *dst = (mode == 3)
                                   ? (uint8_t *)(__builtin_wasm_memory_size(0) * 65536u - 2u)
                                   : scratch;
                int32_t status = exact_wasm_read(handle, from, len, dst);
                answer_num(call, (double)status);
            } else if (is(source, "bad_work")) {
                int mode = (int)args[0];
                if (mode == 0) {
                    /* records.data out of bounds */
                    work->records = (exact_bytes){
                        (uint8_t *)(__builtin_wasm_memory_size(0) * 65536u - 2u), 16
                    };
                    work->views = NULL;
                    work->view_count = 0;
                    return 0;
                } else if (mode == 1) {
                    /* records.length > EXACT_WASM_BYTES */
                    work->records = (exact_bytes){out_buf, EXACT_WASM_BYTES + 1};
                    work->views = NULL;
                    work->view_count = 0;
                    return 0;
                } else if (mode == 2) {
                    /* misaligned views pointer */
                    memcpy(out_buf + 1, &out_records, 4);
                    work->records = (exact_bytes){out_buf, out_len};
                    work->views = (const exact_view *)((uintptr_t)out_views + 4);
                    work->view_count = 1;
                    return 0;
                } else if (mode == 3) {
                    /* work view with non-zero handle */
                    memcpy(out_buf + 1, &out_records, 4);
                    out_views[0].handle = 7;
                    out_views[0].bytes = (exact_bytes){out_buf, 1};
                    work->records = (exact_bytes){out_buf, out_len};
                    work->views = out_views;
                    work->view_count = 1;
                    return 0;
                } else if (mode == 4) {
                    /* view bytes out of bounds */
                    memcpy(out_buf + 1, &out_records, 4);
                    out_views[0].handle = 0;
                    out_views[0].bytes = (exact_bytes){
                        (uint8_t *)(__builtin_wasm_memory_size(0) * 65536u - 1u), 8
                    };
                    work->records = (exact_bytes){out_buf, out_len};
                    work->views = out_views;
                    work->view_count = 1;
                    return 0;
                }
            } else if (is(source, "set_reserve_mode")) {
                reserve_mode = (uint32_t)args[0];
                answer_num(call, (double)reserve_mode);
            } else if (is(source, "wake")) {
                exact_wasm_wake((uint64_t)args[0]);
                answer_num(call, 1.0);
            } else if (is(source, "count")) {
                answer_num(call, 1.0);
            }
        }
    }

    memcpy(out_buf + 1, &out_records, 4);
    work->records = (exact_bytes){out_buf, out_len};
    work->views = NULL;
    work->view_count = 0;
    return 0;
}

__attribute__((export_name("exact_release")))
void exact_release(void *app) { (void)app; }

__attribute__((export_name("exact_close")))
void exact_close(void *app) { (void)app; }
