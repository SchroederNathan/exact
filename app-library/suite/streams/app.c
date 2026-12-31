/* Typed C11 suite program for `streams` (LLP 1279 step 5c). */
#include "exact_types.h"

typedef struct { int unused; } StreamsApp;

static void emit_price(exact_call *call, double amount, const char *ccy) {
    exact_buf b;
    exact_buf_init(&b);
    /* Price fields sorted alphabetically: amount, currency. */
    exact_val_w_record(&b, 2u);
    exact_val_w_f64(&b, amount);
    exact_val_w_cstr(&b, ccy);
    exact_stream_emit(call, b.data, b.len);
    exact_buf_free(&b);
}

static void on_prices_step(exact_call *call, uint64_t tid, void *ud) {
    (void)tid; (void)ud;
    emit_price(call, 20.0, "USD");
    /* The feed stays open, as a live one does. */
    emit_price(call, 30.0, "USD");
}

static void prices(StreamsApp *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    emit_price(call, 10.0, "USD");
    exact_timer_set(call, 5u, on_prices_step, NULL, NULL);
}

static void ticks(StreamsApp *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_EVERY, 16u);
    for (int i = 1; i <= 5; i++) {
        exact_buf b;
        exact_buf_init(&b);
        exact_val_w_f64(&b, (double)i);
        exact_stream_emit(call, b.data, b.len);
        exact_buf_free(&b);
    }
    exact_stream_end(call);
}

static void countTo(StreamsApp *app, exact_call *call, exact_str id) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_EVERY, 16u);
    for (size_t i = 1; i <= id.len + 2; i++) {
        exact_buf b;
        exact_buf_init(&b);
        exact_val_w_f64(&b, (double)i);
        exact_stream_emit(call, b.data, b.len);
        exact_buf_free(&b);
    }
    exact_stream_end(call);
}

static void silent(StreamsApp *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    exact_stream_end(call);
}

static void on_rows_step(exact_call *call, uint64_t tid, void *ud) {
    (void)tid; (void)ud;
    RowBuilder b;
    RowBuilder_init(&b, 2u);
    Row r1 = { 1.0, exact_str_lit("alpha") };
    Row r2 = { 2.0, exact_str_lit("beta") };
    RowBuilder_push(&b, &r1);
    RowBuilder_push(&b, &r2);
    RowTable t = RowBuilder_finish(&b);
    exact_stream_emit_table(call, t.ref);
    RowTable_release(&t);
    exact_stream_end(call);
}

static void tableStream(StreamsApp *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    RowBuilder b;
    RowBuilder_init(&b, 1u);
    Row r1 = { 1.0, exact_str_lit("alpha") };
    RowBuilder_push(&b, &r1);
    RowTable t = RowBuilder_finish(&b);
    exact_stream_emit_table(call, t.ref);
    RowTable_release(&t);
    exact_timer_set(call, 5u, on_rows_step, NULL, NULL);
}

static void on_bytes_step(exact_call *call, uint64_t tid, void *ud) {
    (void)tid; (void)ud;
    const char *msg = "stream-bytes-ok";
    exact_stream_emit_bytes(call, (const uint8_t *)msg, strlen(msg));
    exact_stream_end(call);
}

static void bytesStream(StreamsApp *app, exact_call *call) {
    (void)app;
    exact_stream_open(call, EXACT_STREAM_LATEST, 1u);
    exact_stream_emit_bytes(call, (const uint8_t *)"first", 5u);
    exact_timer_set(call, 5u, on_bytes_step, NULL, NULL);
}

EXACT_EXPORT(StreamsApp, prices, ticks, tableStream, bytesStream, countTo, silent);
