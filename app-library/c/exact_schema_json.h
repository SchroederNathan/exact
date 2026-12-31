/* Schema-driven strict RFC 8259 JSON <-> Plan Value converter over `exact_json.h` and
 * `exact_slab.h` (LLP 1279 D1, D4, D6). Shared by compiled app-code bridges (Laser S, Blood)
 * so every language enforces identical RFC 8259 rules, Contract defaults, and RFC 6901 error
 * paths natively and on freestanding wasm32 with zero global mutable state. */
#ifndef EXACT_SCHEMA_JSON_H
#define EXACT_SCHEMA_JSON_H

#include "exact_json.h"
#include "exact_slab.h"

typedef enum {
    EXACT_SCH_NUM = 0,
    EXACT_SCH_BOOL = 1,
    EXACT_SCH_STR = 2,
    EXACT_SCH_UNIT = 3,
    EXACT_SCH_OPT = 4,
    EXACT_SCH_LIST = 5,
    EXACT_SCH_STR_ENUM = 6,
    EXACT_SCH_RECORD = 7,
    EXACT_SCH_TAGGED = 8
} exact_sch_kind;

typedef struct {
    exact_sch_kind kind;
    uint32_t sub;
} exact_sch_type;

typedef struct {
    const char *name;
    uint32_t type_idx;
    const uint8_t *default_pv;
    uint32_t default_pv_len;
} exact_sch_field;

typedef struct {
    const exact_sch_field *fields;
    uint32_t field_count;
} exact_sch_record;

typedef struct {
    const char *const *values;
    uint32_t value_count;
} exact_sch_str_enum;

typedef struct {
    const char *name;
    uint32_t type_idx;
    uint32_t plan_index;
} exact_sch_vfield;

typedef struct {
    const char *name;
    const exact_sch_vfield *fields;
    uint32_t field_count;
} exact_sch_variant;

typedef struct {
    const exact_sch_variant *variants;
    uint32_t variant_count;
    uint32_t plan_slot_count;
} exact_sch_tagged;

typedef struct {
    const exact_sch_type *types;
    uint32_t type_count;
    const exact_sch_record *records;
    uint32_t record_count;
    const exact_sch_str_enum *str_enums;
    uint32_t str_enum_count;
    const exact_sch_tagged *tagged;
    uint32_t tagged_count;
} exact_sch_table;

static inline bool exact_sch_buf_eq_cstr_(const exact_buf *b, const char *s) {
    size_t n = strlen(s);
    return b->len == n && (n == 0 || memcmp(b->data, s, n) == 0);
}

static inline bool exact_sch_dec_node_(
    const exact_sch_table *t, uint32_t tid,
    exact_json_r *r, exact_json_path *path, exact_json_err *err, exact_buf *out
);

static inline bool exact_sch_dec_record_(
    const exact_sch_table *t, const exact_sch_record *rec,
    exact_json_r *r, exact_json_path *path, exact_json_err *err, exact_buf *out
) {
    if (!exact_json_r_open(r, '{', "expected object", path, err)) return false;
    uint32_t n = rec->field_count;
    bool *seen = n ? (bool *)calloc(n, sizeof(bool)) : NULL;
    exact_buf *vals = n ? (exact_buf *)calloc(n, sizeof(exact_buf)) : NULL;
    if (n && (!seen || !vals)) {
        free(seen);
        free(vals);
        exact_json_set_err(err, path, "out of memory");
        return false;
    }

    bool ok = true;
    if (!exact_json_r_take(r, '}')) {
        for (;;) {
            exact_buf k;
            exact_buf_init(&k);
            if (!exact_json_r_string_buf(r, &k, path, err)) { exact_buf_free(&k); ok = false; break; }
            if (!exact_json_r_expect(r, ':', path, err)) { exact_buf_free(&k); ok = false; break; }
            int32_t match = -1;
            for (uint32_t i = 0; i < n; i++) {
                if (exact_sch_buf_eq_cstr_(&k, rec->fields[i].name)) { match = (int32_t)i; break; }
            }
            if (match >= 0) {
                uint32_t fi = (uint32_t)match;
                const char *fn = rec->fields[fi].name;
                exact_buf_free(&k);
                if (seen[fi]) {
                    exact_json_path_push_key(path, fn, strlen(fn));
                    exact_json_set_err(err, path, "duplicate field");
                    exact_json_path_pop(path);
                    ok = false;
                    break;
                }
                seen[fi] = true;
                exact_json_path_push_key(path, fn, strlen(fn));
                exact_buf_init(&vals[fi]);
                ok = exact_sch_dec_node_(t, rec->fields[fi].type_idx, r, path, err, &vals[fi]);
                exact_json_path_pop(path);
                if (!ok) break;
            } else {
                exact_buf_free(&k);
                if (!exact_json_r_skip(r, path, err)) { ok = false; break; }
            }
            if (exact_json_r_take(r, ',')) continue;
            if (exact_json_r_take(r, '}')) break;
            exact_json_set_err(err, path, "expected ',' or '}'");
            ok = false;
            break;
        }
    }
    exact_json_r_close(r);

    if (ok) {
        exact_val_w_record(out, n);
        for (uint32_t i = 0; i < n; i++) {
            if (seen[i]) {
                exact_buf_append(out, vals[i].data, vals[i].len);
            } else if (rec->fields[i].default_pv && rec->fields[i].default_pv_len > 0) {
                exact_buf_append(out, rec->fields[i].default_pv, rec->fields[i].default_pv_len);
            } else if (t->types[rec->fields[i].type_idx].kind == EXACT_SCH_OPT) {
                exact_val_w_none(out);
            } else {
                exact_json_missing_err(err, path, rec->fields[i].name);
                ok = false;
                break;
            }
        }
    }
    for (uint32_t i = 0; i < n; i++) {
        if (seen[i]) exact_buf_free(&vals[i]);
    }
    free(seen);
    free(vals);
    return ok;
}

static inline bool exact_sch_dec_tagged_(
    const exact_sch_table *t, const exact_sch_tagged *tg,
    exact_json_r *r, exact_json_path *path, exact_json_err *err, exact_buf *out
) {
    exact_buf tag;
    exact_buf_init(&tag);
    if (!exact_json_r_peek_tag(r, &tag, path, err)) { exact_buf_free(&tag); return false; }
    const exact_sch_variant *var = NULL;
    for (uint32_t i = 0; i < tg->variant_count; i++) {
        if (exact_sch_buf_eq_cstr_(&tag, tg->variants[i].name)) { var = &tg->variants[i]; break; }
    }
    exact_buf_free(&tag);
    if (!var) {
        exact_json_set_err(err, path, "unknown variant");
        return false;
    }

    if (!exact_json_r_open(r, '{', "expected object", path, err)) return false;
    uint32_t n = var->field_count;
    bool *seen = n ? (bool *)calloc(n, sizeof(bool)) : NULL;
    exact_buf *vals = n ? (exact_buf *)calloc(n, sizeof(exact_buf)) : NULL;
    if (n && (!seen || !vals)) {
        free(seen);
        free(vals);
        exact_json_set_err(err, path, "out of memory");
        return false;
    }

    bool seen_tag = false;
    bool ok = true;
    if (!exact_json_r_take(r, '}')) {
        for (;;) {
            exact_buf k;
            exact_buf_init(&k);
            if (!exact_json_r_string_buf(r, &k, path, err)) { exact_buf_free(&k); ok = false; break; }
            if (!exact_json_r_expect(r, ':', path, err)) { exact_buf_free(&k); ok = false; break; }
            if (exact_sch_buf_eq_cstr_(&k, "$")) {
                exact_buf_free(&k);
                if (seen_tag) {
                    exact_json_set_err(err, path, "duplicate '$' field");
                    ok = false;
                    break;
                }
                seen_tag = true;
                if (!exact_json_r_skip(r, path, err)) { ok = false; break; }
            } else {
                int32_t match = -1;
                for (uint32_t i = 0; i < n; i++) {
                    if (exact_sch_buf_eq_cstr_(&k, var->fields[i].name)) { match = (int32_t)i; break; }
                }
                if (match >= 0) {
                    uint32_t fi = (uint32_t)match;
                    const char *fn = var->fields[fi].name;
                    exact_buf_free(&k);
                    if (seen[fi]) {
                        exact_json_path_push_key(path, fn, strlen(fn));
                        exact_json_set_err(err, path, "duplicate field");
                        exact_json_path_pop(path);
                        ok = false;
                        break;
                    }
                    seen[fi] = true;
                    exact_json_path_push_key(path, fn, strlen(fn));
                    exact_buf_init(&vals[fi]);
                    ok = exact_sch_dec_node_(t, var->fields[fi].type_idx, r, path, err, &vals[fi]);
                    exact_json_path_pop(path);
                    if (!ok) break;
                } else {
                    exact_buf_free(&k);
                    if (!exact_json_r_skip(r, path, err)) { ok = false; break; }
                }
            }
            if (exact_json_r_take(r, ',')) continue;
            if (exact_json_r_take(r, '}')) break;
            exact_json_set_err(err, path, "expected ',' or '}'");
            ok = false;
            break;
        }
    }
    exact_json_r_close(r);

    if (ok) {
        exact_val_w_record(out, tg->plan_slot_count);
        exact_val_w_cstr(out, var->name);
        for (uint32_t slot = 1; slot < tg->plan_slot_count; slot++) {
            int32_t fi = -1;
            for (uint32_t i = 0; i < n; i++) {
                if (var->fields[i].plan_index == slot) { fi = (int32_t)i; break; }
            }
            if (fi < 0) {
                exact_val_w_none(out);
            } else if (seen[fi]) {
                exact_val_w_some(out);
                exact_buf_append(out, vals[fi].data, vals[fi].len);
            } else if (t->types[var->fields[fi].type_idx].kind == EXACT_SCH_OPT) {
                exact_val_w_some(out);
                exact_val_w_none(out);
            } else {
                exact_json_missing_err(err, path, var->fields[fi].name);
                ok = false;
                break;
            }
        }
    }
    for (uint32_t i = 0; i < n; i++) {
        if (seen[i]) exact_buf_free(&vals[i]);
    }
    free(seen);
    free(vals);
    return ok;
}

static inline bool exact_sch_dec_node_(
    const exact_sch_table *t, uint32_t tid,
    exact_json_r *r, exact_json_path *path, exact_json_err *err, exact_buf *out
) {
    if (tid >= t->type_count) {
        exact_json_set_err(err, path, "unknown type");
        return false;
    }
    exact_sch_type ty = t->types[tid];
    switch (ty.kind) {
        case EXACT_SCH_NUM: {
            double v = 0.0;
            if (!exact_json_r_f64(r, &v, path, err)) return false;
            exact_val_w_f64(out, v);
            return true;
        }
        case EXACT_SCH_BOOL: {
            bool v = false;
            if (!exact_json_r_bool(r, &v, path, err)) return false;
            exact_val_w_bool(out, v);
            return true;
        }
        case EXACT_SCH_STR: {
            exact_buf s;
            exact_buf_init(&s);
            if (!exact_json_r_string_buf(r, &s, path, err)) { exact_buf_free(&s); return false; }
            exact_str es = { (const char *)s.data, s.len };
            exact_val_w_str(out, es);
            exact_buf_free(&s);
            return true;
        }
        case EXACT_SCH_UNIT: {
            if (!exact_json_r_null(r, path, err)) return false;
            exact_val_w_unit(out);
            return true;
        }
        case EXACT_SCH_OPT: {
            if (exact_json_r_peek(r) == 'n') {
                if (!exact_json_r_null(r, path, err)) return false;
                exact_val_w_none(out);
                return true;
            }
            exact_val_w_some(out);
            return exact_sch_dec_node_(t, ty.sub, r, path, err, out);
        }
        case EXACT_SCH_LIST: {
            if (!exact_json_r_open(r, '[', "expected array", path, err)) return false;
            size_t header_pos = out->len;
            exact_val_w_list(out, 0u);
            uint32_t count = 0;
            if (!exact_json_r_take(r, ']')) {
                for (;;) {
                    exact_json_path_push_index(path, count);
                    bool ok = exact_sch_dec_node_(t, ty.sub, r, path, err, out);
                    exact_json_path_pop(path);
                    if (!ok) { exact_json_r_close(r); return false; }
                    count++;
                    if (exact_json_r_take(r, ',')) continue;
                    if (exact_json_r_take(r, ']')) break;
                    exact_json_set_err(err, path, "expected ',' or ']'");
                    exact_json_r_close(r);
                    return false;
                }
            }
            exact_json_r_close(r);
            memcpy(out->data + header_pos + 1u, &count, 4u);
            return true;
        }
        case EXACT_SCH_STR_ENUM: {
            exact_buf s;
            exact_buf_init(&s);
            if (!exact_json_r_string_buf(r, &s, path, err)) { exact_buf_free(&s); return false; }
            const exact_sch_str_enum *se = &t->str_enums[ty.sub];
            bool ok = false;
            for (uint32_t i = 0; i < se->value_count; i++) {
                if (exact_sch_buf_eq_cstr_(&s, se->values[i])) { ok = true; break; }
            }
            if (!ok) {
                exact_buf_free(&s);
                exact_json_set_err(err, path, "unknown enum value");
                return false;
            }
            exact_str es = { (const char *)s.data, s.len };
            exact_val_w_str(out, es);
            exact_buf_free(&s);
            return true;
        }
        case EXACT_SCH_RECORD:
            return exact_sch_dec_record_(t, &t->records[ty.sub], r, path, err, out);
        case EXACT_SCH_TAGGED:
            return exact_sch_dec_tagged_(t, &t->tagged[ty.sub], r, path, err, out);
    }
    exact_json_set_err(err, path, "invalid schema kind");
    return false;
}

static inline bool exact_schema_json_to_pv(
    const exact_sch_table *t, uint32_t type_idx,
    const uint8_t *json, size_t json_len,
    exact_buf *out_pv, exact_buf *out_err
) {
    exact_json_r r;
    exact_json_path path;
    exact_json_err err;
    exact_json_r_init(&r, json, json_len);
    exact_json_path_init(&path);
    err.message[0] = '\0';
    exact_buf_init(out_pv);
    bool ok = exact_sch_dec_node_(t, type_idx, &r, &path, &err, out_pv)
        && exact_json_r_end(&r, &path, &err);
    if (!ok) {
        exact_buf_free(out_pv);
        exact_buf_init(out_err);
        exact_buf_cstr(out_err, err.message[0] ? err.message : "invalid JSON");
    }
    return ok;
}

static inline bool exact_sch_enc_node_(
    const exact_sch_table *t, uint32_t tid, exact_val_r *vr, exact_buf *out, exact_json_err *err
) {
    if (tid >= t->type_count) return false;
    exact_sch_type ty = t->types[tid];
    switch (ty.kind) {
        case EXACT_SCH_NUM: {
            double v = 0.0;
            return exact_val_r_f64(vr, &v) && exact_json_write_f64(out, v, err);
        }
        case EXACT_SCH_BOOL: {
            bool v = false;
            if (!exact_val_r_bool(vr, &v)) return false;
            return exact_json_write_bool(out, v);
        }
        case EXACT_SCH_STR:
        case EXACT_SCH_STR_ENUM: {
            exact_str s;
            if (!exact_val_r_str(vr, &s)) return false;
            if (!exact_utf8_valid_((const uint8_t *)s.data, s.len)) return false;
            return exact_json_write_str(out, s.data, s.len);
        }
        case EXACT_SCH_UNIT: {
            if (!exact_val_r_unit(vr)) return false;
            return exact_json_write_null(out);
        }
        case EXACT_SCH_OPT: {
            bool some = false;
            if (!exact_val_r_opt_tag(vr, &some)) return false;
            if (!some) return exact_json_write_null(out);
            return exact_sch_enc_node_(t, ty.sub, vr, out, err);
        }
        case EXACT_SCH_LIST: {
            uint32_t n = 0;
            if (!exact_val_r_list(vr, &n)) return false;
            exact_buf_push(out, '[');
            for (uint32_t i = 0; i < n; i++) {
                if (i > 0) exact_buf_push(out, ',');
                if (!exact_sch_enc_node_(t, ty.sub, vr, out, err)) return false;
            }
            exact_buf_push(out, ']');
            return true;
        }
        case EXACT_SCH_RECORD: {
            const exact_sch_record *rec = &t->records[ty.sub];
            uint32_t n = 0;
            if (!exact_val_r_record(vr, &n) || n != rec->field_count) return false;
            exact_buf_push(out, '{');
            for (uint32_t i = 0; i < n; i++) {
                if (i > 0) exact_buf_push(out, ',');
                exact_json_write_str(out, rec->fields[i].name, strlen(rec->fields[i].name));
                exact_buf_push(out, ':');
                if (!exact_sch_enc_node_(t, rec->fields[i].type_idx, vr, out, err)) return false;
            }
            exact_buf_push(out, '}');
            return true;
        }
        case EXACT_SCH_TAGGED: {
            const exact_sch_tagged *tg = &t->tagged[ty.sub];
            uint32_t n = 0;
            exact_str tag;
            if (!exact_val_r_record(vr, &n) || n != tg->plan_slot_count || !exact_val_r_str(vr, &tag)) return false;
            const exact_sch_variant *var = NULL;
            for (uint32_t i = 0; i < tg->variant_count; i++) {
                if (exact_str_eq_cstr(tag, tg->variants[i].name)) { var = &tg->variants[i]; break; }
            }
            if (!var) return false;
            exact_buf_push(out, '{');
            exact_json_write_str(out, "$", 1u);
            exact_buf_push(out, ':');
            if (!exact_json_write_str(out, tag.data, tag.len)) return false;
            for (uint32_t slot = 1; slot < tg->plan_slot_count; slot++) {
                const exact_sch_vfield *vf = NULL;
                for (uint32_t i = 0; i < var->field_count; i++) {
                    if (var->fields[i].plan_index == slot) { vf = &var->fields[i]; break; }
                }
                if (!vf) {
                    if (!exact_val_r_skip(vr)) return false;
                } else {
                    bool some = false;
                    if (!exact_val_r_opt_tag(vr, &some) || !some) return false;
                    exact_buf_push(out, ',');
                    exact_json_write_str(out, vf->name, strlen(vf->name));
                    exact_buf_push(out, ':');
                    if (!exact_sch_enc_node_(t, vf->type_idx, vr, out, err)) return false;
                }
            }
            exact_buf_push(out, '}');
            return true;
        }
    }
    return false;
}

static inline bool exact_schema_pv_to_json(
    const exact_sch_table *t, uint32_t type_idx,
    const uint8_t *pv, size_t pv_len,
    exact_buf *out_json, exact_buf *out_err
) {
    exact_val_r vr = { pv, pv_len, 0u };
    exact_json_err err;
    err.message[0] = '\0';
    exact_buf_init(out_json);
    bool ok = exact_sch_enc_node_(t, type_idx, &vr, out_json, &err) && vr.pos == vr.len;
    if (!ok) {
        exact_buf_free(out_json);
        exact_buf_init(out_err);
        exact_buf_cstr(
            out_err,
            err.message[0] ? err.message : "invalid value for JSON encoding"
        );
    }
    return ok;
}

#endif
