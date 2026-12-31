/* Typed C11 suite program for `files` (LLP 1279 step 5). */
#include "exact_types.h"

typedef struct { int unused; } FilesApp;
typedef struct { int op; } FileCtx;

static void free_ctx(void *ud) { free(ud); }

static void on_file(exact_call *call, const exact_svc_reply *rep, void *ud) {
    FileCtx *ctx = (FileCtx *)ud;
    int op = ctx->op;
    free(ctx);
    if (!rep->ok) {
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    if (op == 1) {
        exact_answer_fileOp(call, exact_str_lit("wrote"));
    } else if (op == 2) {
        bool found = rep->meta.length >= 2u
            && rep->meta.data[0] == EXACT_BOOL && rep->meta.data[1] != 0;
        if (!found || !rep->has_data) {
            exact_answer_fileOp(call, exact_str_lit("missing"));
        } else {
            exact_str s = { (const char *)rep->data.data, rep->data.length };
            exact_answer_fileOp(call, s);
        }
    } else if (op == 3) {
        exact_val_r r = { rep->meta.data, rep->meta.length, 0 };
        uint32_t n = 0;
        exact_str first = { "", 0 };
        if (exact_val_r_list(&r, &n) && n > 0) {
            (void)exact_val_r_str(&r, &first);
        }
        exact_answer_fileOp(call, first);
    } else {
        exact_answer_fileOp(call, exact_str_lit("removed"));
    }
}

static void fileOp(FilesApp *app, exact_call *call, exact_str op) {
    (void)app;
    FileCtx *ctx = (FileCtx *)calloc(1, sizeof(FileCtx));
    if (!ctx) abort();
    if (exact_str_eq_cstr(op, "write")) {
        ctx->op = 1;
        exact_file_send(call, EXACT_FILE_PRIVATE_WRITE, "notes/hello.txt",
            (const uint8_t *)"from-files", 10u, NULL, 0, on_file, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "read")) {
        ctx->op = 2;
        exact_file_send(call, EXACT_FILE_PRIVATE_READ, "notes/hello.txt",
            NULL, 0, NULL, 0, on_file, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "list")) {
        ctx->op = 3;
        exact_file_send(call, EXACT_FILE_PRIVATE_LIST, "notes",
            NULL, 0, NULL, 0, on_file, free_ctx, ctx);
    } else {
        ctx->op = 4;
        exact_file_send(call, EXACT_FILE_PRIVATE_REMOVE, "notes/hello.txt",
            NULL, 0, NULL, 0, on_file, free_ctx, ctx);
    }
}

EXACT_EXPORT(FilesApp, fileOp);
