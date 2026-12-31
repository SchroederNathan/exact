/* Typed C11 suite program for `collections` (LLP 1279 D2, D6). */
#include "exact_types.h"

typedef struct {
    int unused;
} CollectionsApp;

static void normalize(CollectionsApp *app, exact_call *call, exact_str draft) {
    (void)app;
    exact_str clean = exact_str_trim(draft);
    if (exact_str_eq_cstr(clean, "bad")) {
        exact_fail(call, "E_REFUSED", "bad note");
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "note:");
    exact_buf_append(&out, clean.data, clean.len);
    exact_answer_normalize(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void summarize(CollectionsApp *app, exact_call *call, exact_str chosen) {
    (void)app;
    if (chosen.len == 0) {
        exact_answer_summarize(call, exact_str_lit("none"));
        return;
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_cstr(&out, "picked:");
    exact_buf_append(&out, chosen.data, chosen.len);
    exact_answer_summarize(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

static void tagNote(CollectionsApp *app, exact_call *call, Note note) {
    (void)app;
    exact_buf title;
    exact_buf_init(&title);
    exact_buf_append(&title, note.title.data, note.title.len);
    exact_buf_cstr(&title, "-ok");
    Note updated = { .id = note.id, .title = exact_buf_as_str(&title) };
    exact_answer_tagNote(call, updated);
    exact_buf_free(&title);
}

EXACT_EXPORT(CollectionsApp, normalize, summarize, tagNote);
