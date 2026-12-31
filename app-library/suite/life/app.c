/* Typed C11 suite program for `life` (LLP 1279 step 5). */
#include "exact_types.h"

typedef struct { int unused; } LifeApp;

static void lifeStatus(LifeApp *app, exact_call *call) {
    (void)app;
    const char *txt = exact_life_state(exact_call_runtime(call)) == EXACT_LIFE_BACKGROUND
        ? "background"
        : "foreground";
    exact_answer_lifeStatus(call, exact_str_from_cstr(txt));
}

static void on_bg_task(exact_call *call, const exact_svc_reply *rep, void *ud) {
    (void)ud;
    if (rep->ok && rep->task_id > 0) {
        exact_life_end_task(exact_call_runtime(call), rep->task_id);
        exact_answer_probeBgTask(call, exact_str_lit("life-ok"));
    } else if (!rep->ok && exact_str_eq_cstr(rep->code, "E_UNSUPPORTED")) {
        exact_answer_probeBgTask(call, exact_str_lit("life-ok"));
    } else {
        exact_fail_str(call, rep->code, rep->message);
    }
}

static void probeBgTask(LifeApp *app, exact_call *call) {
    (void)app;
    exact_life_begin_task(call, "flush", on_bg_task, NULL, NULL);
}

EXACT_EXPORT(LifeApp, lifeStatus, probeBgTask);
