#include "exact_types.h"

typedef struct {
    int unused;
} App;

static void hello(App *app, exact_call *call) {
    (void)app;
    exact_answer_hello(call, exact_str_lit("hello from app.c"));
}

EXACT_EXPORT(App, hello);
