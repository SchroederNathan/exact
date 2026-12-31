#include "exact_app.h"
#include "exact_types.h"

#define ONE_MIB (1024u * 1024u)

typedef struct {
    int unused;
} App;

static void makeLarge(App *app, exact_call *call, double count) {
    (void)app;
    size_t n = (size_t)count;
    ChunkBuilder b;
    ChunkBuilder_init(&b, n);
    char *body = (char *)malloc(ONE_MIB);
    if (!body) {
        ChunkBuilder_free(&b);
        exact_fail(call, "E_MEMORY", "out of memory");
        return;
    }
    for (size_t i = 0; i < n; i++) {
        memset(body, (int)('A' + (i % 26u)), ONE_MIB);
        Chunk row = { (double)i, { body, ONE_MIB } };
        if (!ChunkBuilder_push(&b, &row)) {
            free(body);
            ChunkBuilder_free(&b);
            exact_fail(call, "E_TABLE", "failed to push chunk");
            return;
        }
    }
    free(body);
    ChunkTable t = ChunkBuilder_finish(&b);
    exact_answer_makeLarge(call, t);
    ChunkTable_release(&t);
}

static void measureLarge(App *app, exact_call *call, ChunkTable chunks) {
    (void)app;
    ChunkRows rows = ChunkTable_rows(chunks);
    int64_t id_sum = 0;
    uint64_t total_bytes = 0;
    for (size_t i = 0; i < rows.len; i++) {
        ChunkRow row = ChunkRows_get(rows, i);
        id_sum += (int64_t)ChunkRow_id(row);
        exact_str body = ChunkRow_body(row);
        total_bytes += (uint64_t)body.len;
        char want = (char)('A' + (i % 26u));
        if (body.len == 0 || body.data[0] != want || body.data[body.len - 1u] != want) {
            exact_answer_measureLarge(call, exact_str_lit("bad"));
            return;
        }
    }
    exact_buf out;
    exact_buf_init(&out);
    exact_buf_fmt_i64(&out, id_sum);
    exact_buf_push(&out, ':');
    exact_buf_fmt_u64(&out, total_bytes);
    exact_buf_cstr(&out, ":ok");
    exact_answer_measureLarge(call, exact_buf_as_str(&out));
    exact_buf_free(&out);
}

EXACT_EXPORT(App, makeLarge, measureLarge);
