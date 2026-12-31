//! Generates Rust capability tables, host enum, refusal lookups, and ABI constant metadata
//! from `app-library/tables/capabilities.toml` (P15).

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    abi: Abi,
    host: Vec<HostRow>,
    language: Vec<LanguageRow>,
    #[serde(default)]
    host_minimum: Vec<HostMinimumRow>,
    #[serde(default)]
    host_refusal: Vec<HostRefusalRow>,
    capability: Vec<CapabilityRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Abi {
    version: u32,
    session: u64,
    session_doc: String,
    wasm_limit: Vec<LimitConst>,
    export: Vec<NamedConst>,
    event: Vec<NamedConst>,
    work: Vec<NamedConst>,
    value_tag: Vec<NamedConst>,
    #[serde(default)]
    sub_enum: Vec<SubEnumGroup>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubEnumGroup {
    rust_mod: String,
    js_prefix: String,
    kt_prefix: String,
    item: Vec<NamedConst>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LimitConst {
    name: String,
    c_name: String,
    js_name: String,
    kt_name: String,
    value: usize,
    doc: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedConst {
    name: String,
    c_name: String,
    value: u8,
    #[serde(default)]
    doc: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostRow {
    id: String,
    variant: String,
    label: String,
    #[serde(default)]
    suite_runner: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageRow {
    id: String,
    #[serde(default)]
    variant: Option<String>,
    label: String,
    file: String,
    compiled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostMinimumRow {
    language: String,
    host: String,
    major: u32,
    version: String,
    refusal: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostRefusalRow {
    id: String,
    capability: String,
    host: String,
    sentence: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CapabilityRow {
    id: String,
    name: String,
    summary: String,
    grant: String,
    suite: bool,
    #[serde(default)]
    limit: Vec<CapabilityLimit>,
    cells: BTreeMap<String, BTreeMap<String, CellRow>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CapabilityLimit {
    name: String,
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellRow {
    status: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    sentence: Option<String>,
    #[serde(default)]
    tests: Vec<String>,
}

fn fail(msg: &str) -> ! {
    panic!("app-library/tables/capabilities.toml: {msg}");
}

fn check_date(date: &str, ctx: &str) {
    let bytes = date.as_bytes();
    let ok = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if !ok {
        fail(&format!("{ctx}: date `{date}` must be YYYY-MM-DD"));
    }
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let table_path = manifest_dir.join("../tables/capabilities.toml");
    println!("cargo:rerun-if-changed={}", table_path.display());

    let text = std::fs::read_to_string(&table_path)
        .unwrap_or_else(|e| fail(&format!("cannot read {}: {e}", table_path.display())));
    let table: Table = toml::from_str(&text).unwrap_or_else(|e| fail(&format!("parse error: {e}")));

    validate(&table);

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let code = emit(&table);
    std::fs::write(out_dir.join("capabilities.rs"), code).unwrap();
}

fn validate(table: &Table) {
    let mut host_ids = BTreeSet::new();
    let mut host_variants = BTreeSet::new();
    for h in &table.host {
        if !host_ids.insert(h.id.as_str()) {
            fail(&format!("duplicate host `{}`", h.id));
        }
        if !host_variants.insert(h.variant.as_str()) {
            fail(&format!("duplicate host variant `{}`", h.variant));
        }
    }

    let mut lang_ids = BTreeSet::new();
    for l in &table.language {
        if !lang_ids.insert(l.id.as_str()) {
            fail(&format!("duplicate language `{}`", l.id));
        }
        if l.compiled && l.variant.is_none() {
            fail(&format!("compiled language `{}` must set `variant`", l.id));
        }
    }

    for m in &table.host_minimum {
        if !lang_ids.contains(m.language.as_str()) {
            fail(&format!("host_minimum unknown language `{}`", m.language));
        }
        if !host_ids.contains(m.host.as_str()) {
            fail(&format!("host_minimum unknown host `{}`", m.host));
        }
        if m.refusal.trim().is_empty() {
            fail(&format!(
                "host_minimum `{}/{}` must give a refusal sentence",
                m.language, m.host
            ));
        }
    }

    let mut cap_ids = BTreeSet::new();
    for cap in &table.capability {
        if !cap_ids.insert(cap.id.as_str()) {
            fail(&format!("duplicate capability `{}`", cap.id));
        }
        if cap.name.trim().is_empty()
            || cap.summary.trim().is_empty()
            || cap.grant.trim().is_empty()
        {
            fail(&format!(
                "capability `{}` must set non-empty name, summary and grant",
                cap.id
            ));
        }
        for lim in &cap.limit {
            if lim.name.trim().is_empty() || lim.reason.trim().is_empty() {
                fail(&format!(
                    "capability `{}` limit must set non-empty name and reason",
                    cap.id
                ));
            }
        }
        for l in &table.language {
            let Some(by_host) = cap.cells.get(&l.id) else {
                fail(&format!(
                    "capability `{}` is missing language `{}`",
                    cap.id, l.id
                ));
            };
            for h in &table.host {
                let ctx = format!("{}.{}.{}", cap.id, l.id, h.id);
                let Some(cell) = by_host.get(&h.id) else {
                    fail(&format!("missing cell `{ctx}`"));
                };
                match cell.status.as_str() {
                    "works" => {
                        if cell.date.is_some() || cell.reason.is_some() || cell.sentence.is_some() {
                            fail(&format!(
                                "`{ctx}` is `works` and must not set date, reason or sentence"
                            ));
                        }
                    }
                    "gap" => {
                        let date = cell.date.as_deref().unwrap_or_else(|| {
                            fail(&format!("`{ctx}` is `gap` and must set `date`"))
                        });
                        check_date(date, &ctx);
                        let reason = cell.reason.as_deref().unwrap_or_else(|| {
                            fail(&format!("`{ctx}` is `gap` and must set `reason`"))
                        });
                        if reason.trim().is_empty() {
                            fail(&format!("`{ctx}` has an empty gap reason"));
                        }
                        if cell.sentence.is_some() {
                            fail(&format!("`{ctx}` is `gap` and must not set `sentence`"));
                        }
                    }
                    "refused" => {
                        let sentence = cell.sentence.as_deref().unwrap_or_else(|| {
                            fail(&format!("`{ctx}` is `refused` and must set `sentence`"))
                        });
                        if sentence.trim().is_empty() {
                            fail(&format!("`{ctx}` has an empty refusal sentence"));
                        }
                        if cell.date.is_some() || cell.reason.is_some() {
                            fail(&format!(
                                "`{ctx}` is `refused` and must not set date or reason"
                            ));
                        }
                    }
                    other => fail(&format!(
                        "`{ctx}` has unknown status `{other}` (expected works, gap, or refused)"
                    )),
                }
            }
            for extra in by_host.keys() {
                if !host_ids.contains(extra.as_str()) {
                    fail(&format!(
                        "capability `{}` language `{}` names unknown host `{extra}`",
                        cap.id, l.id
                    ));
                }
            }
        }
        for extra in cap.cells.keys() {
            if !lang_ids.contains(extra.as_str()) {
                fail(&format!(
                    "capability `{}` names unknown language `{extra}`",
                    cap.id
                ));
            }
        }
    }

    for r in &table.host_refusal {
        if !cap_ids.contains(r.capability.as_str()) {
            fail(&format!(
                "host_refusal `{}` unknown capability `{}`",
                r.id, r.capability
            ));
        }
        if !host_ids.contains(r.host.as_str()) {
            fail(&format!(
                "host_refusal `{}` unknown host `{}`",
                r.id, r.host
            ));
        }
        if r.sentence.trim().is_empty() {
            fail(&format!("host_refusal `{}` must set a sentence", r.id));
        }
    }
}

fn emit(table: &Table) -> String {
    let mut out = String::from(
        "// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.\n\n",
    );

    // ABI constants
    writeln!(out, "pub const ABI_VERSION: u32 = {};", table.abi.version).unwrap();
    writeln!(out, "pub const ABI_SESSION: u64 = {};", table.abi.session).unwrap();
    writeln!(
        out,
        "pub const ABI_SESSION_DOC: &str = {:?};",
        table.abi.session_doc
    )
    .unwrap();
    for lim in &table.abi.wasm_limit {
        writeln!(
            out,
            "pub const WASM_LIMIT_{}: usize = {};",
            lim.name, lim.value
        )
        .unwrap();
    }
    out.push_str("\npub const ABI_WASM_LIMITS: &[AbiLimit] = &[\n");
    for lim in &table.abi.wasm_limit {
        writeln!(
            out,
            "    AbiLimit {{ name: {:?}, c_name: {:?}, js_name: {:?}, kt_name: {:?}, value: {}, doc: {:?}, reason: {:?} }},",
            lim.name, lim.c_name, lim.js_name, lim.kt_name, lim.value, lim.doc, lim.reason
        )
        .unwrap();
    }
    out.push_str("];\n");

    for (slice, rows) in [
        ("ABI_EXPORTS", &table.abi.export),
        ("ABI_EVENTS", &table.abi.event),
        ("ABI_WORK", &table.abi.work),
        ("ABI_VALUE_TAGS", &table.abi.value_tag),
    ] {
        writeln!(out, "\npub const {slice}: &[AbiConst] = &[").unwrap();
        for c in rows {
            writeln!(
                out,
                "    AbiConst {{ name: {:?}, c_name: {:?}, value: {}, doc: {:?} }},",
                c.name, c.c_name, c.value, c.doc
            )
            .unwrap();
        }
        out.push_str("];\n");
    }

    out.push_str("\npub const ABI_SUB_ENUMS: &[AbiSubEnum] = &[\n");
    for group in &table.abi.sub_enum {
        writeln!(
            out,
            "    AbiSubEnum {{ rust_mod: {:?}, js_prefix: {:?}, kt_prefix: {:?}, items: &[",
            group.rust_mod, group.js_prefix, group.kt_prefix
        )
        .unwrap();
        for c in &group.item {
            writeln!(
                out,
                "        AbiConst {{ name: {:?}, c_name: {:?}, value: {}, doc: {:?} }},",
                c.name, c.c_name, c.value, c.doc
            )
            .unwrap();
        }
        out.push_str("    ] },\n");
    }
    out.push_str("];\n");

    // Host enum
    out.push_str(
        "\n#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]\npub enum Host {\n",
    );
    for h in &table.host {
        writeln!(out, "    {},", h.variant).unwrap();
    }
    out.push_str("}\n\nimpl Host {\n");
    write!(out, "    pub const ALL: &'static [Self] = &[").unwrap();
    for (i, h) in table.host.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        write!(out, "Self::{}", h.variant).unwrap();
    }
    out.push_str("];\n\n    pub const fn id(self) -> &'static str {\n        match self {\n");
    for h in &table.host {
        writeln!(out, "            Self::{} => {:?},", h.variant, h.id).unwrap();
    }
    out.push_str("        }\n    }\n\n    pub const fn label(self) -> &'static str {\n        match self {\n");
    for h in &table.host {
        writeln!(out, "            Self::{} => {:?},", h.variant, h.label).unwrap();
    }
    out.push_str("        }\n    }\n\n    pub const fn suite_runner(self) -> Option<&'static str> {\n        match self {\n");
    for h in &table.host {
        writeln!(
            out,
            "            Self::{} => {:?},",
            h.variant, h.suite_runner
        )
        .unwrap();
    }
    out.push_str(
        "        }\n    }\n\n    pub fn parse(id: &str) -> Option<Self> {\n        match id {\n",
    );
    for h in &table.host {
        writeln!(out, "            {:?} => Some(Self::{}),", h.id, h.variant).unwrap();
    }
    out.push_str("            _ => None,\n        }\n    }\n}\n");

    // Languages
    out.push_str("\npub const LANGUAGES: &[LanguageRow] = &[\n");
    for l in &table.language {
        writeln!(
            out,
            "    LanguageRow {{ id: {:?}, label: {:?}, file: {:?}, compiled: {} }},",
            l.id, l.label, l.file, l.compiled
        )
        .unwrap();
    }
    out.push_str("];\n");

    // Minimum OS rules
    out.push_str("\npub const HOST_MINIMUMS: &[HostMinimum] = &[\n");
    for m in &table.host_minimum {
        let host_var = &table.host.iter().find(|h| h.id == m.host).unwrap().variant;
        writeln!(
            out,
            "    HostMinimum {{ language: {:?}, host: Host::{host_var}, major: {}, version: {:?}, refusal: {:?} }},",
            m.language, m.major, m.version, m.refusal
        )
        .unwrap();
    }
    out.push_str("];\n");

    // Host refusals
    out.push_str("\npub const HOST_REFUSALS: &[HostRefusal] = &[\n");
    for r in &table.host_refusal {
        let host_var = &table.host.iter().find(|h| h.id == r.host).unwrap().variant;
        writeln!(
            out,
            "    HostRefusal {{ id: {:?}, capability: {:?}, host: Host::{host_var}, sentence: {:?} }},",
            r.id, r.capability, r.sentence
        )
        .unwrap();
    }
    out.push_str("];\n");

    // Capabilities
    out.push_str("\npub const CAPABILITIES: &[Capability] = &[\n");
    for cap in &table.capability {
        writeln!(out, "    Capability {{").unwrap();
        writeln!(out, "        id: {:?},", cap.id).unwrap();
        writeln!(out, "        name: {:?},", cap.name).unwrap();
        writeln!(out, "        summary: {:?},", cap.summary).unwrap();
        writeln!(out, "        grant: {:?},", cap.grant).unwrap();
        writeln!(out, "        suite: {},", cap.suite).unwrap();
        out.push_str("        limits: &[\n");
        for lim in &cap.limit {
            writeln!(
                out,
                "            Limit {{ name: {:?}, reason: {:?} }},",
                lim.name, lim.reason
            )
            .unwrap();
        }
        out.push_str("        ],\n        cells: &[\n");
        for l in &table.language {
            let by_host = &cap.cells[&l.id];
            for h in &table.host {
                let cell = &by_host[&h.id];
                let status = match cell.status.as_str() {
                    "works" => "CellStatus::Works".to_owned(),
                    "gap" => format!(
                        "CellStatus::Gap {{ date: {:?}, reason: {:?} }}",
                        cell.date.as_deref().unwrap(),
                        cell.reason.as_deref().unwrap()
                    ),
                    "refused" => format!(
                        "CellStatus::Refused {{ sentence: {:?} }}",
                        cell.sentence.as_deref().unwrap()
                    ),
                    _ => unreachable!(),
                };
                write!(
                    out,
                    "            Cell {{ language: {:?}, host: Host::{}, status: {status}, tests: &[",
                    l.id, h.variant
                )
                .unwrap();
                for (i, t) in cell.tests.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write!(out, "{t:?}").unwrap();
                }
                out.push_str("] },\n");
            }
        }
        out.push_str("        ],\n    },\n");
    }
    out.push_str("];\n");

    out
}
