//! Generates `exact_laser_bridge.c` linking `app.lsr` with Exact's C11 ABI
//! (`exact_laser_bridge.h`) and shared schema JSON tables (LLP 1279 D1, D4, D6).

use super::{lsr_ident, lsr_str_lit};
use crate::direct::ExportDecl;
use crate::direct_laser::LaserHooks;
use crate::ir::{AppIr, DirectFnIr, DirectParamIr, DirectReturnIr};
use std::fmt::Write as _;

pub(super) fn render_bridge_c(
    ir: &AppIr,
    export: &ExportDecl,
    hooks: LaserHooks,
    schema_c: &str,
) -> String {
    let has_sources = !export.sources.is_empty();
    let mut out = String::from(
        "/* Generated Exact C bridge for app.lsr (LLP 1279 D1, D4, D6). Do not edit. */\n\
         #include \"exact_laser_bridge.h\"\n\n",
    );
    out.push_str(schema_c);
    out.push_str(
        "static const exact_sch_table *exact_lsr_schema_ptr_(void) { return &exact_lsr_schema_; }\n\n\
         #include \"laser_out.c\"\n\n",
    );

    if has_sources {
        out.push_str(
            "typedef struct exact_lsr_state_ {\n\
             \x20   T_ExactAppBox box;\n\
             \x20   exact_lsr_scope_ scope;\n\
             \x20   uint64_t *turn_inputs;\n\
             \x20   size_t turn_inputs_len;\n\
             \x20   size_t turn_inputs_cap;\n\
             } exact_lsr_state_;\n\n\
             static void exact_lsr_release_inputs_from_(exact_lsr_state_ *st, size_t from) {\n\
             \x20   if (!st) return;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   exact_lsr_active_scope_ = &st->scope;\n\
             \x20   for (size_t i = from; i < st->turn_inputs_len; i++) {\n\
             \x20       exact_lsr_table_release(st->turn_inputs[i]);\n\
             \x20   }\n\
             \x20   st->turn_inputs_len = from;\n\
             \x20   exact_lsr_active_scope_ = prev;\n\
             }\n\n\
             static void exact_lsr_dispatch_http_(\n\
             \x20   void *app_state, uint64_t call_h, uint64_t tag, uint64_t ctx,\n\
             \x20   uint64_t rep_h, uint32_t status, bool ok\n\
             ) {\n\
             \x20   exact_lsr_state_ *st = (exact_lsr_state_ *)app_state;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   if (st) exact_lsr_active_scope_ = &st->scope;\n\
             \x20   DOOR(exact_laser_http)(&st->box, call_h, tag, ctx, rep_h, status, ok);\n\
             \x20   exact_lsr_active_scope_ = prev;\n\
             }\n\
             static void exact_lsr_dispatch_drop_(void *app_state, uint64_t tag, uint64_t ctx) {\n\
             \x20   exact_lsr_state_ *st = (exact_lsr_state_ *)app_state;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   if (st) exact_lsr_active_scope_ = &st->scope;\n\
             \x20   DOOR(exact_laser_drop)(&st->box, tag, ctx);\n\
             \x20   exact_lsr_active_scope_ = prev;\n\
             }\n\n\
             static void exact_lsr_app_open_(void *app, exact_runtime *rt) {\n\
             \x20   (void)rt;\n\
             \x20   exact_lsr_state_ *st = (exact_lsr_state_ *)app;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   exact_lsr_active_scope_ = &st->scope;\n",
        );
        if hooks.has_app_init {
            out.push_str("    DOOR(exact_laser_init)(&st->box);\n");
        } else {
            out.push_str("    (void)st;\n");
        }
        out.push_str(
            "    exact_lsr_active_scope_ = prev;\n\
             }\n\
             static void exact_lsr_app_close_(void *app) {\n\
             \x20   exact_lsr_state_ *st = (exact_lsr_state_ *)app;\n\
             \x20   if (!st) return;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   exact_lsr_active_scope_ = &st->scope;\n\
             \x20   end_ExactAppBox(&st->box);\n\
             \x20   exact_lsr_release_inputs_from_(st, 0u);\n\
             \x20   free(st->turn_inputs);\n\
             \x20   st->turn_inputs = NULL;\n\
             \x20   st->turn_inputs_cap = 0u;\n\
             \x20   exact_lsr_scope_destroy_(&st->scope);\n\
             \x20   exact_lsr_active_scope_ = prev;\n\
             }\n\n\
             static bool exact_lsr_dispatch_(\n\
             \x20   void *app, exact_call *call, exact_str source,\n\
             \x20   exact_val_r *args, const exact_view *views, size_t view_count\n\
             ) {\n\
             \x20   exact_lsr_state_ *st = (exact_lsr_state_ *)app;\n\
             \x20   exact_lsr_scope_ *prev = exact_lsr_active_scope_;\n\
             \x20   exact_lsr_active_scope_ = &st->scope;\n\
             \x20   exact_runtime *rt = exact_call_runtime(call);\n\
             \x20   size_t saved = st->turn_inputs_len;\n\
             \x20   uint64_t *vhandles = view_count\n\
             \x20       ? (uint64_t *)exact_arena_alloc(rt, view_count * sizeof(uint64_t))\n\
             \x20       : NULL;\n\
             \x20   if (view_count > 0 && st->turn_inputs_len + view_count > st->turn_inputs_cap) {\n\
             \x20       size_t next = st->turn_inputs_cap ? st->turn_inputs_cap * 2u : 4u;\n\
             \x20       while (next < st->turn_inputs_len + view_count) next *= 2u;\n\
             \x20       st->turn_inputs = (uint64_t *)realloc(st->turn_inputs, next * sizeof(uint64_t));\n\
             \x20       if (!st->turn_inputs) abort();\n\
             \x20       st->turn_inputs_cap = next;\n\
             \x20   }\n\
             \x20   exact_bytes none = { NULL, 0u };\n\
             \x20   for (size_t i = 0; i < view_count; i++) {\n\
             \x20       uint64_t h = exact_lsr_scope_alloc_table_(\n\
             \x20           &st->scope, exact_table_ref_from_view_(rt, views[i]), none);\n\
             \x20       vhandles[i] = h;\n\
             \x20       st->turn_inputs[st->turn_inputs_len++] = h;\n\
             \x20   }\n\
             \x20   bool handled = DOOR(exact_laser_dispatch)(\n\
             \x20       &st->box,\n\
             \x20       (uint64_t)(uintptr_t)call,\n\
             \x20       (const uint8_t *)source.data, source.len,\n\
             \x20       args->data, args->len,\n\
             \x20       vhandles, view_count\n\
             \x20   );\n\
             \x20   exact_lsr_release_inputs_from_(st, saved);\n\
             \x20   exact_lsr_active_scope_ = prev;\n\
             \x20   return handled;\n\
             }\n\n",
        );
    } else {
        out.push_str(
            "static void exact_lsr_dispatch_http_(\n\
             \x20   void *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint32_t f, bool g\n\
             ) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; }\n\
             static void exact_lsr_dispatch_drop_(void *a, uint64_t b, uint64_t c) {\n\
             \x20   (void)a; (void)b; (void)c;\n\
             }\n\n",
        );
    }

    // Direct function C wrappers with native setjmp trap containment and automatic scope cleanup.
    for f in &ir.direct_functions {
        emit_bridge_direct_c(&mut out, f);
    }

    // Runtime open / turn (with native trap containment) / release / close.
    let hooks_init = if has_sources {
        "{ sizeof(exact_lsr_state_), exact_lsr_app_open_, exact_lsr_app_close_, exact_lsr_dispatch_ }"
    } else {
        "{ 0u, NULL, NULL, NULL }"
    };
    let scope_bind = if has_sources {
        "    exact_runtime *rt_ = (exact_runtime *)raw;\n\
         \x20   exact_lsr_state_ *st_ = (rt_ && rt_->app) ? (exact_lsr_state_ *)rt_->app : NULL;\n\
         \x20   exact_lsr_scope_ *prev_sc_ = exact_lsr_active_scope_;\n\
         \x20   if (st_) exact_lsr_active_scope_ = &st_->scope;\n"
    } else {
        "    exact_lsr_scope_ *prev_sc_ = exact_lsr_active_scope_;\n"
    };
    let trap_cleanup = if has_sources {
        "        st_ = (rt_ && rt_->app) ? (exact_lsr_state_ *)rt_->app : NULL;\n\
         \x20       exact_lsr_release_inputs_from_(st_, 0u);\n"
    } else {
        ""
    };
    let _ = writeln!(
        out,
        "static void *exact_lsr_open_(const exact_host *host) {{\n\
         \x20   exact_hooks_ h = {hooks_init};\n\
         \x20   return exact_rt_open_(host, h);\n\
         }}\n\
         static int32_t exact_lsr_turn_(void *raw, const exact_batch *ev, exact_batch *w) {{\n\
         {scope_bind}\
         #ifndef __wasm__\n\
         \x20   EXACT_LSR_JMPBUF_ jb;\n\
         \x20   EXACT_LSR_JMPBUF_ *prev = exact_lsr_jmp_;\n\
         \x20   exact_lsr_jmp_ = &jb;\n\
         \x20   exact_lsr_trapped_ = false;\n\
         \x20   if (EXACT_LSR_SETJMP_(jb) != 0) {{\n\
         {trap_cleanup}\
         \x20       exact_lsr_active_scope_ = prev_sc_;\n\
         \x20       exact_lsr_jmp_ = prev;\n\
         \x20       return 2;\n\
         \x20   }}\n\
         \x20   int32_t rc = exact_rt_turn_(raw, ev, w);\n\
         \x20   exact_lsr_active_scope_ = prev_sc_;\n\
         \x20   exact_lsr_jmp_ = prev;\n\
         \x20   return exact_lsr_trapped_ ? 2 : rc;\n\
         #else\n\
         \x20   int32_t rc = exact_rt_turn_(raw, ev, w);\n\
         \x20   exact_lsr_active_scope_ = prev_sc_;\n\
         \x20   return rc;\n\
         #endif\n\
         }}\n\
         static void exact_lsr_release_(void *raw) {{ exact_rt_release_(raw); }}\n\
         static void exact_lsr_close_(void *raw) {{\n\
         {scope_bind}\
         \x20   exact_rt_close_(raw);\n\
         \x20   exact_lsr_active_scope_ = prev_sc_;\n\
         }}\n"
    );

    // Export tables + `exact_library_laser` / wasm exports.
    let n_src = export.sources.len();
    out.push_str("static const char *const exact_lsr_sources_[] = { ");
    for (i, s) in export.sources.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&lsr_str_lit(s));
    }
    if n_src == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n");

    let n_dir = ir.direct_functions.len();
    out.push_str("static const char *const exact_lsr_fn_names_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&lsr_str_lit(&f.name));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n");

    out.push_str("static const char *const exact_lsr_fn_digests_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&lsr_str_lit(&f.digest));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n");

    out.push_str("static const exact_direct_fn exact_lsr_fn_ptrs_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "exact_lsr_c_direct_{}", lsr_ident(&f.name));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n\n");

    let _ = writeln!(
        out,
        "EXACT_EMIT_LIBRARY_NAMED_(\n\
         \x20   exact_library_laser,\n\
         \x20   exact_lsr_open_, exact_lsr_turn_, exact_lsr_release_, exact_lsr_close_,\n\
         \x20   exact_lsr_sources_, {n_src}u,\n\
         \x20   exact_lsr_fn_names_, exact_lsr_fn_digests_, exact_lsr_fn_ptrs_, {n_dir}u\n\
         );\n"
    );

    out
}

fn emit_bridge_direct_c(out: &mut String, f: &DirectFnIr) {
    let fname = lsr_ident(&f.name);
    let ret_table = match &f.ret {
        DirectReturnIr::Table {
            schema_id,
            stride,
            has_null_mask,
            ..
        } => Some((*schema_id, *stride, *has_null_mask)),
        _ => None,
    };
    let out_size: usize = match &f.ret {
        DirectReturnIr::Number => 8,
        DirectReturnIr::Bool => 1,
        DirectReturnIr::Record { layout, .. } => layout.size,
        DirectReturnIr::Table { .. } => 8,
    };
    let _ = writeln!(
        out,
        "#ifdef __wasm__\n\
         __attribute__((export_name(\"exact_function_{}\")))\n\
         #endif\n\
         int32_t exact_lsr_c_direct_{fname}(const exact_direct_arg *args, void *out) {{\n\
         \x20   if (!out) return EXACT_ERR_INVALID;",
        f.name
    );
    if f.params.is_empty() {
        out.push_str("    (void)args;\n");
    } else {
        out.push_str("    if (!args) return EXACT_ERR_INVALID;\n");
    }
    out.push_str(
        "    exact_lsr_scope_ direct_scope_;\n\
         \x20   memset(&direct_scope_, 0, sizeof(direct_scope_));\n\
         \x20   exact_lsr_scope_ *prev_sc_ = exact_lsr_active_scope_;\n\
         \x20   exact_lsr_active_scope_ = &direct_scope_;\n",
    );

    let mut call_args = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        match p {
            DirectParamIr::Number => {
                let _ = writeln!(
                    out,
                    "    double a{i} = args[{i}].number;\n\
                     \x20   if (!exact_is_finite_(a{i})) {{ exact_lsr_scope_destroy_(&direct_scope_); exact_lsr_active_scope_ = prev_sc_; return EXACT_ERR_INVALID; }}"
                );
                call_args.push(format!("a{i}"));
            }
            DirectParamIr::Bool => {
                let _ = writeln!(out, "    bool a{i} = args[{i}].boolean != 0;");
                call_args.push(format!("a{i}"));
            }
            DirectParamIr::String => {
                let _ = writeln!(
                    out,
                    "    exact_bytes b{i} = args[{i}].bytes;\n\
                     \x20   if ((b{i}.length > 0 && !b{i}.data) || !exact_utf8_valid_(b{i}.data, b{i}.length)) {{\n\
                     \x20       exact_lsr_scope_destroy_(&direct_scope_); exact_lsr_active_scope_ = prev_sc_; return EXACT_ERR_UTF8;\n\
                     \x20   }}"
                );
                call_args.push(format!("b{i}.data"));
                call_args.push(format!("b{i}.length"));
            }
            DirectParamIr::Table {
                schema_id,
                stride,
                has_null_mask,
                owned,
                ..
            } => {
                let mask = if *has_null_mask { "true" } else { "false" };
                if *owned {
                    let _ = writeln!(
                        out,
                        "    exact_slab_buf_ *buf{i} = exact_slab_buf_from_direct_(&args[{i}].view, {schema_id:#018x}ULL, {stride}u, {mask});\n\
                         \x20   if (!buf{i}) {{ exact_lsr_scope_destroy_(&direct_scope_); exact_lsr_active_scope_ = prev_sc_; return EXACT_ERR_TABLE; }}\n\
                         \x20   exact_bytes none{i} = {{ NULL, 0u }};\n\
                         \x20   uint64_t h{i} = exact_lsr_scope_alloc_table_(&direct_scope_, exact_table_ref_from_owned_(buf{i}), none{i});"
                    );
                    call_args.push(format!("h{i}"));
                } else {
                    let _ = writeln!(
                        out,
                        "    exact_table_ref_ empty_ref{i} = {{ NULL, NULL }};\n\
                         \x20   uint64_t h{i} = exact_lsr_scope_alloc_table_(&direct_scope_, empty_ref{i}, args[{i}].view.bytes);\n\
                         \x20   uint32_t n{i} = exact_lsr_table_open(h{i}, {schema_id:#018x}ULL, {stride}u, {mask});\n\
                         \x20   if (n{i} == 0xffffffffu) {{ exact_lsr_scope_destroy_(&direct_scope_); exact_lsr_active_scope_ = prev_sc_; return EXACT_ERR_TABLE; }}"
                    );
                    call_args.push(format!("h{i}"));
                    call_args.push(format!("n{i}"));
                }
            }
        }
    }
    if ret_table.is_some() {
        out.push_str("    uint8_t handle_buf_[8] = {0};\n");
        call_args.push("handle_buf_".into());
        call_args.push("8u".into());
    } else {
        call_args.push("(uint8_t *)out".into());
        call_args.push(format!("{out_size}u"));
    }

    let post_ret = if let Some((sid, stride, mask)) = ret_table {
        let mask_str = if mask { "true" } else { "false" };
        format!(
            "    if (rc == 0) {{\n\
             \x20       uint64_t ret_h_ = 0u;\n\
             \x20       memcpy(&ret_h_, handle_buf_, 8u);\n\
             \x20       rc = exact_lsr_table_take_direct_view_(&direct_scope_, ret_h_, {sid:#018x}ULL, {stride}u, {mask_str}, (exact_view *)out);\n\
             \x20   }}\n"
        )
    } else {
        String::new()
    };

    let _ = writeln!(
        out,
        "#ifndef __wasm__\n\
         \x20   EXACT_LSR_JMPBUF_ jb;\n\
         \x20   EXACT_LSR_JMPBUF_ *prev = exact_lsr_jmp_;\n\
         \x20   exact_lsr_jmp_ = &jb;\n\
         \x20   exact_lsr_trapped_ = false;\n\
         \x20   if (EXACT_LSR_SETJMP_(jb) != 0) {{\n\
         \x20       exact_lsr_scope_destroy_(&direct_scope_);\n\
         \x20       exact_lsr_active_scope_ = prev_sc_;\n\
         \x20       exact_lsr_jmp_ = prev;\n\
         \x20       return EXACT_ERR_PANIC;\n\
         \x20   }}\n\
         \x20   int32_t rc = DOOR(exact_laser_direct_{fname})({});\n\
         \x20   exact_lsr_jmp_ = prev;\n\
         \x20   if (exact_lsr_trapped_) rc = EXACT_ERR_PANIC;\n\
         #else\n\
         \x20   int32_t rc = DOOR(exact_laser_direct_{fname})({});\n\
         #endif\n\
         {post_ret}\
         \x20   exact_lsr_scope_destroy_(&direct_scope_);\n\
         \x20   exact_lsr_active_scope_ = prev_sc_;\n\
         \x20   return rc;\n\
         }}\n",
        call_args.join(", "),
        call_args.join(", ")
    );
}
