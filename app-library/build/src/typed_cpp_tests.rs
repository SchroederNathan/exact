//! End-to-end verification of the C++20 template (`codegen_cpp.rs`), header-only C++20 SDK
//! (`exact_app.hpp`), IBSL v1 table builder bit-exactness (`GOLDEN_ORDER_BYTES`), strict RFC 8259
//! JSON with RFC 6901 error paths, uncaught exception barriers, direct functions, and `code.cpp`
//! configuration (LLP 1279 D1, D4, D6).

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

fn build_cpp_test_plans() -> ContractPlans {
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
    b.source("crash", &[], string);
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
fn cpp_table_builder_matches_golden_bytes_json_paths_and_exception_barrier() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.cpptest","name":"CppTest"}}"#,
    )
    .unwrap();
    let contract = r#"enum Priority = *"normal" | "urgent"
type Order = { price: number, active: bool, name: string }
type Note = { id: string, title: string, priority: Priority = "normal", tag: string? }
type Total = { amount: number, count: number }

component App:
  resource notes = notes() as shape Note[] else empty()
  resource crash = crash() as shape string else empty()
  view:
    text `${crash}`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();

    let app_cpp = r#"#include "exact_types.hpp"
#include <stdexcept>

struct TestApp {
    exact::Task<exact::Table<Note>> notes() {
        co_return co_await exact::TableBuilder<Note>().finish();
    }
    exact::Task<std::string> crash() {
        throw std::runtime_error("asked for");
    }
};

static Total sum_orders(exact::Rows<Order> rows, double min_price) {
    Total out{ 0.0, 0.0 };
    for (auto row : rows) {
        if (row.active() && row.price() >= min_price) {
            out.amount += row.price();
            out.count += 1.0;
        }
    }
    return out;
}

static exact::Table<Order> echo_orders(exact::Table<Order> orders) {
    return orders;
}

static double explode(double x) {
    if (x < 0.0) throw std::runtime_error("negative");
    return x * 2.0;
}

EXACT_EXPORT(TestApp, notes, crash);
EXACT_EXPORT_DIRECT(sum_orders, echo_orders, explode);
"#;
    fs::write(app.join("app.cpp"), app_cpp).unwrap();

    let plans = build_cpp_test_plans();
    let header = crate::cpp_types_source(&app, &plans).unwrap();
    let inc = dir.path().join("inc");
    fs::create_dir_all(&inc).unwrap();
    fs::write(inc.join("exact_types.hpp"), &header).unwrap();

    // Build app.cpp as host Cdylib so we also exercise the real exported `exact_library_cpp` entry!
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
    .build_lang(Language::Cpp, false)
    .unwrap();

    // Compile and run a native C++20 driver verifying:
    // 1. IBSL v1 TableBuilder matches GOLDEN_ORDER_BYTES bit-for-bit & rejects NaN.
    // 2. Strict RFC 8259 JSON round-trip + defaults + RFC 6901 error paths + duplicate key refusal.
    // 3. dlopen `exact_library_cpp`: direct call over GOLDEN_ORDER_BYTES, uncaught C++ exception
    //    in direct call returns EXACT_ERR_PANIC (-1), and uncaught C++ exception in coroutine turn
    //    returns non-zero without escaping across the C ABI.
    let driver = dir.path().join("driver.cpp");
    let expected_hex: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("0x{b:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        &driver,
        format!(
            r#"#include "exact_types.hpp"
#include <cmath>
#include <cstdio>
#include <cstring>
#include <dlfcn.h>

static const uint8_t GOLDEN[] = {{ {expected_hex} }};
static void noop_wake(void *, uint64_t) {{}}

int main() {{
    // 1. IBSL v1 TableBuilder matches GOLDEN_ORDER_BYTES bit-for-bit.
    exact::TableBuilder<Order> b(2);
    if (!b.push(Order{{ 12.5, true, "hi" }})) {{ std::puts("push0"); return 1; }}
    if (!b.push(Order{{ 4.0, false, "ok" }})) {{ std::puts("push1"); return 2; }}
    auto built = b.finish();
    if (!built) {{ std::puts("finish"); return 3; }}
    const auto &table = built.value();
    auto raw = table.raw_bytes();
    if (raw.length != sizeof(GOLDEN) || std::memcmp(raw.data, GOLDEN, sizeof(GOLDEN)) != 0) {{
        std::printf("golden mismatch len=%zu want=%zu\n", raw.length, sizeof(GOLDEN));
        return 4;
    }}
    exact::TableBuilder<Order> bad;
    if (bad.push(Order{{ NAN, true, "x" }})) {{ std::puts("nan accepted"); return 5; }}

    auto rows = table.rows();
    if (rows.size() != 2u) return 6;
    if (rows[0].price() != 12.5 || !rows[0].active() || rows[0].name() != "hi") return 7;
    if (rows[1].price() != 4.0 || rows[1].active() || rows[1].name() != "ok") return 8;

    // 2. Strict RFC 8259 JSON roundtrip + optional omission + RFC 6901 error paths + duplicate key refusal.
    auto parsed = exact::json::decode<std::vector<Note>>(
        R"([{{"id":"1","title":"a\uD83D\uDE00b","priority":"normal","extra":99}},{{"id":"2","title":"ok","priority":"urgent","tag":"v"}}])"
    );
    if (!parsed) {{ std::printf("json ok failed: %s\n", parsed.error().message().c_str()); return 9; }}
    const auto &ns = parsed.value();
    if (ns.size() != 2u || ns[0].priority != Priority::Normal || ns[0].tag.has_value()) return 10;
    if (ns[0].title != "a\xf0\x9f\x98\x80" "b") return 11;
    if (ns[1].priority != Priority::Urgent || !ns[1].tag || *ns[1].tag != "v") return 12;

    auto bad_path = exact::json::decode<std::vector<Note>>(
        R"([{{"id":"1","title":"ok","priority":"normal"}},{{"id":"2","title":123,"priority":"normal"}}])"
    );
    if (bad_path || bad_path.error().code_str() != "E_JSON"
        || bad_path.error().message().find("/1/title") == std::string::npos) {{
        std::printf("expected /1/title error, got: %s\n", bad_path.error().message().c_str());
        return 13;
    }}
    auto dup = exact::json::decode<Note>(R"({{"id":"1","id":"2","title":"x"}})");
    if (dup) {{ std::puts("dup accepted"); return 14; }}
    auto enc_nan = exact::json::encode(Order{{ INFINITY, true, "x" }});
    if (enc_nan) {{ std::puts("inf encoded"); return 15; }}

    // 3. dlopen `exact_library_cpp` and verify direct calls & uncaught exception barriers.
    void *h = dlopen("{lib_path}", RTLD_NOW);
    if (!h) {{ std::printf("dlopen failed: %s\n", dlerror()); return 16; }}
    auto *entry = reinterpret_cast<exact_library_entry *>(dlsym(h, "exact_library_cpp"));
    if (!entry) {{ std::puts("dlsym failed"); return 17; }}
    exact_platform plat{{ nullptr, nullptr }};
    const exact_library *lib = entry(&plat);
    if (!lib || lib->function_count != 3u || !lib->drop_view) return 18;

    auto sum_fn = reinterpret_cast<exact_direct_fn>(const_cast<void *>(lib->functions[0]));
    exact_direct_arg sum_args[2];
    sum_args[0].view = exact_view{{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    sum_args[1].number = 5.0;
    uint8_t total_out[16] = {{}};
    if (sum_fn(sum_args, total_out) != 0) return 19;
    double amount = 0.0, count = 0.0;
    std::memcpy(&amount, total_out + 0, 8u);
    std::memcpy(&count, total_out + 8, 8u);
    if (amount != 12.5 || count != 1.0) return 20;

    // Direct function taking & returning Table<Order> with zero-copy passback + drop_view.
    auto echo_fn = reinterpret_cast<exact_direct_fn>(const_cast<void *>(lib->functions[1]));
    exact_direct_arg echo_in;
    echo_in.view = exact_view{{ 0u, {{ GOLDEN, sizeof(GOLDEN) }} }};
    exact_view echoed1{{}};
    if (echo_fn(&echo_in, &echoed1) != 0 || echoed1.handle == 0 || echoed1.bytes.length != sizeof(GOLDEN)) return 29;
    // Pass the library-owned handle back in: must reuse the exact same buffer address with zero copy!
    exact_direct_arg echo_in2;
    echo_in2.view = echoed1;
    exact_view echoed2{{}};
    if (echo_fn(&echo_in2, &echoed2) != 0 || echoed2.handle != echoed1.handle || echoed2.bytes.data != echoed1.bytes.data) return 30;
    lib->drop_view(echoed1.handle);
    lib->drop_view(echoed2.handle);

    auto explode_fn = reinterpret_cast<exact_direct_fn>(const_cast<void *>(lib->functions[2]));
    exact_direct_arg ok_arg; ok_arg.number = 3.0;
    double f_out = 0.0;
    if (explode_fn(&ok_arg, &f_out) != 0 || f_out != 6.0) return 21;
    exact_direct_arg bad_arg; bad_arg.number = -1.0;
    if (explode_fn(&bad_arg, &f_out) != EXACT_ERR_PANIC) return 22;

    exact_host host{{ 1u, nullptr, noop_wake }};
    void *inst = lib->open(&host);
    if (!inst) return 23;

    exact_buf open_ev; exact_buf_init(&open_ev);
    exact_val_w_list(&open_ev, 7u);
    exact_val_w_list(&open_ev, 2u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_OPENED));
    exact_val_w_bool(&open_ev, false);
    // Unsolicited service events and a future unknown event kind must be ignored cleanly.
    exact_val_w_list(&open_ev, 6u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_CLOCK));
    exact_val_w_f64(&open_ev, 1700000000.0);
    exact_val_w_f64(&open_ev, 0.0);
    exact_val_w_f64(&open_ev, 1.0);
    exact_val_w_f64(&open_ev, 0.0);
    exact_val_w_list(&open_ev, 8u);
    for (int i = 0; i < 8; i++) exact_val_w_f64(&open_ev, static_cast<double>(i));
    exact_val_w_list(&open_ev, 3u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_LIFE));
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_LIFE_BACKGROUND));
    exact_val_w_f64(&open_ev, 0.0);
    exact_val_w_list(&open_ev, 7u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_SECRET_RESULT));
    exact_val_w_f64(&open_ev, 91.0);
    exact_val_w_bool(&open_ev, true);
    exact_val_w_none(&open_ev);
    exact_val_w_bool(&open_ev, false);
    exact_val_w_cstr(&open_ev, "");
    exact_val_w_cstr(&open_ev, "");
    exact_val_w_list(&open_ev, 7u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_FILE_RESULT));
    exact_val_w_f64(&open_ev, 92.0);
    exact_val_w_bool(&open_ev, false);
    exact_val_w_none(&open_ev);
    exact_val_w_unit(&open_ev);
    exact_val_w_cstr(&open_ev, "E_UNSUPPORTED");
    exact_val_w_cstr(&open_ev, "ignored");
    exact_val_w_list(&open_ev, 6u);
    exact_val_w_f64(&open_ev, static_cast<double>(EXACT_BG_RESULT));
    exact_val_w_f64(&open_ev, 93.0);
    exact_val_w_bool(&open_ev, true);
    exact_val_w_unit(&open_ev);
    exact_val_w_cstr(&open_ev, "");
    exact_val_w_cstr(&open_ev, "");
    exact_val_w_list(&open_ev, 3u);
    exact_val_w_f64(&open_ev, 99.0);
    exact_val_w_cstr(&open_ev, "future-host-reply");
    exact_val_w_list(&open_ev, 2u);
    exact_val_w_f64(&open_ev, 1.0);
    exact_val_w_bool(&open_ev, true);
    exact_batch ev1{{ {{ open_ev.data, open_ev.len }}, nullptr, 0u }};
    exact_batch w1{{}};
    if (lib->turn(inst, &ev1, &w1) != 0) return 24;
    lib->release(inst);
    exact_buf_free(&open_ev);

    // A normal source call still answers after unsolicited service and unknown host replies.
    exact_buf notes_ev; exact_buf_init(&notes_ev);
    exact_val_w_list(&notes_ev, 1u);
    exact_val_w_list(&notes_ev, 5u);
    exact_val_w_f64(&notes_ev, static_cast<double>(EXACT_CALL));
    exact_val_w_f64(&notes_ev, 7.0);
    exact_val_w_str(&notes_ev, exact_str_lit("notes"));
    exact_val_w_list(&notes_ev, 0u);
    exact_val_w_list(&notes_ev, 0u);
    exact_batch ev_notes{{ {{ notes_ev.data, notes_ev.len }}, nullptr, 0u }};
    exact_batch w_notes{{}};
    if (lib->turn(inst, &ev_notes, &w_notes) != 0 || w_notes.records.length == 0) return 31;
    lib->release(inst);
    exact_buf_free(&notes_ev);

    exact_buf crash_ev; exact_buf_init(&crash_ev);
    exact_val_w_list(&crash_ev, 1u);
    exact_val_w_list(&crash_ev, 5u);
    exact_val_w_f64(&crash_ev, static_cast<double>(EXACT_CALL));
    exact_val_w_f64(&crash_ev, 1.0);
    exact_val_w_str(&crash_ev, exact_str_lit("crash"));
    exact_val_w_list(&crash_ev, 0u);
    exact_val_w_list(&crash_ev, 0u);
    exact_batch ev2{{ {{ crash_ev.data, crash_ev.len }}, nullptr, 0u }};
    exact_batch w2{{}};
    if (lib->turn(inst, &ev2, &w2) == 0) {{ std::puts("crash returned 0"); return 25; }}
    exact_buf_free(&crash_ev);

    lib->close(inst);
    dlclose(h);
    return 0;
}}
"#
        ),
    )
    .unwrap();

    let bin = dir.path().join("driver");
    let out = Command::new("clang++")
        .args(["-std=c++20", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&inc)
        .arg("-I")
        .arg(root.join("app-library/abi/include"))
        .arg("-I")
        .arg(root.join("app-library/c"))
        .arg("-I")
        .arg(root.join("app-library/cpp"))
        .arg(&driver)
        .arg("-o")
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "driver compile failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&bin).output().unwrap();
    assert!(
        run.status.success(),
        "driver failed ({:?}):\n{}\n{}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn cpp_check_catches_signature_errors_and_code_cpp_compiles_siblings_archives_and_flags() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("inc")).unwrap();
    fs::create_dir_all(app.join("lib")).unwrap();

    let lib_src = dir.path().join("bonus.cpp");
    let lib_obj = dir.path().join("bonus.o");
    fs::write(
        &lib_src,
        "extern \"C\" double exact_cpp_bonus() { return 5.0; }\n",
    )
    .unwrap();
    let target = host_target();
    let st = Command::new("clang++")
        .args(["-std=c++20", "-fPIC", "-c"])
        .arg(&lib_src)
        .arg("-o")
        .arg(&lib_obj)
        .status()
        .unwrap();
    assert!(st.success());
    let st = Command::new("ar")
        .args(["rcs"])
        .arg(app.join("lib/libbonus.a"))
        .arg(&lib_obj)
        .status()
        .unwrap();
    assert!(st.success());

    fs::write(
        app.join("inc/helper.hpp"),
        "#pragma once\ndouble helper_scale(double x);\nextern \"C\" double exact_cpp_bonus();\n",
    )
    .unwrap();
    fs::write(
        app.join("helper.cpp"),
        "#include \"helper.hpp\"\ndouble helper_scale(double x) { return x * SCALE_FACTOR + exact_cpp_bonus(); }\n",
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
  "app": { "id": "dev.exact.codecpp", "name": "CodeCpp" },
  "code": {
    "cpp": {
      "sources": ["helper.cpp"],
      "includes": ["inc"],
      "libraries": ["lib/libbonus.a"],
      "flags": ["-DSCALE_FACTOR=3.0"]
    }
  }
}"#,
    )
    .unwrap();
    let contract = r#"component App:
  resource score = score(4) as shape number
  view:
    text `${score}`
"#;
    fs::write(app.join("app.contract"), contract).unwrap();
    fs::write(
        app.join("app.cpp"),
        r#"#include "exact_types.hpp"
#include "helper.hpp"

struct ScoreApp {
    exact::Task<double> score(double x) {
        co_return helper_scale(x);
    }
};

EXACT_EXPORT(ScoreApp, score);
"#,
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    b.source("score", &[num], num);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = dir.path().join("work");
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: Some(&plans),
    };
    pkg.check_all(false).unwrap();
    let built = pkg.build_lang(Language::Cpp, false).unwrap();
    assert!(built.library.is_file());

    // Wrong return type caught by check_all.
    fs::write(
        app.join("app.cpp"),
        r#"#include "exact_types.hpp"
struct ScoreApp {
    exact::Task<std::string> score(double x) { co_return std::to_string(x); }
};
EXACT_EXPORT(ScoreApp, score);
"#,
    )
    .unwrap();
    assert!(pkg.check_all(false).is_err());
}
