/* Typed C11 suite program for `packages` (LLP 1279 step 5c). */
#include "exact_types.h"
#include "exact_packages.h"

typedef struct { int unused; } PackagesApp;

typedef struct {
    int refs;
    int done_calls;
    char os[64];
    int64_t cpus;
    char conn[32];
    int64_t rev;
    bool finished;
} ProbeCtx;

static void release_probe(ProbeCtx *ctx) {
    if (!ctx) return;
    if (--ctx->refs == 0) free(ctx);
}

static void on_drop_probe(void *ud) { release_probe((ProbeCtx *)ud); }

static bool decode_device_info(const exact_bytes *val, char *os_out, size_t os_cap, int64_t *cpus_out) {
    exact_val_r r = { val->data, val->length, 0 };
    uint32_t count = 0;
    if (!exact_val_r_record(&r, &count) || count != 3u) return false;
    exact_str arch = { NULL, 0 }, os = { NULL, 0 };
    double cpus = 0.0;
    /* Fields sorted alphabetically: arch, logicalCpus, os. */
    if (!exact_val_r_str(&r, &arch) || !exact_val_r_f64(&r, &cpus) || !exact_val_r_str(&r, &os)) return false;
    size_t n = os.len < (os_cap - 1u) ? os.len : (os_cap - 1u);
    memcpy(os_out, os.data, n);
    os_out[n] = '\0';
    *cpus_out = (int64_t)cpus;
    return true;
}

static bool decode_network(const exact_bytes *val, char *conn_out, size_t conn_cap, int64_t *rev_out) {
    exact_val_r r = { val->data, val->length, 0 };
    uint32_t count = 0;
    if (!exact_val_r_record(&r, &count) || count != 4u) return false;
    exact_str conn = { NULL, 0 };
    double rev = 0.0;
    bool save = false;
    /* Fields sorted alphabetically: connection, isInternetReachable, revision, saveData. */
    if (!exact_val_r_str(&r, &conn) || !exact_val_r_skip(&r) || !exact_val_r_f64(&r, &rev) || !exact_val_r_bool(&r, &save)) return false;
    size_t n = conn.len < (conn_cap - 1u) ? conn.len : (conn_cap - 1u);
    memcpy(conn_out, conn.data, n);
    conn_out[n] = '\0';
    *rev_out = (int64_t)rev;
    return true;
}

static void maybe_finish(exact_call *call, ProbeCtx *ctx) {
    if (ctx->finished || ctx->done_calls < 2) return;
    ctx->finished = true;
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, ctx->os);
    exact_buf_push(&out, ':');
    exact_buf_fmt_i64(&out, ctx->cpus);
    exact_buf_push(&out, ':');
    exact_buf_cstr(&out, ctx->conn);
    exact_buf_push(&out, ':');
    exact_buf_fmt_i64(&out, ctx->rev);
    exact_answer_probePackages(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void on_info(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    ProbeCtx *ctx = (ProbeCtx *)ud;
    if (!ctx->finished) {
        if (!rep->ok || !decode_device_info(&rep->value, ctx->os, sizeof(ctx->os), &ctx->cpus)) {
            ctx->finished = true;
            exact_fail(call, "E_DECODE", "failed to decode getInfo");
        } else {
            ctx->done_calls++;
            maybe_finish(call, ctx);
        }
    }
    release_probe(ctx);
}

static void on_net(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    ProbeCtx *ctx = (ProbeCtx *)ud;
    if (!ctx->finished) {
        if (!rep->ok || !decode_network(&rep->value, ctx->conn, sizeof(ctx->conn), &ctx->rev)) {
            ctx->finished = true;
            exact_fail(call, "E_DECODE", "failed to decode getNetwork");
        } else {
            ctx->done_calls++;
            maybe_finish(call, ctx);
        }
    }
    release_probe(ctx);
}

static void probePackages(PackagesApp *app, exact_call *call) {
    (void)app;
    ProbeCtx *ctx = (ProbeCtx *)calloc(1, sizeof(ProbeCtx));
    if (!ctx) abort();
    ctx->refs = 2;
    exact_pkg_device_get_info(call, on_info, on_drop_probe, ctx);
    exact_pkg_device_get_network(call, on_net, on_drop_probe, ctx);
}

static void on_refusal(exact_call *call, const exact_pkg_reply *rep, void *ud) {
    (void)ud;
    if (rep->ok) {
        exact_answer_probeRefusal(call, exact_str_lit("unexpected-ok"));
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "refused:");
    exact_buf_append(&out, rep->code.data, rep->code.len);
    exact_answer_probeRefusal(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void probeRefusal(PackagesApp *app, exact_call *call) {
    (void)app;
    exact_pkg_device_get_network(call, on_refusal, NULL, NULL);
}

EXACT_EXPORT(PackagesApp, probePackages, probeRefusal);
