/* Typed C11 suite program for `timers` (LLP 1279 step 5). */
#include "exact_types.h"

typedef struct { int unused; } TimersApp;

typedef struct { uint64_t ms; } WaitCtx;
typedef struct { uint64_t cancel_id; } RaceCtx;
typedef struct { double start_wall; double start_mono_ms; } ClockCtx;

static void free_ctx(void *ud) { free(ud); }

static size_t fmt_u64(uint64_t u, char *buf) {
    char tmp[24];
    size_t k = 0, out = 0;
    do { tmp[k++] = (char)('0' + (u % 10u)); u /= 10u; } while (u);
    while (k) buf[out++] = tmp[--k];
    return out;
}

static void on_wait_fired(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    WaitCtx *ctx = (WaitCtx *)ud;
    char msg[40];
    memcpy(msg, "slept:", 6);
    size_t n = fmt_u64(ctx->ms, msg + 6);
    free(ctx);
    exact_str s = { msg, 6u + n };
    exact_answer_waitFor(call, s);
}

static void on_race_fired(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    RaceCtx *ctx = (RaceCtx *)ud;
    exact_timer_clear(exact_call_runtime(call), ctx->cancel_id);
    free(ctx);
    exact_answer_raceTimeout(call, exact_str_lit("timed-out"));
}

static void on_clock_fired(exact_call *call, uint64_t tid, void *ud) {
    (void)tid;
    ClockCtx *ctx = (ClockCtx *)ud;
    exact_clock_sample c = exact_clock(exact_call_runtime(call));
    double now_mono_ms = c.mono_secs * 1000.0 + c.mono_nanos / 1000000.0;
    bool ok = ctx->start_wall > 1600000000.0 && (now_mono_ms - ctx->start_mono_ms) >= 9.0;
    free(ctx);
    exact_answer_checkClock(call, exact_str_from_cstr(ok ? "clock-ok" : "clock-bad"));
}

static void waitFor(TimersApp *app, exact_call *call, double ms) {
    (void)app;
    WaitCtx *ctx = (WaitCtx *)calloc(1, sizeof(WaitCtx));
    if (!ctx) abort();
    ctx->ms = ms > 0.0 ? (uint64_t)ms : 0u;
    exact_timer_set(call, ctx->ms, on_wait_fired, free_ctx, ctx);
}

static void raceTimeout(TimersApp *app, exact_call *call) {
    (void)app;
    RaceCtx *ctx = (RaceCtx *)calloc(1, sizeof(RaceCtx));
    if (!ctx) abort();
    ctx->cancel_id = exact_timer_set(call, 5000u, NULL, NULL, NULL);
    exact_timer_set(call, 50u, on_race_fired, free_ctx, ctx);
}

static void checkClock(TimersApp *app, exact_call *call) {
    (void)app;
    ClockCtx *ctx = (ClockCtx *)calloc(1, sizeof(ClockCtx));
    if (!ctx) abort();
    exact_clock_sample c = exact_clock(exact_call_runtime(call));
    ctx->start_wall = c.wall_secs;
    ctx->start_mono_ms = c.mono_secs * 1000.0 + c.mono_nanos / 1000000.0;
    exact_timer_set(call, 10u, on_clock_fired, free_ctx, ctx);
}

EXACT_EXPORT(TimersApp, waitFor, raceTimeout, checkClock);
