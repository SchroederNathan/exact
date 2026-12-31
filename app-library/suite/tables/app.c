#include "exact_app.h"
#include "exact_types.h"

typedef struct {
    int unused;
} App;

static void makeItems(App *app, exact_call *call, double count, exact_str tag) {
    (void)app;
    size_t n = (size_t)count;
    ItemBuilder b;
    ItemBuilder_init(&b, n);
    exact_buf label;
    exact_buf_init(&label);
    for (size_t i = 0; i < n; i++) {
        label.len = 0;
        exact_buf_append(&label, tag.data, tag.len);
        exact_buf_push(&label, '-');
        exact_buf_fmt_u64(&label, (uint64_t)i);
        Item row = { (double)i, (i % 2u) == 0u, exact_buf_as_str(&label) };
        if (!ItemBuilder_push(&b, &row)) {
            exact_buf_free(&label);
            ItemBuilder_free(&b);
            exact_fail(call, "E_TABLE", "failed to push item");
            return;
        }
    }
    exact_buf_free(&label);
    ItemTable t = ItemBuilder_finish(&b);
    exact_answer_makeItems(call, t);
    ItemTable_release(&t);
}

static void echoItems(App *app, exact_call *call, ItemTable items) {
    (void)app;
    exact_answer_echoItems(call, items);
}

static void sumItems(App *app, exact_call *call, ItemTable items) {
    (void)app;
    ItemRows rows = ItemTable_rows(items);
    if (rows.len == 0) {
        exact_answer_sumItems(call, exact_str_lit("empty"));
        return;
    }
    double sum = 0.0;
    for (size_t i = 0; i < rows.len; i++) {
        sum += ItemRow_id(ItemRows_get(rows, i));
    }
    exact_str first = ItemRow_label(ItemRows_get(rows, 0));
    exact_str last = ItemRow_label(ItemRows_get(rows, rows.len - 1u));
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_fmt_u64(&out, (uint64_t)rows.len);
    exact_buf_push(&out, ':');
    exact_buf_fmt_i64(&out, (int64_t)sum);
    exact_buf_push(&out, ':');
    exact_buf_append(&out, first.data, first.len);
    exact_buf_push(&out, ':');
    exact_buf_append(&out, last.data, last.len);
    exact_answer_sumItems(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

EXACT_EXPORT(App, makeItems, echoItems, sumItems);
