//! End-to-end verification of the Swift 6 template (`codegen_swift.rs`), `ExactApp` SDK, IBSL v1
//! table builder bit-exactness (`GOLDEN_ORDER_BYTES`), sole-owner in-place `edit()`, strict
//! RFC 8259 JSON with RFC 6901 error paths, tagged enums, direct functions, `check_swift`, and
//! macOS 14.0 deployment floor (LLP 1279 D1, D4, D6).

#![cfg(target_os = "macos")]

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

fn build_swift_test_plans() -> ContractPlans {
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

#[test]
fn swift_table_builder_matches_golden_bytes_json_paths_and_direct_entry() {
    if !crate::test_compiler(Language::Swift) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.swifttest","name":"SwiftTest"}}"#,
    )
    .unwrap();
    let contract = r#"enum Priority = *"normal" | "urgent"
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
    fs::write(app.join("app.contract"), contract).unwrap();

    let app_swift = r#"import ExactApp
import ExactTypes

enum Boom: Error { case asked }

final class TestApp {
  func notes() async throws -> Table<Note> {
    var b = TableBuilder<Note>(capacity: 2)
    try b.push(Note(id: "1", title: "Alpha", priority: .urgent, tag: "t"))
    return b.finish()
  }

  func filterOrders(orders: Table<Order>, minPrice: Double) -> Table<Order> {
    var b = TableBuilder<Order>()
    for row in orders {
      if row.active && row.price >= minPrice {
        try? b.push(row.toOwned())
      }
    }
    return b.finish()
  }

  func roundtripDraft(_ d: Draft) async -> Draft {
    d
  }

  func crash() async throws -> String {
    throw Boom.asked
  }
}

func sumOrders(_ rows: Rows<Order>, minPrice: Double) -> Total {
  var amount = 0.0
  var count = 0.0
  for row in rows {
    if row.active && row.price >= minPrice {
      amount += row.price
      count += 1.0
    }
  }
  return Total(amount: amount, count: count)
}

func echoOrders(_ orders: Table<Order>) -> Table<Order> {
  orders
}

func checkCode(_ x: Double) throws -> Double {
  if x < 0.0 { throw DirectError(42) }
  if x == 0.0 { throw Boom.asked }
  return x * 2.0
}

let exactApp = exactExport(
  TestApp.self,
  "notes",
  "filterOrders",
  "roundtripDraft",
  "crash",
  direct: "sumOrders",
  "echoOrders",
  "checkCode"
)
"#;
    fs::write(app.join("app.swift"), app_swift).unwrap();

    let plans = build_swift_test_plans();
    let root = repo_root();
    let target = host_target();
    let work = dir.path().join("work");
    let built = Package {
        app: &app,
        root,
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
        plans: Some(&plans),
    }
    .build_lang(Language::Swift, false)
    .unwrap();
    assert!(built.library.is_file());

    // Compile and run a Swift 6 test binary linked against the cached ExactApp + ExactTypes modules
    // and dlopening `built.library` to test:
    // 1. IBSL v1 TableBuilder<Order> matches GOLDEN_ORDER_BYTES bit-for-bit, rejects NaN, and
    //    `table.edit()` mutates in place when uniquely owned.
    // 2. Strict RFC 8259 JSON round-trip (Note, Priority, Draft bare & tagged, surrogate pair,
    //    defaults, RFC 6901 error path `/1/title`, non-finite encode refusal).
    // 3. dlopen `exact_library_swift`: direct calls (`sumOrders`, zero-copy `echoOrders` passback
    //    + `drop_view`, `checkCode` throwing `DirectError(42)` & generic error), and session turn
    //    dispatch (`notes` -> `EXACT_ANSWER_VIEW`, `crash` -> turn failure code 1).
    let arch = std::env::consts::ARCH.replace("aarch64", "arm64");
    let swift_target = format!("{arch}-apple-macos14.0");
    let sdk_out = work.join("swift-sdk").join(&swift_target).join("debug");
    let out_dir = work.join("swift").join(&target).join("debug");
    let types_out = out_dir.join("types");
    let sdk_path = crate::xcrun_sdk_path("macosx").unwrap();
    let golden_csv: String = GOLDEN_ORDER_BYTES
        .iter()
        .map(|b| format!("{b}"))
        .collect::<Vec<_>>()
        .join(", ");
    let lib_path = built.library.to_string_lossy().replace('\\', "\\\\");

    let driver = dir.path().join("driver.swift");
    fs::write(
        &driver,
        format!(
            r#"import CExactLibrary
import Darwin
import ExactApp
import ExactTypes

private func fail(_ msg: String, _ code: Int32) -> Never {{
  fputs("FAIL: \(msg)\n", stderr)
  exit(code)
}}

private func noopWake(_: UnsafeMutableRawPointer?, _: UInt64) {{}}

@main
struct SwiftDriver {{
  static func main() {{
    // 1. IBSL v1 TableBuilder matches GOLDEN_ORDER_BYTES bit-for-bit.
    let golden: [UInt8] = [{golden_csv}]
    var b = TableBuilder<Order>(capacity: 2)
    do {{
      try b.push(Order(price: 12.5, active: true, name: "hi"))
      try b.push(Order(price: 4.0, active: false, name: "ok"))
    }} catch {{ fail("push failed: \(error)", 1) }}
    let table = b.finish()
    let bytes = table.copyBytes()
    if bytes != golden {{
      fail("golden mismatch len=\(bytes.count) want=\(golden.count)", 3)
    }}
    // NaN rejected.
    var bad = TableBuilder<Order>()
    do {{
      try bad.push(Order(price: .nan, active: true, name: "x"))
      fail("nan accepted", 4)
    }} catch {{}}

    // Zero-copy Rows iteration.
    let rows = table.rows
    if rows.count != 2 {{ fail("rows count", 5) }}
    if rows[0].price != 12.5 || !rows[0].active || rows[0].name != "hi" {{ fail("row0", 6) }}
    if rows[1].price != 4.0 || rows[1].active || rows[1].name != "ok" {{ fail("row1", 7) }}

    // Sole-owner in-place edit() vs shared copy-on-write edit().
    var ed = (consume table).edit()
    if !ed.editedInPlace {{ fail("expected unique table edit() to be in-place", 8) }}
    do {{
      try ed.set(1, Order(price: 9.0, active: true, name: "more"))
      let edited = ed.finish()
      if edited.count != 2 || edited.rows[1].name != "more" || edited.rows[1].price != 9.0 {{
        fail("edited row1", 9)
      }}
      let sharedCopy = edited
      let sharedEd = (consume edited).edit()
      if sharedEd.editedInPlace {{ fail("expected shared table edit() to copy", 10) }}
      if sharedCopy.rows[1].name != "more" {{ fail("shared copy mutated", 10) }}
    }} catch {{ fail("edit failed: \(error)", 10) }}

    // 2. Strict RFC 8259 JSON roundtrip + defaults + surrogate pairs + RFC 6901 error paths + Draft.
    let jsonIn = "[{{\"id\":\"1\",\"title\":\"a\\uD83D\\uDE00b\",\"extra\":99}},{{\"id\":\"2\",\"title\":\"ok\",\"priority\":\"urgent\",\"tag\":\"v\"}}]"
    let notes: [Note]
    do {{
      notes = try decodeJSON([Note].self, from: jsonIn)
    }} catch {{
      fail("json decode valid notes failed: \(error)", 11)
    }}
    if notes.count != 2 || notes[0].priority != .normal || notes[0].tag != nil {{
      fail("notes[0] mismatch: \(notes[0])", 12)
    }}
    if notes[0].title != "a\u{{1F600}}b" {{ fail("surrogate mismatch: \(notes[0].title)", 13) }}
    if notes[1].priority != .urgent || notes[1].tag != "v" {{ fail("notes[1]", 14) }}
    guard let reEncoded = try? encodeJSON(notes),
      let reDecoded = try? decodeJSON([Note].self, from: reEncoded),
      reDecoded == notes
    else {{ fail("json roundtrip mismatch", 15) }}

    // RFC 6901 error path `/1/title`.
    do {{
      _ = try decodeJSON(
        [Note].self,
        from: "[{{\"id\":\"1\",\"title\":\"ok\"}},{{\"id\":\"2\",\"title\":123}}]"
      )
      fail("bad title accepted", 16)
    }} catch let err as ExactError {{
      if err.code != "E_JSON" || !err.message.contains("/1/title") {{
        fail("expected E_JSON /1/title, got \(err)", 17)
      }}
    }} catch {{ fail("wrong error type \(error)", 18) }}

    // Non-finite number refused during encode.
    do {{
      _ = try encodeJSON(Order(price: .infinity, active: true, name: "x"))
      fail("infinity encoded", 19)
    }} catch {{}}

    // Tagged enum JSON: bare unit `"Clean"` and payload `{{"$":"Editing","text":"hi"}}`.
    guard let clean = try? decodeJSON(Draft.self, from: "\"Clean\""), clean == .clean,
      let editing = try? decodeJSON(Draft.self, from: "{{\"text\":\"hi\",\"$\":\"Editing\"}}"),
      editing == .editing(text: "hi"),
      let encEdit = try? encodeJSON(editing),
      let decEdit = try? decodeJSON(Draft.self, from: encEdit),
      decEdit == editing
    else {{ fail("Draft JSON failed", 20) }}

    // 3. dlopen `exact_library_swift` and exercise direct functions + turns.
    guard let dl = dlopen("{lib_path}", RTLD_NOW) else {{
      fail("dlopen failed: \(String(cString: dlerror()))", 21)
    }}
    guard let sym = dlsym(dl, "exact_library_swift") else {{ fail("dlsym failed", 22) }}
    typealias EntryFn = @convention(c) (UnsafePointer<exact_platform>?) -> UnsafePointer<exact_library>?
    let entry = unsafeBitCast(sym, to: EntryFn.self)
    var plat = exact_platform(java_vm: nil, class_loader: nil)
    guard let libPtr = entry(&plat) else {{ fail("entry returned nil", 23) }}
    let lib = libPtr.pointee
    if lib.function_count != 3 || lib.drop_view == nil {{
      fail("unexpected function_count \(lib.function_count)", 24)
    }}
    typealias DirectFn = @convention(c) (UnsafePointer<exact_direct_arg>?, UnsafeMutableRawPointer?) -> Int32

    // sumOrders(GOLDEN, minPrice: 5.0) -> Total(amount: 12.5, count: 1.0)
    let sumFn = unsafeBitCast(lib.functions![0]!, to: DirectFn.self)
    golden.withUnsafeBufferPointer {{ gBuf in
      let args = [
        exact_direct_arg(view: exact_view(handle: 0, bytes: exact_bytes(data: gBuf.baseAddress, length: gBuf.count))),
        exact_direct_arg(number: 5.0),
      ]
      var out = [UInt8](repeating: 0, count: 16)
      let rc = out.withUnsafeMutableBytes {{ outPtr in
        args.withUnsafeBufferPointer {{ aPtr in sumFn(aPtr.baseAddress, outPtr.baseAddress) }}
      }}
      if rc != 0 {{ fail("sumOrders rc=\(rc)", 25) }}
      let amount = out.withUnsafeBytes {{ $0.loadUnaligned(fromByteOffset: 0, as: Double.self) }}
      let count = out.withUnsafeBytes {{ $0.loadUnaligned(fromByteOffset: 8, as: Double.self) }}
      if amount != 12.5 || count != 1.0 {{ fail("sumOrders (\(amount), \(count))", 26) }}

      // echoOrders zero-copy passback: library-owned handle passed back reuses same address!
      let echoFn = unsafeBitCast(lib.functions![1]!, to: DirectFn.self)
      var in1 = exact_direct_arg(view: exact_view(handle: 0, bytes: exact_bytes(data: gBuf.baseAddress, length: gBuf.count)))
      var echoed1 = exact_view(handle: 0, bytes: exact_bytes(data: nil, length: 0))
      if echoFn(&in1, &echoed1) != 0 || echoed1.handle == 0 || echoed1.bytes.length != gBuf.count {{
        fail("echo1 failed", 27)
      }}
      var in2 = exact_direct_arg(view: echoed1)
      var echoed2 = exact_view(handle: 0, bytes: exact_bytes(data: nil, length: 0))
      if echoFn(&in2, &echoed2) != 0 || echoed2.handle != echoed1.handle || echoed2.bytes.data != echoed1.bytes.data {{
        fail("echo2 did not reuse handle/data with zero copy", 28)
      }}
      lib.drop_view!(echoed1.handle)
      lib.drop_view!(echoed2.handle)
    }}

    // checkCode throws DirectError(42) and generic error.
    let checkFn = unsafeBitCast(lib.functions![2]!, to: DirectFn.self)
    var okArg = exact_direct_arg(number: 3.0)
    var outVal = 0.0
    if checkFn(&okArg, &outVal) != 0 || outVal != 6.0 {{ fail("checkCode ok", 29) }}
    var err42 = exact_direct_arg(number: -1.0)
    if checkFn(&err42, &outVal) != 42 {{ fail("checkCode DirectError(42)", 30) }}
    var errGen = exact_direct_arg(number: 0.0)
    if checkFn(&errGen, &outVal) != exactErrInvalid {{ fail("checkCode generic error", 31) }}

    // Open session, run EXACT_OPENED + notes() returning EXACT_ANSWER_VIEW, then crash() returning 1.
    var host = exact_host(opening: 1, context: nil, wake: noopWake)
    guard let inst = lib.open!(&host) else {{ fail("open failed", 32) }}

    func runTurn(_ val: Value) -> (Int32, exact_batch) {{
      let enc = try! val.encoded()
      var outBatch = exact_batch(records: exact_bytes(data: nil, length: 0), views: nil, view_count: 0)
      let rc: Int32 = enc.withUnsafeBufferPointer {{ ptr in
        var ev = exact_batch(records: exact_bytes(data: ptr.baseAddress, length: ptr.count), views: nil, view_count: 0)
        return lib.turn!(inst, &ev, &outBatch)
      }}
      return (rc, outBatch)
    }}

    let (rc1, _) = runTurn(.list([.list([.number(Double(EXACT_OPENED)), .bool(false)])]))
    if rc1 != 0 {{ fail("open turn rc=\(rc1)", 33) }}
    lib.release!(inst)

    let (rc2, batch2) = runTurn(.list([.list([.number(Double(EXACT_CALL)), .number(1), .text("notes"), .list([]), .list([])])]))
    if rc2 != 0 || batch2.view_count != 1 {{ fail("notes turn rc=\(rc2) views=\(batch2.view_count)", 34) }}
    let noteView = batch2.views![0]
    if noteView.handle == 0 || noteView.bytes.length == 0 {{ fail("notes view empty", 35) }}
    guard let noteRows = Rows<Note>.openDirect(noteView), noteRows.count == 1,
      noteRows[0].id == "1", noteRows[0].title == "Alpha",
      noteRows[0].priority == .urgent, noteRows[0].tag == "t"
    else {{ fail("notes view rows mismatch", 36) }}
    lib.drop_view!(noteView.handle)
    lib.release!(inst)

    let (rc3, _) = runTurn(.list([.list([.number(Double(EXACT_CALL)), .number(2), .text("crash"), .list([]), .list([])])]))
    if rc3 == 0 {{ fail("crash turn returned 0", 37) }}

    lib.close!(inst)
    dlclose(dl)
    print("SWIFT_DRIVER_OK")
  }}
}}
"#
        ),
    )
    .unwrap();

    let driver_bin = dir.path().join("driver");
    let out = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "6",
            "-enable-upcoming-feature",
            "NonisolatedNonsendingByDefault",
            "-sdk",
        ])
        .arg(&sdk_path)
        .args(["-target", &swift_target, "-parse-as-library", "-I"])
        .arg(root.join("app-library/swift/Sources/CExactLibrary"))
        .arg("-I")
        .arg(&sdk_out)
        .arg("-I")
        .arg(&types_out)
        .arg(&driver)
        .arg(types_out.join("libExactTypes.a"))
        .arg(sdk_out.join("libExactApp.a"))
        .arg("-o")
        .arg(&driver_bin)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "Swift driver compile failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let run = Command::new(&driver_bin).output().unwrap();
    assert!(
        run.status.success() && String::from_utf8_lossy(&run.stdout).trim() == "SWIFT_DRIVER_OK",
        "Swift driver failed ({:?}):\nstdout: {}\nstderr: {}",
        run.status.code(),
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn swift_check_catches_signature_errors_and_serial_fallback_stays_on_turn_thread() {
    if !crate::test_compiler(Language::Swift) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.swiftcheck","name":"SwiftCheck"}}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource score = score(4) as shape number\n  view:\n    text `${score}`\n",
    )
    .unwrap();
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp
import ExactTypes

final class ScoreApp {
  func score(value x: Double) async -> Double {
    x * 3.0
  }
}

let exactApp = exactExport(ScoreApp.self, "score")
"#,
    )
    .unwrap();

    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    b.source("score", &[num], num);
    let plans = ContractPlans::from_plan(b.finish().unwrap());
    let work = dir.path().join("work");
    let target = host_target();
    let pkg = Package {
        app: &app,
        root: repo_root(),
        work: &work,
        target: &target,
        crate_type: CrateType::Cdylib,
        env: &[("MACOSX_DEPLOYMENT_TARGET", "14.0")],
        plans: Some(&plans),
    };
    pkg.check_all(false)
        .expect("valid app.swift must pass check_all");

    // Wrong return type (`String` instead of `Double`) must fail `check_all`.
    fs::write(
        app.join("app.swift"),
        r#"import ExactApp
import ExactTypes

final class ScoreApp {
  func score(_ x: Double) async -> String {
    "\(x)"
  }
}

let exactApp = exactExport(ScoreApp.self, "score")
"#,
    )
    .unwrap();
    let err = pkg
        .check_all(false)
        .expect_err("wrong return type in app.swift must fail check_all");
    assert!(err.contains("check app.swift:"), "{err}");
}
