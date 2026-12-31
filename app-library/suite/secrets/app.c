/* Typed C11 suite program for `secrets` (LLP 1279 step 5). */
#include "exact_types.h"

typedef struct { int unused; } SecretsApp;

typedef struct {
    int step;
    uint8_t pub1[65], pub2[65], shared1[32];
    size_t pub1_len, pub2_len, shared1_len;
} SecretCtx;

static void free_ctx(void *ud) { free(ud); }

static size_t fmt_u64(uint64_t u, char *buf) {
    char tmp[24];
    size_t k = 0, out = 0;
    do { tmp[k++] = (char)('0' + (u % 10u)); u /= 10u; } while (u);
    while (k) buf[out++] = tmp[--k];
    return out;
}

static void on_secret(exact_call *call, const exact_svc_reply *rep, void *ud) {
    SecretCtx *ctx = (SecretCtx *)ud;
    if (ctx->step == 4) {
        bool denied = !rep->ok && exact_str_eq_cstr(rep->code, "E_DENIED");
        free(ctx);
        exact_answer_secretOp(call, exact_str_from_cstr(denied ? "denied" : "unexpected"));
        return;
    }
    if (!rep->ok) {
        free(ctx);
        exact_fail_str(call, rep->code, rep->message);
        return;
    }
    if (ctx->step == 1) {
        bool found = rep->meta.length >= 2u
            && rep->meta.data[0] == EXACT_BOOL && rep->meta.data[1] != 0;
        free(ctx);
        if (found) {
            exact_str s = { (const char *)rep->data.data, rep->data.length };
            exact_answer_secretOp(call, s);
        } else {
            exact_answer_secretOp(call, exact_str_lit("missing"));
        }
    } else if (ctx->step == 2) {
        ctx->step = 3;
        exact_secret_send(call, EXACT_SECRET_READ, "token", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 3) {
        char out[40];
        memcpy(out, "big:", 4);
        size_t n = fmt_u64(rep->data.length, out + 4);
        free(ctx);
        exact_str s = { out, 4u + n };
        exact_answer_secretOp(call, s);
    } else if (ctx->step == 5) {
        free(ctx);
        exact_answer_secretOp(call, exact_str_lit("saved"));
    } else if (ctx->step == 6) {
        free(ctx);
        exact_answer_secretOp(call, exact_str_lit("deleted"));
    } else if (ctx->step == 10) {
        ctx->pub1_len = rep->data.length <= 65u ? rep->data.length : 0u;
        if (ctx->pub1_len) memcpy(ctx->pub1, rep->data.data, ctx->pub1_len);
        ctx->step = 11;
        exact_secret_send(call, EXACT_SECRET_KEY_MAKE, "hw_peer", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 11) {
        ctx->pub2_len = rep->data.length <= 65u ? rep->data.length : 0u;
        if (ctx->pub2_len) memcpy(ctx->pub2, rep->data.data, ctx->pub2_len);
        ctx->step = 12;
        exact_secret_send(call, EXACT_SECRET_KEY_SIGN, "hw_key",
            (const uint8_t *)"challenge", 9u, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 12) {
        ctx->step = 13;
        exact_secret_send(call, EXACT_SECRET_KEY_AGREE, "hw_key",
            ctx->pub2, ctx->pub2_len, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 13) {
        ctx->shared1_len = rep->data.length <= 32u ? rep->data.length : 0u;
        if (ctx->shared1_len) memcpy(ctx->shared1, rep->data.data, ctx->shared1_len);
        ctx->step = 14;
        exact_secret_send(call, EXACT_SECRET_KEY_AGREE, "hw_peer",
            ctx->pub1, ctx->pub1_len, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 14) {
        bool match = ctx->pub1_len == 65u && ctx->shared1_len == 32u
            && rep->data.length == 32u && memcmp(ctx->shared1, rep->data.data, 32u) == 0;
        ctx->step = match ? 15 : 99;
        exact_secret_send(call, EXACT_SECRET_KEY_DELETE, "hw_key", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 15) {
        ctx->step = 16;
        exact_secret_send(call, EXACT_SECRET_KEY_PUBLIC, "hw_key", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (ctx->step == 16) {
        bool gone = rep->meta.length >= 1u && rep->meta.data[0] == EXACT_NONE;
        free(ctx);
        exact_answer_secretOp(call, exact_str_from_cstr(gone ? "keys-ok" : "keys-bad"));
    } else {
        free(ctx);
        exact_answer_secretOp(call, exact_str_lit("keys-bad"));
    }
}

static void secretOp(SecretsApp *app, exact_call *call, exact_str op) {
    (void)app;
    SecretCtx *ctx = (SecretCtx *)calloc(1, sizeof(SecretCtx));
    if (!ctx) abort();
    if (exact_str_eq_cstr(op, "read")) {
        ctx->step = 1;
        exact_secret_send(call, EXACT_SECRET_READ, "token", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "big")) {
        ctx->step = 2;
        size_t blen = 72u * 1024u;
        uint8_t *big = (uint8_t *)malloc(blen);
        if (!big) abort();
        memset(big, 'K', blen);
        exact_secret_send(call, EXACT_SECRET_WRITE, "token", big, blen, NULL, 0, on_secret, free_ctx, ctx);
        free(big);
    } else if (exact_str_eq_cstr(op, "denied")) {
        ctx->step = 4;
        exact_secret_send(call, EXACT_SECRET_READ, "ungranted", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "save")) {
        ctx->step = 5;
        exact_secret_send(call, EXACT_SECRET_WRITE, "token",
            (const uint8_t *)"after-reload", 12u, NULL, 0, on_secret, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "delete")) {
        ctx->step = 6;
        exact_secret_send(call, EXACT_SECRET_DELETE, "token", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else if (exact_str_eq_cstr(op, "keys")) {
        ctx->step = 10;
        exact_secret_send(call, EXACT_SECRET_KEY_MAKE, "hw_key", NULL, 0, NULL, 0, on_secret, free_ctx, ctx);
    } else {
        free(ctx);
        exact_fail_str(call, exact_str_lit("E_UNKNOWN"), op);
    }
}

EXACT_EXPORT(SecretsApp, secretOp);
