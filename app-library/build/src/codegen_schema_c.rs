//! Shared C schema table emitter for `exact_schema_json.h` from [`AppIr`] (LLP 1279 D1, D4, D6).
//! Used by both Laser S (`codegen_laser.rs`) and Blood (`codegen_blood.rs`) so both languages
//! share the exact same strict RFC 8259 JSON / RFC 6901 error-path engine with zero duplication.

use crate::ir::{AppIr, DefaultVal, TypeRef};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Resulting C schema declarations and `TypeRef -> type_id` table.
pub(crate) struct RenderedSchemaC {
    pub c_code: String,
    pub type_ids: BTreeMap<String, u32>,
}

/// Canonical lookup key for a [`TypeRef`].
pub(crate) fn type_key(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "num".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::String => "str".into(),
        TypeRef::Unit => "unit".into(),
        TypeRef::InlineStringEnum(vals) => format!("ienum:{}", vals.join("\x1f")),
        TypeRef::StringEnum(n) => format!("enum:{n}"),
        TypeRef::Record(n) => format!("rec:{n}"),
        TypeRef::TaggedEnum(n) => format!("tag:{n}"),
        TypeRef::Option(inner) => format!("opt:{}", type_key(inner)),
        TypeRef::List(inner) => format!("list:{}", type_key(inner)),
    }
}

fn c_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for b in s.as_bytes() {
        match *b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(*b as char),
            other => {
                let _ = write!(out, "\\x{other:02x}");
            }
        }
    }
    out.push('"');
    out
}

fn encode_default_pv(def: &DefaultVal, out: &mut Vec<u8>) {
    match def {
        DefaultVal::Number(n) => {
            out.push(0);
            out.extend_from_slice(&n.to_le_bytes());
        }
        DefaultVal::Bool(b) => {
            out.push(1);
            out.push(u8::from(*b));
        }
        DefaultVal::String(s) | DefaultVal::StringEnum { value: s, .. } => {
            out.push(2);
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        DefaultVal::EmptyList => {
            out.push(6);
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        DefaultVal::None => out.push(4),
        DefaultVal::Some(inner) => {
            out.push(5);
            encode_default_pv(inner, out);
        }
    }
}

struct Builder {
    types: Vec<(&'static str, u32)>,
    type_ids: BTreeMap<String, u32>,
    str_enum_idx: BTreeMap<String, u32>,
    inline_enums: Vec<Vec<String>>,
    rec_idx: BTreeMap<String, u32>,
    tagged_idx: BTreeMap<String, u32>,
}

impl Builder {
    fn intern(&mut self, ty: &TypeRef) -> u32 {
        let key = type_key(ty);
        if let Some(&id) = self.type_ids.get(&key) {
            return id;
        }
        let entry = match ty {
            TypeRef::Number => ("EXACT_SCH_NUM", 0),
            TypeRef::Bool => ("EXACT_SCH_BOOL", 0),
            TypeRef::String => ("EXACT_SCH_STR", 0),
            TypeRef::Unit => ("EXACT_SCH_UNIT", 0),
            TypeRef::InlineStringEnum(vals) => {
                let idx = self.str_enum_idx.len() as u32 + self.inline_enums.len() as u32;
                self.inline_enums.push(vals.clone());
                ("EXACT_SCH_STR_ENUM", idx)
            }
            TypeRef::StringEnum(name) => {
                let idx = *self.str_enum_idx.get(name).unwrap_or(&0);
                ("EXACT_SCH_STR_ENUM", idx)
            }
            TypeRef::Record(name) => {
                let idx = *self.rec_idx.get(name).unwrap_or(&0);
                ("EXACT_SCH_RECORD", idx)
            }
            TypeRef::TaggedEnum(name) => {
                let idx = *self.tagged_idx.get(name).unwrap_or(&0);
                ("EXACT_SCH_TAGGED", idx)
            }
            TypeRef::Option(inner) => {
                let sub = self.intern(inner);
                ("EXACT_SCH_OPT", sub)
            }
            TypeRef::List(inner) => {
                let sub = self.intern(inner);
                ("EXACT_SCH_LIST", sub)
            }
        };
        let id = self.types.len() as u32;
        self.types.push(entry);
        self.type_ids.insert(key, id);
        id
    }
}

/// Renders static `exact_sch_table` C definitions named `{prefix}_schema_` for all types in `ir`.
pub(crate) fn render_schema_c(ir: &AppIr, prefix: &str) -> RenderedSchemaC {
    let mut b = Builder {
        types: Vec::new(),
        type_ids: BTreeMap::new(),
        str_enum_idx: BTreeMap::new(),
        inline_enums: Vec::new(),
        rec_idx: BTreeMap::new(),
        tagged_idx: BTreeMap::new(),
    };

    // Index named enums, records, and tagged enums up front so recursive/forward refs resolve.
    for (i, e) in ir.string_enums.iter().enumerate() {
        b.str_enum_idx.insert(e.name.clone(), i as u32);
    }
    for (i, r) in ir.records.iter().enumerate() {
        b.rec_idx.insert(r.name.clone(), i as u32);
    }
    for (i, t) in ir.tagged_enums.iter().enumerate() {
        b.tagged_idx.insert(t.name.clone(), i as u32);
    }

    // Intern primitives + every declared type + list-of-record types so JSON helpers exist for all.
    b.intern(&TypeRef::Number);
    b.intern(&TypeRef::Bool);
    b.intern(&TypeRef::String);
    b.intern(&TypeRef::Unit);

    for e in &ir.string_enums {
        let ty = TypeRef::StringEnum(e.name.clone());
        b.intern(&ty);
        b.intern(&TypeRef::List(Box::new(ty)));
    }
    for r in &ir.records {
        let ty = TypeRef::Record(r.name.clone());
        b.intern(&ty);
        b.intern(&TypeRef::List(Box::new(ty)));
        for f in &r.fields {
            b.intern(&f.ty);
        }
    }
    for t in &ir.tagged_enums {
        let ty = TypeRef::TaggedEnum(t.name.clone());
        b.intern(&ty);
        b.intern(&TypeRef::List(Box::new(ty)));
        for v in &t.variants {
            for f in &v.fields {
                b.intern(&f.ty);
            }
        }
    }

    let mut out = String::new();

    // Emit string enum value arrays.
    let mut all_enums: Vec<Vec<String>> = ir
        .string_enums
        .iter()
        .map(|e| {
            if let Some(target) = &e.alias_of {
                ir.string_enums
                    .iter()
                    .find(|x| &x.name == target)
                    .map_or_else(|| e.values.clone(), |x| x.values.clone())
            } else {
                e.values.clone()
            }
        })
        .collect();
    all_enums.extend(b.inline_enums.clone());

    for (i, vals) in all_enums.iter().enumerate() {
        let _ = write!(out, "static const char *const {prefix}_se_vals_{i}[] = {{ ");
        for (j, v) in vals.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            out.push_str(&c_str_lit(v));
        }
        if vals.is_empty() {
            out.push_str("NULL");
        }
        out.push_str(" };\n");
    }
    let _ = writeln!(
        out,
        "static const exact_sch_str_enum {prefix}_str_enums_[] = {{"
    );
    for (i, vals) in all_enums.iter().enumerate() {
        let _ = writeln!(out, "    {{ {prefix}_se_vals_{i}, {}u }},", vals.len());
    }
    if all_enums.is_empty() {
        out.push_str("    { NULL, 0u }\n");
    }
    out.push_str("};\n");

    // Emit record fields & default PV byte arrays.
    for (ri, r) in ir.records.iter().enumerate() {
        for (fi, f) in r.fields.iter().enumerate() {
            if let Some(def) = &f.default {
                let mut pv = Vec::new();
                encode_default_pv(def, &mut pv);
                let hex: String = pv
                    .iter()
                    .map(|byte| format!("0x{byte:02x}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(
                    out,
                    "static const uint8_t {prefix}_def_{ri}_{fi}[] = {{ {hex} }};"
                );
            }
        }
        let _ = writeln!(out, "static const exact_sch_field {prefix}_rf_{ri}[] = {{");
        for (fi, f) in r.fields.iter().enumerate() {
            let tid = b.intern(&f.ty);
            if let Some(def) = &f.default {
                let mut pv = Vec::new();
                encode_default_pv(def, &mut pv);
                let _ = writeln!(
                    out,
                    "    {{ {}, {tid}u, {prefix}_def_{ri}_{fi}, {}u }},",
                    c_str_lit(&f.name),
                    pv.len()
                );
            } else {
                let _ = writeln!(out, "    {{ {}, {tid}u, NULL, 0u }},", c_str_lit(&f.name));
            }
        }
        if r.fields.is_empty() {
            out.push_str("    { NULL, 0u, NULL, 0u }\n");
        }
        out.push_str("};\n");
    }
    let _ = writeln!(
        out,
        "static const exact_sch_record {prefix}_records_[] = {{"
    );
    for (ri, r) in ir.records.iter().enumerate() {
        let _ = writeln!(out, "    {{ {prefix}_rf_{ri}, {}u }},", r.fields.len());
    }
    if ir.records.is_empty() {
        out.push_str("    { NULL, 0u }\n");
    }
    out.push_str("};\n");

    // Emit tagged union variants & fields.
    for (ti, t) in ir.tagged_enums.iter().enumerate() {
        for (vi, v) in t.variants.iter().enumerate() {
            if !v.fields.is_empty() {
                let _ = writeln!(
                    out,
                    "static const exact_sch_vfield {prefix}_tvf_{ti}_{vi}[] = {{"
                );
                for f in &v.fields {
                    let tid = b.intern(&f.ty);
                    let _ = writeln!(
                        out,
                        "    {{ {}, {tid}u, {}u }},",
                        c_str_lit(&f.name),
                        f.plan_index
                    );
                }
                out.push_str("};\n");
            }
        }
        let _ = writeln!(
            out,
            "static const exact_sch_variant {prefix}_tv_{ti}[] = {{"
        );
        for (vi, v) in t.variants.iter().enumerate() {
            if v.fields.is_empty() {
                let _ = writeln!(out, "    {{ {}, NULL, 0u }},", c_str_lit(&v.name));
            } else {
                let _ = writeln!(
                    out,
                    "    {{ {}, {prefix}_tvf_{ti}_{vi}, {}u }},",
                    c_str_lit(&v.name),
                    v.fields.len()
                );
            }
        }
        if t.variants.is_empty() {
            out.push_str("    { NULL, NULL, 0u }\n");
        }
        out.push_str("};\n");
    }
    let _ = writeln!(out, "static const exact_sch_tagged {prefix}_tagged_[] = {{");
    for (ti, t) in ir.tagged_enums.iter().enumerate() {
        let _ = writeln!(
            out,
            "    {{ {prefix}_tv_{ti}, {}u, {}u }},",
            t.variants.len(),
            t.plan_field_types.len()
        );
    }
    if ir.tagged_enums.is_empty() {
        out.push_str("    { NULL, 0u, 0u }\n");
    }
    out.push_str("};\n");

    // Emit type array and table root.
    let _ = writeln!(out, "static const exact_sch_type {prefix}_types_[] = {{");
    for &(kind, sub) in &b.types {
        let _ = writeln!(out, "    {{ {kind}, {sub}u }},");
    }
    out.push_str("};\n");
    let _ = writeln!(
        out,
        "static const exact_sch_table {prefix}_schema_ = {{\n\
         \x20   {prefix}_types_, {}u,\n\
         \x20   {prefix}_records_, {}u,\n\
         \x20   {prefix}_str_enums_, {}u,\n\
         \x20   {prefix}_tagged_, {}u\n\
         }};\n",
        b.types.len(),
        ir.records.len(),
        all_enums.len(),
        ir.tagged_enums.len()
    );

    RenderedSchemaC {
        c_code: out,
        type_ids: b.type_ids,
    }
}
