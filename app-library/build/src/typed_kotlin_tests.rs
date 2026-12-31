//! End-to-end verification of the Kotlin template (`codegen_kotlin.rs`), `exact.app` SDK, IBSL v1
//! table builder bit-exactness (`GOLDEN_ORDER_BYTES`), strict RFC 8259 JSON with RFC 6901 error
//! paths, tagged enums, direct functions (JNI with zero-copy passback + Wasm), hostless JVM
//! `Cdylib` loading, and `check_kotlin` (LLP 1279 D1, D4, D6).

use crate::{codegen::ContractPlans, host_target, CrateType, Language, Package};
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

fn build_kotlin_test_plans() -> ContractPlans {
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
    let orders_list = b.list(order);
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
    let priority_field = exact_plan::FieldsId(b.plan().type_(note).fields.start + 2);
    b.field_default(priority_field, exact_plan::TypeKind::String, "normal");
    let notes_list = b.list(note);
    let draft = b.record("Draft", &[("$", string), ("Editing__text", string)]);
    b.source("notes", &[], notes_list);
    b.source("filterOrders", &[orders_list, num], orders_list);
    b.source("roundtripDraft", &[draft], draft);
    b.source("crash", &[], string);
    let _ = total;
    let mut plans = ContractPlans::from_plan(b.finish().unwrap());
    plans.string_enums.push(crate::StringEnumDecl {
        name: "Priority".into(),
        values: vec!["normal".into(), "urgent".into()],
        default: Some("normal".into()),
    });
    plans.tagged_enums.push(crate::TaggedEnumDecl {
        name: "Draft".into(),
        variants: vec![
            crate::TaggedVariantDecl {
                name: "Clean".into(),
                fields: vec![],
            },
            crate::TaggedVariantDecl {
                name: "Editing".into(),
                fields: vec!["text".into()],
            },
        ],
    });
    plans
}

const TEST_CONTRACT: &str = r#"enum Priority = *"normal" | "urgent"
enum Draft = Clean | Editing(text: string)
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  resource crash = crash() as shape string else empty()
  view:
    text `${crash}`
"#;

const TEST_APP_KT: &str = r#"import exact.app.*
import exact.types.*

class TestApp {
    fun notes(): Table<Note> {
        val b = TableBuilder(Note, 2)
        b.push(Note(id = "1", title = "Alpha", priority = Priority.URGENT, tag = "t"))
        return b.finish()
    }

    fun filterOrders(orders: Table<Order>, minPrice: Double): Table<Order> {
        val b = TableBuilder(Order)
        for (row in orders) {
            if (row.active && row.price >= minPrice) {
                b.push(row.toOwned())
            }
        }
        return b.finish()
    }

    fun roundtripDraft(d: Draft): Draft = d

    fun crash(): String {
        throw RuntimeException("asked for")
    }
}

fun sumOrders(rows: Rows<Order>, minPrice: Double): Total {
    var amount = 0.0
    var count = 0.0
    for (row in rows) {
        if (row.active && row.price >= minPrice) {
            amount += row.price
            count += 1.0
        }
    }
    return Total(amount = amount, count = count)
}

fun echoOrders(orders: Table<Order>): Table<Order> = orders

fun checkCode(x: Double): Double {
    if (x < 0.0) throw DirectError(42)
    if (x == 0.0) throw IllegalStateException("zero")
    return x * 2.0
}

val exactApp = exactExport(
    ::TestApp,
    "notes",
    "filterOrders",
    "roundtripDraft",
    "crash",
    direct = listOf("sumOrders", "echoOrders", "checkCode"),
)
"#;

#[test]
fn kotlin_table_builder_matches_golden_bytes_json_paths_and_direct_entry() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.kttest","name":"KtTest"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), TEST_CONTRACT).unwrap();
    fs::write(app.join("app.kt"), TEST_APP_KT).unwrap();

    let plans = build_kotlin_test_plans();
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
    .build_lang(Language::Kotlin, false)
    .unwrap();
    assert!(built.library.is_file());

    // 1. Run a Kotlin JVM driver verifying IBSL v1 golden bytes, TableEditor, NaN rejection,
    //    JSON round-trip with defaults + surrogate pairs + RFC 6901 error paths + Draft enum.
    let tools = crate::kotlin::find_kotlin_tools().unwrap();
    let golden_bytes: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("({}).toByte()", *b as i8))
        .collect::<Vec<_>>()
        .join(", ");
    let kt_driver = dir.path().join("KtDriver.kt");
    fs::write(
        &kt_driver,
        format!(
            r#"import exact.app.*
import exact.types.*

fun fail(msg: String, code: Int): Nothing {{
    System.err.println("FAIL: $msg")
    kotlin.system.exitProcess(code)
}}

fun main() {{
    val golden = byteArrayOf({golden_bytes})
    val b = TableBuilder(Order, 2)
    b.push(Order(price = 12.5, active = true, name = "hi"))
    b.push(Order(price = 4.0, active = false, name = "ok"))
    val table = b.finish()
    val bytes = table.copyBytes()
    if (!bytes.contentEquals(golden)) fail("golden mismatch len=${{bytes.size}} want=${{golden.size}}", 1)

    // NaN rejected.
    val bad = TableBuilder(Order)
    var nanRejected = false
    try {{
        bad.push(Order(price = Double.NaN, active = true, name = "x"))
    }} catch (_: ExactError) {{
        nanRejected = true
    }}
    if (!nanRejected) fail("NaN accepted", 2)

    // Zero-copy Rows iteration & editor.
    val rows = table.rows()
    if (rows.size != 2 || rows[0].price != 12.5 || !rows[0].active || rows[0].name != "hi") fail("row0", 3)
    if (rows[1].price != 4.0 || rows[1].active || rows[1].name != "ok") fail("row1", 4)
    val ed = table.edit()
    ed.set(1, Order(price = 9.0, active = true, name = "more"))
    val edited = ed.finish()
    if (edited.size != 2 || edited[1].name != "more" || edited[1].price != 9.0) fail("edited", 5)
    if (table[1].name != "ok") fail("original mutated", 6)

    // Strict RFC 8259 JSON: defaults, surrogate pair, unknown field skip, RFC 6901 `/1/title`, Draft.
    val jsonIn = "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]"
    val notes = decodeJson(Note.listCodec, jsonIn)
    if (notes.size != 2 || notes[0].priority != Priority.NORMAL || notes[0].tag != null) fail("notes[0]", 7)
    if (notes[0].title != "a\uD83D\uDE00b") fail("surrogate: ${{notes[0].title}}", 8)
    if (notes[1].priority != Priority.URGENT || notes[1].tag != "v") fail("notes[1]", 9)
    val reDec = decodeJson(Note.listCodec, encodeJson(Note.listCodec, notes))
    if (reDec != notes) fail("roundtrip mismatch", 10)

    var gotPathErr = false
    try {{
        decodeJson(Note.listCodec, "[{{\"id\":\"1\",\"title\":\"ok\"}},{{\"id\":\"2\",\"title\":123}}]")
    }} catch (e: ExactError) {{
        if (e.code == "E_JSON" && e.message.contains("/1/title")) gotPathErr = true
    }}
    if (!gotPathErr) fail("missing /1/title error", 11)

    var infRejected = false
    try {{
        encodeJson(Order, Order(price = Double.POSITIVE_INFINITY, active = true, name = "x"))
    }} catch (_: ExactError) {{
        infRejected = true
    }}
    if (!infRejected) fail("infinity encoded", 12)

    val clean = decodeJson(Draft, "\"Clean\"")
    val editing = decodeJson(Draft, "{{\"text\":\"hi\",\"$\":\"Editing\"}}")
    if (clean != Draft.Clean || editing != Draft.Editing("hi")) fail("Draft decode", 13)
    if (decodeJson(Draft, encodeJson(Draft, editing)) != editing) fail("Draft roundtrip", 14)

    println("KT_JVM_DRIVER_OK")
}}
"#
        ),
    )
    .unwrap();

    let sep = if cfg!(windows) { ";" } else { ":" };
    let sdk_jar = work.join("kotlin/exact-app.jar");
    let types_jar = work.join("kotlin/exact-types.jar");
    let driver_jar = dir.path().join("kt-driver.jar");
    let cp = format!(
        "{}{sep}{}{sep}{}",
        sdk_jar.display(),
        types_jar.display(),
        tools.stdlib_jar.display()
    );
    let mut kc = Command::new(&tools.java);
    kc.args(["-cp"])
        .arg(&tools.compiler_jar)
        .args([
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-no-stdlib",
            "-no-reflect",
            "-jvm-target",
            "17",
            "-cp",
            &cp,
            "-d",
        ])
        .arg(&driver_jar)
        .arg(&kt_driver);
    crate::run(kc, "compile KtDriver.kt").unwrap();
    let run_cp = format!("{}{sep}{cp}", driver_jar.display());
    let run_out = Command::new(&tools.java)
        .args(["-cp", &run_cp, "KtDriverKt"])
        .output()
        .unwrap();
    assert!(
        run_out.status.success()
            && String::from_utf8_lossy(&run_out.stdout).trim() == "KT_JVM_DRIVER_OK",
        "KtDriver failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run_out.stdout),
        String::from_utf8_lossy(&run_out.stderr)
    );

    // 2. dlopen the hostless `Cdylib` directly in C (passing NULL platform, proving hostless
    //    `exact_library_kotlin` self-bootstraps HotSpot + URLClassLoader!) and exercise:
    //    - `sumOrders(GOLDEN, 5.0)` -> Total(12.5, 1.0)
    //    - `echoOrders` zero-copy passback reusing the exact same handle & data address + `drop_view`
    //    - `checkCode`: DirectError(42) -> 42, uncaught IllegalStateException -> -2
    //    - Session turns: `notes()` -> `EXACT_ANSWER_VIEW`, `crash()` -> turn failure code 1.
    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    let c_driver = dir.path().join("c_driver.c");
    fs::write(
        &c_driver,
        format!(
            r#"#include "exact_library.h"
#include "exact_app.h"
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *ctx, uint64_t opening) {{ (void)ctx; (void)opening; }}

int main(void) {{
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ printf("dlopen failed: %s\n", dlerror()); return 1; }}
    exact_library_entry *entry = (exact_library_entry *)dlsym(h, "exact_library_kotlin");
    if (!entry) {{ puts("dlsym failed"); return 2; }}
    exact_platform plat = {{ NULL, NULL }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->function_count != 3u || !lib->drop_view) {{ puts("bad lib"); return 3; }}

    exact_direct_fn sum_fn = (exact_direct_fn)lib->functions[0];
    exact_direct_arg sum_args[2];
    sum_args[0].view = (exact_view){{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    sum_args[1].number = 5.0;
    uint8_t total_out[16] = {{0}};
    if (sum_fn(sum_args, total_out) != 0) {{ puts("sumOrders failed"); return 4; }}
    double amount = 0.0, count = 0.0;
    memcpy(&amount, total_out, 8);
    memcpy(&count, total_out + 8, 8);
    if (amount != 12.5 || count != 1.0) {{ printf("sumOrders %f %f\n", amount, count); return 5; }}

    exact_direct_fn echo_fn = (exact_direct_fn)lib->functions[1];
    exact_direct_arg in1;
    in1.view = (exact_view){{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    exact_view echoed1 = {{0}};
    if (echo_fn(&in1, &echoed1) != 0 || echoed1.handle == 0 || echoed1.bytes.length != sizeof(GOLDEN)) {{
        puts("echo1 failed"); return 6;
    }}
    exact_direct_arg in2;
    in2.view = echoed1;
    exact_view echoed2 = {{0}};
    if (echo_fn(&in2, &echoed2) != 0 || echoed2.handle != echoed1.handle || echoed2.bytes.data != echoed1.bytes.data) {{
        puts("echo2 did not reuse handle/data with zero copy"); return 7;
    }}
    lib->drop_view(echoed1.handle);
    lib->drop_view(echoed2.handle);

    exact_direct_fn check_fn = (exact_direct_fn)lib->functions[2];
    exact_direct_arg a_ok; a_ok.number = 3.0;
    double out_v = 0.0;
    if (check_fn(&a_ok, &out_v) != 0 || out_v != 6.0) {{ puts("checkCode ok"); return 8; }}
    exact_direct_arg a_42; a_42.number = -1.0;
    if (check_fn(&a_42, &out_v) != 42) {{ puts("checkCode 42"); return 9; }}
    exact_direct_arg a_err; a_err.number = 0.0;
    if (check_fn(&a_err, &out_v) != -2) {{ puts("checkCode generic"); return 10; }}

    exact_host host = {{ 1u, NULL, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) {{ puts("open failed"); return 11; }}

    exact_buf open_ev; exact_buf_init(&open_ev);
    exact_val_w_list(&open_ev, 1u);
    exact_val_w_list(&open_ev, 2u);
    exact_val_w_f64(&open_ev, (double)EXACT_OPENED);
    exact_val_w_bool(&open_ev, false);
    exact_batch ev1 = {{ {{ open_ev.data, open_ev.len }}, NULL, 0u }};
    exact_batch w1 = {{0}};
    if (lib->turn(inst, &ev1, &w1) != 0) {{ puts("open turn"); return 12; }}
    lib->release(inst);
    exact_buf_free(&open_ev);

    exact_buf notes_ev; exact_buf_init(&notes_ev);
    exact_val_w_list(&notes_ev, 1u);
    exact_val_w_list(&notes_ev, 5u);
    exact_val_w_f64(&notes_ev, (double)EXACT_CALL);
    exact_val_w_f64(&notes_ev, 1.0);
    exact_val_w_str(&notes_ev, exact_str_lit("notes"));
    exact_val_w_list(&notes_ev, 0u);
    exact_val_w_list(&notes_ev, 0u);
    exact_batch ev2 = {{ {{ notes_ev.data, notes_ev.len }}, NULL, 0u }};
    exact_batch w2 = {{0}};
    if (lib->turn(inst, &ev2, &w2) != 0 || w2.view_count != 1u || w2.views[0].handle == 0) {{
        puts("notes turn failed"); return 13;
    }}
    lib->drop_view(w2.views[0].handle);
    lib->release(inst);
    exact_buf_free(&notes_ev);

    exact_buf crash_ev; exact_buf_init(&crash_ev);
    exact_val_w_list(&crash_ev, 1u);
    exact_val_w_list(&crash_ev, 5u);
    exact_val_w_f64(&crash_ev, (double)EXACT_CALL);
    exact_val_w_f64(&crash_ev, 2.0);
    exact_val_w_str(&crash_ev, exact_str_lit("crash"));
    exact_val_w_list(&crash_ev, 0u);
    exact_val_w_list(&crash_ev, 0u);
    exact_batch ev3 = {{ {{ crash_ev.data, crash_ev.len }}, NULL, 0u }};
    exact_batch w3 = {{0}};
    if (lib->turn(inst, &ev3, &w3) == 0) {{ puts("crash returned 0"); return 14; }}
    exact_buf_free(&crash_ev);

    lib->close(inst);
    printf("KT_HOSTLESS_DRIVER_OK\n");
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let c_bin = dir.path().join("c_driver");
    let cc_out = Command::new("clang")
        .args(["-std=c11", "-I"])
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg(&c_driver)
        .arg("-o")
        .arg(&c_bin)
        .output()
        .unwrap();
    assert!(
        cc_out.status.success(),
        "C driver compile failed:\n{}",
        String::from_utf8_lossy(&cc_out.stderr)
    );
    let c_run = Command::new(&c_bin).output().unwrap();
    assert!(
        c_run.status.success()
            && String::from_utf8_lossy(&c_run.stdout).trim() == "KT_HOSTLESS_DRIVER_OK",
        "C hostless driver failed ({:?}):\nstdout: {}\nstderr: {}",
        c_run.status.code(),
        String::from_utf8_lossy(&c_run.stdout),
        String::from_utf8_lossy(&c_run.stderr)
    );
}

#[test]
fn kotlin_check_catches_signature_errors_and_builds_wasm_direct() {
    if !crate::test_compiler(Language::Kotlin) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.ktcheck","name":"KtCheck"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), TEST_CONTRACT).unwrap();
    fs::write(app.join("app.kt"), TEST_APP_KT).unwrap();

    let plans = build_kotlin_test_plans();
    let work = dir.path().join("work");
    let target = host_target();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false)
        .expect("valid app.kt must pass check_all");

    // Also compile typed + direct app.kt to Kotlin/Wasm when kotlinc-js is present.
    if crate::check_kotlin_wasm_tools().is_ok() {
        let wasm_pkg = Package {
            app: &app,
            root: repo_root(),
            work: &work,
            target: "wasm32-unknown-unknown",
            crate_type: CrateType::Cdylib,
            env: &[],
            plans: Some(&plans),
        };
        let wasm = wasm_pkg.build_lang(Language::Kotlin, false).unwrap();
        assert!(fs::read(&wasm.library).unwrap().starts_with(b"\0asm"));
    }

    // Wrong return type (`String` instead of `Table<Note>`) must fail `check_all`.
    fs::write(
        app.join("app.kt"),
        TEST_APP_KT
            .replace("fun notes(): Table<Note>", "fun notes(): String")
            .replace("return b.finish()", "return \"wrong\""),
    )
    .unwrap();
    let err = pkg
        .check_all(false)
        .expect_err("wrong return type in app.kt must fail check_all");
    assert!(err.contains("check app.kt:"), "{err}");
}
