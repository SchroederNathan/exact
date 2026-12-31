//! End-to-end verification of the Laser S template (`codegen_laser.rs`), Laser S SDK
//! (`exact_app.lsr`, `exact_laser_bridge.h`), pure Laser S IBSL v1 table builder bit-exactness
//! (`GOLDEN_ORDER_BYTES`), strict RFC 8259 JSON with RFC 6901 error paths, direct functions,
//! native trap containment, `code.laser` configuration, and exact Laser S commit pinning
//! (LLP 1279 D1, D4, D6).

use crate::{
    codegen::ContractPlans, find_laser, host_target, CrateType, Language, Package,
    REQUIRED_LASER_SHORT,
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

fn build_laser_test_plans() -> ContractPlans {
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
fn laser_table_builder_matches_golden_bytes_json_paths_direct_and_trap_barrier() {
    if !crate::test_compiler(Language::Laser) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.lsrtest","name":"LaserTest"}}"#,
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

    // Format GOLDEN_ORDER_BYTES as a Laser S byte array literal for inside-Laser-S assertion.
    let golden_bytes: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let app_lsr = format!(
        r#"use exact_app
use exact_types
use text

const EXACT_SOURCES = "notes, selftest"
const EXACT_DIRECT = "sum_orders, checked_double, explode, build_orders, pass_orders"

const GOLDEN: u8[] = [{golden_bytes}]

record App:
	_unused: u32

fn notes(edit app: App, call: u64):
	var b = NoteBuilder_new()
	let empty = NoteBuilder_finish(b) else:
		exact_fail(call, "E_TABLE", "empty build failed")
		return
	answer_notes(call, empty)
	NoteTable_release(empty)

fn selftest(edit app: App, call: u64):
	// 1. Tracked C-backed IBSL v1 TableBuilder matches GOLDEN_ORDER_BYTES bit-for-bit.
	var b = OrderBuilder_new()
	OrderBuilder_push(edit b, Order(price: 12.5, active: true, name: str("hi"))) else:
		exact_fail(call, "E_TEST", "push0 failed")
		return
	OrderBuilder_push(edit b, Order(price: 4.0, active: false, name: str("ok"))) else:
		exact_fail(call, "E_TEST", "push1 failed")
		return
	let tbl = OrderBuilder_finish(b) else:
		exact_fail(call, "E_TEST", "finish failed")
		return
	let built = OrderTable_bytes(tbl)
	if built != GOLDEN:
		var msg: u8[+]
		msg.add_all("golden mismatch len=")
		msg.add_number(built.len)
		msg.add_all(" want=")
		msg.add_number(GOLDEN.len)
		for k in 0..<min(built.len, GOLDEN.len):
			if built[k] != GOLDEN[k]:
				msg.add_all(" at=")
				msg.add_number(k)
				msg.add_all(" got=")
				msg.add_number(built[k])
				msg.add_all(" want=")
				msg.add_number(GOLDEN[k])
				break
		OrderTable_release(tbl)
		exact_fail(call, "E_TEST", msg)
		return

	// NaN is refused by OrderBuilder (and abandoned builder is freed cleanly).
	var bad_b = OrderBuilder_new()
	match OrderBuilder_push(edit bad_b, Order(price: nan, active: true, name: str("x"))):
		Fine:
			OrderTable_release(tbl)
			exact_fail(call, "E_TEST", "nan accepted")
			return
		Failed(e):
			OrderBuilder_free(bad_b)

	// Zero-copy OrderRows open + field access + safe double-release no-op.
	let rows = OrderTable_open(tbl) else:
		OrderTable_release(tbl)
		exact_fail(call, "E_TEST", "open failed")
		return
	if OrderRows_len(rows) != 2 or OrderRows_price(rows, 0) != 12.5 or not OrderRows_active(rows, 0) or OrderRows_name(rows, 0) != "hi":
		OrderTable_release(tbl)
		exact_fail(call, "E_TEST", "row0 wrong")
		return
	if OrderRows_price(rows, 1) != 4.0 or OrderRows_active(rows, 1) or OrderRows_name(rows, 1) != "ok":
		OrderTable_release(tbl)
		exact_fail(call, "E_TEST", "row1 wrong")
		return
	OrderTable_release(tbl)
	OrderTable_release(tbl)

	// 2. Strict RFC 8259 JSON round-trip + surrogate pairs + RFC 6901 error paths + duplicate refusal.
	read ok_json = "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"priority\":\"normal\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]"
	let parsed = Note_list_from_json(ok_json) else:
		exact_fail(call, "E_TEST", "json ok failed")
		return
	if parsed.len != 2 or parsed[0].title != "a\xf0\x9f\x98\x80b":
		exact_fail(call, "E_TEST", "json content wrong")
		return

	read bad_path = "[{{\"id\":\"1\",\"title\":\"ok\",\"priority\":\"normal\"}},{{\"id\":\"2\",\"title\":123,\"priority\":\"normal\"}}]"
	match Note_list_from_json(bad_path):
		Fine(x):
			exact_fail(call, "E_TEST", "bad path accepted")
			return
		Failed(e):
			let msg = exact_last_error()
			let at = index_of(msg, "/1/title") else:
				exact_fail(call, "E_TEST", msg)
				return

	match Note_from_json("{{\"id\":\"1\",\"id\":\"2\",\"title\":\"x\",\"priority\":\"normal\"}}"):
		Fine(x):
			exact_fail(call, "E_TEST", "dup accepted")
			return
		Failed(e):
			pass

	match Order_to_json(Order(price: inf, active: true, name: str("x"))):
		Fine(x):
			exact_fail(call, "E_TEST", "inf encoded")
			return
		Failed(e):
			pass

	answer_selftest(call, "all-ok")

fn sum_orders(rows: OrderRows, min_price: f64) -> Total:
	var amount: f64 = 0.0
	var count: f64 = 0.0
	for i in 0..<OrderRows_len(rows):
		if OrderRows_active(rows, i) and OrderRows_price(rows, i) >= min_price:
			amount += OrderRows_price(rows, i)
			count += 1.0
	return Total(amount:, count:)

fn checked_double(x: f64) -> f64 or ExactErr:
	if x < 0.0: return ExactErr.Failed
	return x * 2.0

fn explode(x: f64) -> f64:
	var b = OrderBuilder_new()
	let _ = OrderBuilder_push(edit b, Order(price: 1.0, active: true, name: str("trap")))
	assert x >= 0.0
	return x

fn build_orders(second_price: f64) -> OrderTable or ExactErr:
	var b = OrderBuilder_new()
	try OrderBuilder_push(edit b, Order(price: 12.5, active: true, name: str("hi")))
	try OrderBuilder_push(edit b, Order(price: second_price, active: false, name: str("ok")))
	return try OrderBuilder_finish(b)

fn pass_orders(t: OrderTable) -> OrderTable:
	return t
"#
    );
    fs::write(app.join("app.lsr"), app_lsr).unwrap();

    let plans = build_laser_test_plans();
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
    .build_lang(Language::Laser, false)
    .unwrap();

    // Drive the compiled library via dlopen: run `selftest` turn + direct calls + trap containment!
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
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_laser");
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

    // Direct call 2: Laser S assert trap contained to EXACT_ERR_PANIC without leaking builder.
    exact_direct_fn exp_fn = (exact_direct_fn)lib->functions[2];
    if (exp_fn(&bad_arg, &res) != EXACT_ERR_PANIC) return 8;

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
    assert!(cc.success(), "compile Laser S dlopen driver");
    let out = Command::new(&driver_bin).output().unwrap();
    assert!(
        out.status.success(),
        "Laser S driver failed (exit {:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn laser_code_config_sibling_and_check_all() {
    if !crate::test_compiler(Language::Laser) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.lsrcfg","name":"LaserCfg"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("helper.lsr"),
        "fn add_one(x: f64) -> f64:\n\treturn x + 1.0\n",
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource val = val() as shape number else empty()\n  view:\n    text `${val}`\n",
    )
    .unwrap();
    fs::write(
        app.join("app.lsr"),
        "use exact_app\nuse exact_types\nuse helper\n\nconst EXACT_SOURCES = \"val\"\n\nrecord App:\n\t_unused: u32\n\nfn val(edit app: App, call: u64):\n\tanswer_val(call, add_one(41.0))\n",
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
    let built = pkg.build_lang(Language::Laser, false).unwrap();
    assert!(built.library.is_file());
    assert!(built.files.iter().any(|p| p.ends_with("helper.lsr")));

    // Type error in app.lsr is caught by check_all.
    fs::write(
        app.join("app.lsr"),
        "use exact_app\nuse exact_types\n\nconst EXACT_SOURCES = \"val\"\n\nrecord App:\n\t_unused: u32\n\nfn val(edit app: App, call: u64):\n\tanswer_val(call, \"not a number\")\n",
    )
    .unwrap();
    assert!(pkg.check_all(false).is_err());
}

#[test]
fn laser_version_pin_refuses_wrong_or_missing_compiler_with_one_sentence() {
    let dir = tempfile::tempdir().unwrap();
    let fake_repo = dir.path().join("fake-laser");
    fs::create_dir_all(fake_repo.join("r")).unwrap();
    fs::write(fake_repo.join("r/laser.py"), "# stub\n").unwrap();
    fs::write(fake_repo.join(".laser-version"), "deadbeef0000\n").unwrap();

    let fake_str = fake_repo.to_string_lossy().into_owned();
    let mismatch = find_laser(&[("EXACT_LASER_S", &fake_str)]).unwrap_err();
    assert!(
        mismatch.contains(REQUIRED_LASER_SHORT) && mismatch.contains("deadbee"),
        "unexpected mismatch error: {mismatch}"
    );
    assert!(
        !mismatch.contains('\n'),
        "refusal should be one sentence: {mismatch}"
    );

    let missing = dir.path().join("no-such-laser");
    let missing_str = missing.to_string_lossy().into_owned();
    let err = find_laser(&[("EXACT_LASER_S", &missing_str)]).unwrap_err();
    assert!(
        err.contains(REQUIRED_LASER_SHORT) && err.contains("EXACT_LASER_S"),
        "unexpected missing error: {err}"
    );
    assert!(!err.contains('\n'), "refusal should be one sentence: {err}");
}
