//! End-to-end verification of the Blood 0.0.28 template (`codegen_blood.rs`), Blood SDK
//! (`exact_app.blood`, `exact_blood_bridge.h`), pure Blood IBSL v1 table builder bit-exactness
//! (`GOLDEN_ORDER_BYTES`), strict RFC 8259 JSON with RFC 6901 error paths, direct functions,
//! native trap containment, `code.blood` configuration, Android refusal, and exact Blood version
//! pinning (LLP 1279 D1, D4, D6).

use crate::{
    codegen::ContractPlans, find_blood, host_target, CrateType, Language, Package,
    REQUIRED_BLOOD_VERSION,
};
use exact_slab::GOLDEN_ORDER_BYTES;
use std::fs;
use std::path::Path;
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn build_blood_test_plans() -> ContractPlans {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    let boolean = b.primitive(exact_plan::TypeKind::Bool);
    let string = b.primitive(exact_plan::TypeKind::String);
    let opt_str = b.option(string);
    let priority = b.string_enum(&["normal".to_string(), "urgent".to_string()]);
    let order = b.record(
        "Order",
        &[("price", num), ("active", boolean), ("name", string)],
    );
    let _orders = b.list(order);
    let total = b.record("Total", &[("amount", num), ("count", num)]);
    let note = b.record(
        "Note",
        &[
            ("id", string),
            ("title", string),
            ("priority", priority),
            ("tag", opt_str),
        ],
    );
    let notes_list = b.list(note);
    b.source("notes", &[], notes_list);
    b.source("selftest", &[], string);
    let _ = total;
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Priority".into(),
        values: vec!["normal".into(), "urgent".into()],
        default: Some("normal".into()),
    });
    plans
}

#[test]
fn blood_table_builder_matches_golden_bytes_json_paths_direct_and_trap_barrier() {
    if !crate::test_compiler(Language::Blood) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.bldtest","name":"BloodTest"}}"#,
    )
    .unwrap();
    let contract = r#"enum Priority = *"normal" | "urgent"
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  resource selftest = selftest() as shape string else empty()
  view:
    text `${selftest}`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();

    let golden_bytes: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let app_blood = format!(
        r#"namespace app

pub const EXACT_SOURCES: str = "notes, selftest"
pub const EXACT_DIRECT: str = "sum_orders, checked_double, explode, build_orders, pass_orders"

pub struct App {{
    pub unused: u32
}}

pub fn app_init() -> App {{
    App {{ unused: 0 }}
}}

pub fn notes(mut app: App, call: exact.Call) needs {{ exact.Host }} {{
    let b = exact_types.NoteBuilder_new()
    let empty = try {{ exact_types.NoteBuilder_finish(b)? }} catch {{
        _ => {{ exact.fail(call, "E_TABLE", "empty build failed"); return }}
    }}
    exact_types.answer_notes(call, empty)
    exact_types.NoteTable_release(empty)
}}

pub fn selftest(mut app: App, call: exact.Call) needs {{ exact.Host }} {{
    let golden: Vec<u8> = [{golden_bytes}]
    let b = exact_types.OrderBuilder_new()
    try {{
        exact_types.OrderBuilder_push(mut b, exact_types.Order {{ price: 12.5, active: true, name: "hi" }})?
        exact_types.OrderBuilder_push(mut b, exact_types.Order {{ price: 4.0, active: false, name: "ok" }})?
    }} catch {{
        e => {{ exact.fail(call, "E_TEST", "push failed"); return }}
    }}
    let tbl = try {{ exact_types.OrderBuilder_finish(b)? }} catch {{
        e => {{ exact.fail(call, "E_TEST", "finish failed"); return }}
    }}
    let built = exact_types.OrderTable_bytes(tbl)
    let bv = built.view_of()
    if bv.len() != golden.len() {{
        exact_types.OrderTable_release(tbl)
        exact.fail(call, "E_TEST", "golden len mismatch")
        return
    }}
    let k: u64 = 0
    while k < bv.len() {{
        if bv[k] != golden[k] {{
            exact_types.OrderTable_release(tbl)
            exact.fail(call, "E_TEST", "golden byte mismatch")
            return
        }}
        k = k + 1
    }}

    // NaN is refused by OrderBuilder (and abandoned builder is freed cleanly).
    let bad_b = exact_types.OrderBuilder_new()
    let nan_ok = try {{
        exact_types.OrderBuilder_push(mut bad_b, exact_types.Order {{ price: 0.0 / 0.0, active: true, name: "x" }})?
        true
    }} catch {{
        _ => false
    }}
    exact_types.OrderBuilder_free(bad_b)
    if nan_ok {{
        exact_types.OrderTable_release(tbl)
        exact.fail(call, "E_TEST", "nan accepted")
        return
    }}

    // Zero-copy OrderRows open + field access + safe double-release no-op.
    let rows = try {{ exact_types.OrderTable_open(tbl)? }} catch {{
        _ => {{ exact_types.OrderTable_release(tbl); exact.fail(call, "E_TEST", "open failed"); return }}
    }}
    if exact_types.OrderRows_len(rows) != 2
        || exact_types.OrderRows_price(rows, 0) != 12.5
        || !exact_types.OrderRows_active(rows, 0)
        || exact_types.OrderRows_name(rows, 0) != "hi"
        || exact_types.OrderRows_price(rows, 1) != 4.0
        || exact_types.OrderRows_active(rows, 1)
        || exact_types.OrderRows_name(rows, 1) != "ok"
    {{
        exact_types.OrderTable_release(tbl)
        exact.fail(call, "E_TEST", "rows wrong")
        return
    }}
    exact_types.OrderTable_release(tbl)
    exact_types.OrderTable_release(tbl)

    // Strict RFC 8259 JSON round-trip + surrogate pairs + RFC 6901 error paths + duplicate refusal.
    let ok_json = "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"priority\":\"normal\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]"
    let parsed = try {{ exact_types.Note_list_from_json(ok_json)? }} catch {{
        e => {{ exact.fail(call, "E_TEST", e.message); return }}
    }}
    if parsed.len() != 2 || parsed[0].title != "a\u{{1F600}}b" {{
        exact.fail(call, "E_TEST", "json content wrong")
        return
    }}

    let bad_path = "[{{\"id\":\"1\",\"title\":\"ok\",\"priority\":\"normal\"}},{{\"id\":\"2\",\"title\":123,\"priority\":\"normal\"}}]"
    let path_err = try {{
        let _ = exact_types.Note_list_from_json(bad_path)?
        ""
    }} catch {{
        e => e.message
    }}
    if !path_err.contains("/1/title") {{
        exact.fail(call, "E_TEST", path_err)
        return
    }}

    let dup_ok = try {{
        let _ = exact_types.Note_from_json("{{\"id\":\"1\",\"id\":\"2\",\"title\":\"x\",\"priority\":\"normal\"}}")?
        true
    }} catch {{
        _ => false
    }}
    if dup_ok {{
        exact.fail(call, "E_TEST", "dup accepted")
        return
    }}

    let inf_ok = try {{
        let _ = exact_types.Order_to_json(exact_types.Order {{ price: 1.0 / 0.0, active: true, name: "x" }})?
        true
    }} catch {{
        _ => false
    }}
    if inf_ok {{
        exact.fail(call, "E_TEST", "inf encoded")
        return
    }}

    exact_types.answer_selftest(call, "all-ok")
}}

pub fn sum_orders(rows: exact_types.OrderRows, min_price: f64) -> exact_types.Total needs {{ exact.Host }} {{
    let amount: f64 = 0.0
    let count: f64 = 0.0
    let n = exact_types.OrderRows_len(rows)
    let i: u32 = 0
    while i < n {{
        if exact_types.OrderRows_active(rows, i) && exact_types.OrderRows_price(rows, i) >= min_price {{
            amount = amount + exact_types.OrderRows_price(rows, i)
            count = count + 1.0
        }}
        i = i + 1
    }}
    exact_types.Total {{ amount: amount, count: count }}
}}

pub fn checked_double(x: f64) -> f64 fails {{ exact.Error }} {{
    if x < 0.0 {{ fail exact.error("E_NEG", "negative") }}
    x * 2.0
}}

pub fn explode(x: f64) -> f64 needs {{ exact.Host }} {{
    let b = exact_types.OrderBuilder_new()
    try {{ exact_types.OrderBuilder_push(mut b, exact_types.Order {{ price: 1.0, active: true, name: "trap" }})? }} catch {{ _ => () }}
    assert x >= 0.0
    x
}}

pub fn build_orders(second_price: f64) -> exact_types.OrderTable needs {{ exact.Host }} fails {{ exact.Error }} {{
    let b = exact_types.OrderBuilder_new()
    exact_types.OrderBuilder_push(mut b, exact_types.Order {{ price: 12.5, active: true, name: "hi" }})?
    exact_types.OrderBuilder_push(mut b, exact_types.Order {{ price: second_price, active: false, name: "ok" }})?
    exact_types.OrderBuilder_finish(b)?
}}

pub fn pass_orders(t: exact_types.OrderTable) -> exact_types.OrderTable {{
    t
}}
"#
    );
    fs::write(app.join("app.blood"), app_blood).unwrap();

    let plans = build_blood_test_plans();
    let root = repo_root();
    let target = host_target();
    let work = dir.path().join("work");

    let built = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Blood, false)
    .unwrap();

    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    let driver_c = dir.path().join("driver.c");
    fs::write(
        &driver_c,
        format!(
            r#"#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *c, uint64_t o) {{ (void)c; (void)o; }}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_blood");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->version != EXACT_LIBRARY_VERSION || lib->function_count != 5u || !lib->drop_view) return 3;

    // Direct call 0: sum_orders over GOLDEN_ORDER_BYTES.
    exact_direct_fn sum_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_arg args[2];
    args[0].view.handle = 1u;
    args[0].view.bytes.data = GOLDEN;
    args[0].view.bytes.length = sizeof(GOLDEN);
    args[1].number = 5.0;
    uint8_t out[16] = {{0}};
    if (sum_fn(args, out) != 0) return 4;
    double amount = 0.0, count = 0.0;
    memcpy(&amount, out + 0, 8u);
    memcpy(&count, out + 8, 8u);
    if (amount != 12.5 || count != 1.0) return 5;

    // Direct call 1: checked_double ok & fallible error.
    exact_direct_fn dbl_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_arg ok_arg; ok_arg.number = 3.0;
    double res = 0.0;
    if (dbl_fn(&ok_arg, &res) != 0 || res != 6.0) return 6;
    exact_direct_arg bad_arg; bad_arg.number = -1.0;
    if (dbl_fn(&bad_arg, &res) == 0) return 7;

    // Direct call 2: Blood assert trap contained to EXACT_ERR_PANIC without leaking builder.
    exact_direct_fn exp_fn = (exact_direct_fn)lib->functions[2];
    int32_t trap_rc = exp_fn(&bad_arg, &res);
    if (trap_rc != EXACT_ERR_PANIC) {{ printf("explode rc=%d\n", trap_rc); return 8; }}

    // Direct calls 3 & 4: zero-copy Table return and O(1) pass-back with drop_view.
    exact_direct_fn build_fn = (exact_direct_fn)lib->functions[3];
    exact_direct_fn pass_fn = (exact_direct_fn)lib->functions[4];
    exact_direct_arg p_arg; p_arg.number = 4.0;
    exact_view built = {{0, {{NULL, 0}}}};
    if (build_fn(&p_arg, &built) != 0) return 13;
    if (built.handle == 0 || built.bytes.length != sizeof(GOLDEN) ||
        memcmp(built.bytes.data, GOLDEN, sizeof(GOLDEN)) != 0) return 14;
    exact_direct_arg pass_arg; pass_arg.view = built;
    exact_view passed = {{0, {{NULL, 0}}}};
    if (pass_fn(&pass_arg, &passed) != 0) return 15;
    if (passed.handle != built.handle || passed.bytes.data != built.bytes.data) return 16;
    lib->drop_view(passed.handle);
    lib->drop_view(built.handle);

    // Run `selftest` turn and verify answer is "all-ok".
    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 9;

    exact_buf ev1; exact_buf_init(&ev1);
    exact_val_w_list(&ev1, 1u);
    exact_val_w_list(&ev1, 2u);
    exact_val_w_f64(&ev1, (double)EXACT_OPENED);
    exact_val_w_bool(&ev1, false);
    exact_batch b1 = {{ {{ ev1.data, ev1.len }}, NULL, 0u }};
    exact_batch w1 = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b1, &w1) != 0) return 10;
    lib->release(inst);
    exact_buf_free(&ev1);

    exact_buf ev2; exact_buf_init(&ev2);
    exact_val_w_list(&ev2, 1u);
    exact_val_w_list(&ev2, 5u);
    exact_val_w_f64(&ev2, (double)EXACT_CALL);
    exact_val_w_f64(&ev2, 1.0);
    exact_val_w_cstr(&ev2, "selftest");
    exact_val_w_list(&ev2, 0u);
    exact_val_w_list(&ev2, 0u);
    exact_batch b2 = {{ {{ ev2.data, ev2.len }}, NULL, 0u }};
    exact_batch w2 = {{ {{ NULL, 0u }}, NULL, 0u }};
    if (lib->turn(inst, &b2, &w2) != 0) return 11;

    exact_val_r r = {{ w2.records.data, w2.records.length, 0u }};
    uint32_t wc = 0, fc = 0;
    double kind = 0.0, cid = 0.0;
    exact_str ans = {{ NULL, 0u }}, fmsg = {{ NULL, 0u }};
    if (!exact_val_r_list(&r, &wc) || wc != 1u || !exact_val_r_list(&r, &fc)) {{
        printf("bad batch wc=%u fc=%u\n", wc, fc);
        return 12;
    }}
    exact_val_r_f64(&r, &kind);
    exact_val_r_f64(&r, &cid);
    exact_val_r_str(&r, &ans);
    if (fc == 4u) exact_val_r_str(&r, &fmsg);
    if (fc != 3u || (int)kind != EXACT_ANSWER || !exact_str_eq_cstr(ans, "all-ok")) {{
        printf("selftest did not answer all-ok (kind=%d, fc=%u, ans=%.*s, msg=%.*s)\n",
               (int)kind, fc, (int)ans.len, ans.data ? ans.data : "",
               (int)fmsg.len, fmsg.data ? fmsg.data : "");
        return 12;
    }}
    lib->release(inst);
    lib->close(inst);
    exact_buf_free(&ev2);
    return 0;
}}
"#
        ),
    )
    .unwrap();
    let driver_bin = dir.path().join("driver");
    let cc = Command::new("clang")
        .args(["-std=c11", "-I"])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&driver_c)
        .arg("-o")
        .arg(&driver_bin)
        .status()
        .unwrap();
    assert!(cc.success(), "compile Blood dlopen driver");
    let out = Command::new(&driver_bin).output().unwrap();
    assert!(
        out.status.success(),
        "Blood driver failed (exit {:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn blood_code_config_sibling_check_all_and_android_refusal() {
    if !crate::test_compiler(Language::Blood) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.bldcfg","name":"BloodCfg"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("helper.blood"),
        "namespace helper\n\npub fn add_one(x: f64) -> f64 {\n    x + 1.0\n}\n",
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource val = val() as shape number else empty()\n  view:\n    text `${val}`\n",
    )
    .unwrap();
    fs::write(
        app.join("app.blood"),
        "namespace app\n\npub const EXACT_SOURCES: str = \"val\"\n\npub struct App { pub unused: u32 }\n\npub fn app_init() -> App { App { unused: 0 } }\n\npub fn val(mut app: App, call: exact.Call) needs { exact.Host } {\n    exact_types.answer_val(call, helper.add_one(41.0))\n}\n",
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    b.source("val", &[], num);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let target = host_target();
    let work = dir.path().join("work");
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::StaticLib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false).unwrap();
    let built = pkg.build_lang(Language::Blood, false).unwrap();
    assert!(built.library.is_file());
    assert!(built.files.iter().any(|p| p.ends_with("helper.blood")));

    // Android target is explicitly refused with a single sentence naming Blood 0.0.28.
    let android_err = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: "aarch64-linux-android",
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    }
    .build_lang(Language::Blood, false)
    .err()
    .expect("Android target must be refused for Blood 0.0.28");
    assert!(
        android_err.contains(REQUIRED_BLOOD_VERSION) && android_err.contains("Android"),
        "unexpected Android refusal: {android_err}"
    );
    assert!(
        !android_err.contains('\n'),
        "Android refusal should be one sentence: {android_err}"
    );

    // Type error in app.blood is caught by check_all.
    fs::write(
        app.join("app.blood"),
        "namespace app\n\npub const EXACT_SOURCES: str = \"val\"\n\npub struct App { pub unused: u32 }\n\npub fn app_init() -> App { App { unused: 0 } }\n\npub fn val(mut app: App, call: exact.Call) needs { exact.Host } {\n    exact_types.answer_val(call, \"not a number\")\n}\n",
    )
    .unwrap();
    assert!(pkg.check_all(false).is_err());
}

#[test]
fn blood_version_pin_refuses_wrong_or_missing_compiler_with_one_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let fake_bin = if cfg!(windows) {
        let p = dir.path().join("fake-blood.cmd");
        fs::write(
            &p,
            "@echo blood 0.0.27 (#00000000, store vintage #00000000)\r\n",
        )
        .unwrap();
        p
    } else {
        let p = dir.path().join("fake-blood");
        fs::write(
            &p,
            "#!/bin/sh\necho 'blood 0.0.27 (#00000000, store vintage #00000000)'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        p
    };
    let fake_str = fake_bin.to_string_lossy().into_owned();
    let mismatch = find_blood(&[("EXACT_BLOOD", &fake_str)]).unwrap_err();
    assert!(
        mismatch.contains(REQUIRED_BLOOD_VERSION) && mismatch.contains("0.0.27"),
        "unexpected mismatch error: {mismatch}"
    );
    assert!(
        !mismatch.contains('\n'),
        "refusal should be one sentence: {mismatch}"
    );

    let missing = dir.path().join("no-such-blood");
    let missing_str = missing.to_string_lossy().into_owned();
    let err = find_blood(&[("EXACT_BLOOD", &missing_str)]).unwrap_err();
    assert!(
        err.contains(REQUIRED_BLOOD_VERSION) && err.contains("EXACT_BLOOD"),
        "unexpected missing error: {err}"
    );
    assert!(!err.contains('\n'), "refusal should be one sentence: {err}");
}
