use super::*;
use crate::IbexAppCarrier;
use exact_engine_api::Reply;
use exact_js_api::direct::{ReturnField, TableColumn};
use exact_js_api::EngineConfig;
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_library_carrier::Library;
use exact_plan::builder::PlanBuilder;
use exact_plan::Value;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

fn col(name: &str, kind: TableScalar) -> TableColumn {
    TableColumn {
        name: name.into(),
        kind,
        nullable: false,
        variants: Vec::new(),
    }
}

fn rfield(name: &str, kind: ReturnScalar) -> ReturnField {
    ReturnField {
        name: name.into(),
        kind,
    }
}

fn order_schema() -> TableSchema {
    TableSchema {
        name: "Order".into(),
        columns: vec![
            col("price", TableScalar::F64),
            col("active", TableScalar::Bool),
            col("name", TableScalar::Str),
        ],
    }
}

fn best_spec() -> DirectFunction {
    DirectFunction {
        name: "best".into(),
        params: vec![
            DirectParam::Table(order_schema()),
            DirectParam::Number,
            DirectParam::Bool,
            DirectParam::String,
        ],
        ret: DirectReturn::Record {
            name: "Best".into(),
            fields: vec![
                rfield("total", ReturnScalar::Number),
                rfield("active", ReturnScalar::Bool),
            ],
        },
    }
}

fn fail_spec() -> DirectFunction {
    DirectFunction {
        name: "failCode".into(),
        params: vec![DirectParam::Number],
        ret: DirectReturn::Number,
    }
}

fn panic_spec() -> DirectFunction {
    DirectFunction {
        name: "willPanic".into(),
        params: vec![],
        ret: DirectReturn::Number,
    }
}

static SEEN_PTRS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static CALL_COUNT: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct BestResult {
    total: f64,
    active: u8,
}

unsafe extern "C" fn direct_best(args: *const abi::DirectArg, out: *mut c_void) -> i32 {
    let view = (*args).view;
    let idx = CALL_COUNT.fetch_add(1, Ordering::Relaxed);
    if idx < SEEN_PTRS.len() {
        SEEN_PTRS[idx].store(view.bytes.data as usize, Ordering::Relaxed);
    }
    let min_price = (*args.add(1)).number;
    let only_active = (*args.add(2)).boolean != 0;
    let tag_bytes = (*args.add(3)).bytes;
    let tag = if tag_bytes.length == 0 {
        ""
    } else {
        let slice = core::slice::from_raw_parts(tag_bytes.data, tag_bytes.length);
        match core::str::from_utf8(slice) {
            Ok(s) => s,
            Err(_) => return -22,
        }
    };
    let bytes = core::slice::from_raw_parts(view.bytes.data, view.bytes.length);
    let Ok(hdr) = exact_slab::Header::open(bytes, exact_slab::GOLDEN_ORDER_SCHEMA_ID, 24, false)
    else {
        return -22;
    };
    let pool = &bytes[hdr.pool_offset..hdr.pool_end];
    let mut total = 0.0f64;
    let mut any = false;
    for i in 0..hdr.row_count {
        let row = &bytes[hdr.rows_offset + i * 24..hdr.rows_offset + (i + 1) * 24];
        let price = exact_slab::read_f64(row, 0);
        let active = exact_slab::read_bool(row, 8);
        let (s, e) = exact_slab::read_str_range(row, 12).unwrap();
        let name = core::str::from_utf8_unchecked(&pool[s..e]);
        if (!only_active || active)
            && price >= min_price
            && (tag.is_empty() || name.starts_with(tag))
        {
            total += price;
            any = true;
        }
    }
    out.cast::<BestResult>().write(BestResult {
        total,
        active: u8::from(any),
    });
    0
}

unsafe extern "C" fn direct_fail(args: *const abi::DirectArg, _out: *mut c_void) -> i32 {
    (*args).number as i32
}

unsafe extern "C" fn direct_panic(_args: *const abi::DirectArg, _out: *mut c_void) -> i32 {
    match std::panic::catch_unwind(|| panic!("simulated panic inside direct function")) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn noop_open(_: *const abi::Host) -> *mut c_void {
    core::ptr::null_mut()
}
unsafe extern "C" fn noop_turn(_: *mut c_void, _: *const abi::Batch, _: *mut abi::Batch) -> i32 {
    0
}
unsafe extern "C" fn noop_release(_: *mut c_void) {}
unsafe extern "C" fn noop_close(_: *mut c_void) {}

fn make_library(entries: Vec<(String, String, *const c_void)>) -> Library {
    make_library_with_drop(entries, None)
}

fn make_library_with_drop(
    entries: Vec<(String, String, *const c_void)>,
    drop_view: Option<unsafe extern "C" fn(u64)>,
) -> Library {
    let mut items = Vec::with_capacity(entries.len());
    let mut ptrs = Vec::with_capacity(entries.len());
    for (name, digest, func) in entries {
        items.push(Value::list(vec![
            Value::Number(f64::from(abi::export::FUNCTION)),
            Value::str(&name),
            Value::str(&digest),
        ]));
        ptrs.push(func);
    }
    let exports_bytes: &'static [u8] = Box::leak(Value::list(items).to_bytes().into_boxed_slice());
    let fn_slice: &'static [*const c_void] = Box::leak(ptrs.into_boxed_slice());
    let table: &'static abi::Library = Box::leak(Box::new(abi::Library {
        version: abi::VERSION,
        size: core::mem::size_of::<abi::Library>() as u32,
        exports: abi::Bytes {
            data: exports_bytes.as_ptr(),
            length: exports_bytes.len(),
        },
        functions: if fn_slice.is_empty() {
            core::ptr::null()
        } else {
            fn_slice.as_ptr()
        },
        function_count: fn_slice.len(),
        open: noop_open,
        turn: noop_turn,
        release: noop_release,
        close: noop_close,
        drop_view,
    }));
    // SAFETY: `table` is leaked `'static` metadata for unit tests.
    unsafe { Library::new(table as *const abi::Library).unwrap() }
}

fn compile_direct_ibc(js: &str, trailer: &DirectTrailer) -> Vec<u8> {
    let export_clause = "export { run };";
    let full = format!("{js}\n{export_clause}");
    let range = (full.len() - export_clause.len())..full.len();
    let bindings = vec![("run".to_owned(), "run".to_owned())];
    let mut input = BundleInput::admit(&full, range.clone(), &bindings).expect("admit");
    if !trailer.functions.is_empty() {
        input = input.with_direct_app();
    }
    if !trailer.tables.is_empty() {
        input = input.with_tables();
    }
    compile_bundle("app.mjs", &input, Some(range))
        .expect("compile_bundle")
        .with_direct_trailer(trailer)
        .bytes
}

fn number_plan(source_name: &str) -> exact_plan::Plan {
    let mut b = PlanBuilder::new(0, 0);
    let num = b.primitive(exact_plan::TypeKind::Number);
    b.source(source_name, &[], num);
    b.finish().unwrap()
}

fn run_number_call(carrier: &mut IbexAppCarrier, source_name: &str) -> Result<f64, String> {
    let args = Value::list(vec![]).to_bytes();
    match carrier.reply(None, source_name, &args) {
        Reply::Called(Ok(bytes)) => match Value::from_bytes(&bytes).unwrap() {
            Value::Number(n) => Ok(n),
            other => Err(format!("expected Number, got {other:?}")),
        },
        Reply::Called(Err(fail)) => Err(fail.message),
        other => Err(format!("unexpected reply: {other:?}")),
    }
}

fn prop(vm: &mut Vm, obj: JsValue, name: &str) -> JsValue {
    let atom = vm.roots.atoms.intern(name);
    get_prop_result(vm, obj, atom, None).unwrap()
}

macro_rules! prop_h {
    ($scope:expr, $obj:expr, $name:expr) => {{
        let v = $scope.get($obj);
        prop($scope.vm(), v, $name)
    }};
}

macro_rules! call_h {
    ($scope:expr, $f:expr, $args:expr) => {{
        let fv = $scope.get($f);
        $scope
            .vm()
            .call_value(fv, JsValue::UNDEFINED, $args)
            .unwrap()
    }};
}

fn eval_module_fn(vm: &mut Vm, source: &str, name: &str) -> JsValue {
    let bc = ibex_compile::compile_source(
        source,
        &ibex_compile::CompileOptions {
            filename: "test.js".into(),
            return_module_namespace: true,
            ..Default::default()
        },
    )
    .unwrap();
    let ns = vm.run_module(bc).unwrap();
    let mut scope = vm.root_scope();
    let h = scope.root(ns);
    let live = scope.get(h);
    prop(scope.vm(), live, name)
}

#[test]
fn direct_call_zero_copy_reads_table_and_returns_record() {
    let trailer = DirectTrailer {
        tables: vec![order_schema()],
        functions: vec![best_spec()],
    };
    let js = r#"
import { best } from "exact:app";
import { table } from "exact:table";
function run() {
const orders = table.Order([
    { price: 5, active: true, name: "apple" },
    { price: 15, active: true, name: "apricot" },
    { price: 25, active: false, name: "avocado" },
    { price: 30, active: true, name: "banana" },
]);
const r1 = best(orders, 10, true, "a");
const r2 = best(orders, 10, true, "a");
if (orders.length !== 4) throw new Error("bad length");
const row1 = orders.get(1);
if (row1.name !== "apricot" || row1.price !== 15 || row1.active !== true) {
    throw new Error("bad row1");
}
return r1.active && r2.active ? r1.total + r2.total : -1;
}
"#;
    let ibc = compile_direct_ibc(js, &trailer);
    let lib = make_library(vec![(
        "best".into(),
        best_spec().digest(),
        direct_best as *const c_void,
    )]);
    CALL_COUNT.store(0, Ordering::Relaxed);
    SEEN_PTRS[0].store(0, Ordering::Relaxed);
    SEEN_PTRS[1].store(0, Ordering::Relaxed);
    let mut carrier = IbexAppCarrier::from_plan(number_plan("run"), ibc, EngineConfig::default())
        .unwrap()
        .with_direct_libraries(vec![lib])
        .unwrap();
    assert_eq!(run_number_call(&mut carrier, "run").unwrap(), 30.0);
    let (p0, p1) = (
        SEEN_PTRS[0].load(Ordering::Relaxed),
        SEEN_PTRS[1].load(Ordering::Relaxed),
    );
    assert!(p0 != 0 && p0 == p1, "expected zero-copy slab pointer reuse");
}

#[test]
fn table_matches_golden_bytes_is_lazy_and_gc_drops_slab() {
    let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
    let mut scope = vm.root_scope();
    let ns = mint_table_binding(scope.vm(), &[order_schema()]).unwrap();
    let h_ns = scope.root(ns);
    let table_obj = prop_h!(scope, h_ns, "table");
    let h_table = scope.root(table_obj);
    let ctor = prop_h!(scope, h_table, "Order");
    let h_ctor = scope.root(ctor);

    // 1. Verify Ibex's table.Order emits the exact golden IBSL v1 bytes shared across the repo.
    let make_golden = eval_module_fn(
        scope.vm(),
        "export function g() { return [{ price: 12.5, active: true, name: 'hi' }, { price: 4, active: false, name: 'ok' }]; }",
        "g",
    );
    let golden_rows = scope
        .vm()
        .call_value(make_golden, JsValue::UNDEFINED, &[])
        .unwrap();
    let h_gr = scope.root(golden_rows);
    let gr = scope.get(h_gr);
    let golden_tbl = call_h!(scope, h_ctor, &[gr]);
    let (handle, _) = scope.vm().host_data::<TableHandle>(golden_tbl).unwrap();
    assert_eq!(handle.table.bytes(), &exact_slab::GOLDEN_ORDER_BYTES);

    // 2. Build a 1,000-row table, confirm unread rows allocate no JS objects, and GC frees it.
    let make_1k = eval_module_fn(
        scope.vm(),
        "export function make() { const out = []; for (let i = 0; i < 1000; i++) out.push({ price: i, active: i % 2 === 0, name: 'item-' + i }); return out; }",
        "make",
    );
    let rows_1k = scope
        .vm()
        .call_value(make_1k, JsValue::UNDEFINED, &[])
        .unwrap();
    let h_1k = scope.root(rows_1k);
    scope.vm().collect_major().unwrap();
    let caps_before = scope.vm().cap_live_count();
    let r1k = scope.get(h_1k);
    let tbl = call_h!(scope, h_ctor, &[r1k]);
    let tbl_slot = scope.vm().push_root(tbl);
    scope.vm().collect_major().unwrap();
    assert_eq!(scope.vm().cap_live_count(), caps_before + 1);

    let charged_before = scope.vm().heap.charged_bytes();
    let tv = scope.vm().root_at(tbl_slot);
    assert_eq!(prop(scope.vm(), tv, "length").as_f64(), Some(1000.0));
    assert_eq!(scope.vm().heap.charged_bytes(), charged_before);

    let tv = scope.vm().root_at(tbl_slot);
    let get_fn = prop(scope.vm(), tv, "get");
    let tv = scope.vm().root_at(tbl_slot);
    let row = scope
        .vm()
        .call_value(get_fn, tv, &[JsValue::from_f64(999.0)])
        .unwrap();
    let h_row = scope.root(row);
    let one_row_bytes = scope.vm().heap.charged_bytes() - charged_before;
    assert!(one_row_bytes > 0 && one_row_bytes < 4096);
    assert_eq!(prop_h!(scope, h_row, "price").as_f64(), Some(999.0));

    scope.vm().pop_roots(tbl_slot);
    scope.vm().collect_major().unwrap();
    assert_eq!(scope.vm().cap_live_count(), caps_before);
}

#[test]
fn nonzero_return_and_panic_become_js_exceptions() {
    let trailer = DirectTrailer {
        tables: vec![],
        functions: vec![fail_spec(), panic_spec()],
    };
    let js = r#"
import { failCode, willPanic } from "exact:app";
function run() {
let seen = 0;
try { failCode(42); return -1; } catch (e) { seen += e.code; }
try { willPanic(); return -2; } catch (e) { seen += (e.code === -1 ? 100 : 0); }
return seen;
}
"#;
    let ibc = compile_direct_ibc(js, &trailer);
    let lib = make_library(vec![
        (
            "failCode".into(),
            fail_spec().digest(),
            direct_fail as *const c_void,
        ),
        (
            "willPanic".into(),
            panic_spec().digest(),
            direct_panic as *const c_void,
        ),
    ]);
    let mut carrier = IbexAppCarrier::from_plan(number_plan("run"), ibc, EngineConfig::default())
        .unwrap()
        .with_direct_libraries(vec![lib])
        .unwrap();
    assert_eq!(run_number_call(&mut carrier, "run").unwrap(), 142.0);
}

unsafe extern "C" fn direct_slow(_: *const abi::DirectArg, _: *mut c_void) -> i32 {
    std::thread::sleep(std::time::Duration::from_millis(300));
    7
}

#[test]
fn time_in_a_compiled_function_does_not_stop_the_script() {
    let trailer = DirectTrailer {
        tables: vec![],
        functions: vec![fail_spec()],
    };
    for (then, expected) in [("", Some(14.0)), ("for (;;) {}", None)] {
        let js = format!(
            r#"
import {{ failCode }} from "exact:app";
function run() {{
let seen = 0;
for (let i = 0; i < 2; i++) try {{ failCode(0); }} catch (e) {{ seen += e.code; }}
{then}
return seen;
}}
"#
        );
        let ibc = compile_direct_ibc(&js, &trailer);
        let lib = make_library(vec![(
            "failCode".into(),
            fail_spec().digest(),
            direct_slow as *const c_void,
        )]);
        let config = EngineConfig {
            runaway_timeout_ms: 200,
            ..EngineConfig::default()
        };
        let mut carrier = IbexAppCarrier::from_plan(number_plan("run"), ibc, config)
            .unwrap()
            .with_direct_libraries(vec![lib])
            .unwrap();
        assert_eq!(
            run_number_call(&mut carrier, "run").ok(),
            expected,
            "{then}"
        );
    }
}

#[test]
fn open_check_refuses_missing_or_mismatched_direct_function_and_unbound_host() {
    let trailer = DirectTrailer {
        tables: vec![order_schema()],
        functions: vec![best_spec()],
    };
    let js = r#"
import { best } from "exact:app";
import { table } from "exact:table";
function run() { return best(table.Order([]), 0, false, "").total; }
"#;
    let ibc = compile_direct_ibc(js, &trailer);

    let err = check_direct_libraries(&ibc, &[make_library(vec![])]).unwrap_err();
    assert!(
        err.contains("best") && err.contains("does not offer"),
        "{err}"
    );

    let wrong = make_library(vec![(
        "best".into(),
        "0".repeat(64),
        direct_best as *const c_void,
    )]);
    let err = check_direct_libraries(&ibc, &[wrong.clone()]).unwrap_err();
    assert!(err.contains("best") && err.contains("other types"), "{err}");
    assert!(
        IbexAppCarrier::from_plan(number_plan("run"), ibc.clone(), EngineConfig::default())
            .unwrap()
            .with_direct_libraries(vec![wrong])
            .err()
            .unwrap()
            .contains("other types")
    );

    let mut unbound =
        IbexAppCarrier::from_plan(number_plan("run"), ibc, EngineConfig::default()).unwrap();
    assert!(run_number_call(&mut unbound, "run")
        .unwrap_err()
        .contains("exact:app"));
}

#[test]
#[ignore = "release microbenchmark for direct-call overhead and table creation"]
fn bench_direct_overhead() {
    use std::time::Instant;

    let order = TableSchema {
        name: "Order".into(),
        columns: vec![
            col("price", TableScalar::F64),
            col("quantity", TableScalar::F64),
            col("active", TableScalar::Bool),
            col("name", TableScalar::Str),
        ],
    };
    let summary_best = DirectFunction {
        name: "best".into(),
        params: vec![DirectParam::Table(order.clone()), DirectParam::Number],
        ret: DirectReturn::Record {
            name: "Summary".into(),
            fields: vec![
                rfield("total", ReturnScalar::Number),
                rfield("matched", ReturnScalar::Number),
            ],
        },
    };

    #[repr(C)]
    struct SummaryOut {
        total: f64,
        matched: f64,
    }

    unsafe extern "C" fn fallback_best(args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let view = (*args).view;
        let min_price = (*args.add(1)).number;
        let bytes = core::slice::from_raw_parts(view.bytes.data, view.bytes.length);
        let schema_id = exact_slab::compute_schema_id(
            4,
            [
                ("price", exact_slab::ColKind::F64 as u8, false),
                ("quantity", exact_slab::ColKind::F64 as u8, false),
                ("active", exact_slab::ColKind::Bool as u8, false),
                ("name", exact_slab::ColKind::Str as u8, false),
            ],
        );
        let Ok(hdr) = exact_slab::Header::open(bytes, schema_id, 32, false) else {
            return -3;
        };
        let (mut total, mut matched) = (0.0f64, 0.0f64);
        for i in 0..hdr.row_count {
            let row = &bytes[hdr.rows_offset + i * 32..hdr.rows_offset + (i + 1) * 32];
            let price = exact_slab::read_f64(row, 0);
            let quantity = exact_slab::read_f64(row, 8);
            if exact_slab::read_bool(row, 16) && price >= min_price {
                total += price * quantity;
                matched += 1.0;
            }
        }
        out.cast::<SummaryOut>()
            .write(SummaryOut { total, matched });
        0
    }

    let lib = if let Ok(path) = std::env::var("EXACT_DIRECT_BENCH_DYLIB") {
        let cpath = std::ffi::CString::new(path.as_str()).unwrap();
        unsafe {
            let handle = libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW);
            assert!(!handle.is_null(), "dlopen failed for {path}");
            let sym = [
                c"exact_library_rust",
                c"exact_library_c",
                c"exact_library_cpp",
                c"exact_library_zig",
                c"exact_library_laser",
                c"exact_library_blood",
            ]
            .into_iter()
            .find_map(|name| {
                let p = libc::dlsym(handle, name.as_ptr());
                (!p.is_null()).then_some(p)
            });
            let entry: abi::Entry = if let Some(sym) = sym {
                core::mem::transmute(sym)
            } else {
                #[repr(C)]
                struct AppLibs {
                    entries: *const abi::Entry,
                    count: usize,
                }
                let libs_sym = libc::dlsym(handle, c"exact_app_libraries".as_ptr());
                assert!(
                    !libs_sym.is_null(),
                    "missing exact_library_<lang> or exact_app_libraries"
                );
                let get_libs: extern "C" fn() -> *const AppLibs = core::mem::transmute(libs_sym);
                let libs = &*get_libs();
                assert!(libs.count > 0 && !libs.entries.is_null());
                *libs.entries
            };
            Library::new(entry(&abi::Platform::NONE)).expect("Library::new")
        }
    } else {
        make_library(vec![(
            "best".into(),
            summary_best.digest(),
            fallback_best as *const c_void,
        )])
    };

    let raw_fn = lib.function("best", &summary_best.digest()).unwrap();
    let fn_ptr: abi::DirectFn = unsafe { core::mem::transmute(raw_fn) };
    let trailer = DirectTrailer {
        tables: vec![order],
        functions: vec![summary_best],
    };
    let (Some(app_mint), Some(table_mint)) = bind(&trailer, &[lib]).unwrap() else {
        unreachable!();
    };

    let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
    let mut scope = vm.root_scope();
    let app_v = app_mint(scope.vm(), "bench").unwrap();
    let h_app = scope.root(app_v);
    let tbl_v = table_mint(scope.vm(), "bench").unwrap();
    let h_tbl = scope.root(tbl_v);
    let global = scope.vm().roots.intrinsics.global_obj;
    let best_js = prop_h!(scope, h_app, "best");
    let a_gb = scope.vm().roots.atoms.intern("__best");
    put_own_prop_unchecked(scope.vm(), global, a_gb, best_js).unwrap();
    let table_obj = prop_h!(scope, h_tbl, "table");
    let h_tobj = scope.root(table_obj);
    let order_ctor = prop_h!(scope, h_tobj, "Order");
    let a_go = scope.vm().roots.atoms.intern("__Order");
    put_own_prop_unchecked(scope.vm(), global, a_go, order_ctor).unwrap();

    let script = r#"
export function makeRows(n) {
  const out = [];
  for (let i = 0; i < n; i++) out.push({ price: (i % 50) + 1, quantity: (i % 4) + 1, active: (i % 2) === 0, name: "item-" + i });
  return out;
}
export function makeTable(rows) { return __Order(rows); }
export function loopDirect(tbl, iters) { let acc = 0; for (let i = 0; i < iters; i++) acc += __best(tbl, 10).total; return acc; }
export function loopEmpty(iters) { let acc = 0; for (let i = 0; i < iters; i++) acc += 1; return acc; }
"#;
    let bc = ibex_compile::compile_source(
        script,
        &ibex_compile::CompileOptions {
            filename: "bench.js".into(),
            return_module_namespace: true,
            ..Default::default()
        },
    )
    .unwrap();
    let m_v = scope.vm().run_module(bc).unwrap();
    let h_m = scope.root(m_v);
    let mr = prop_h!(scope, h_m, "makeRows");
    let h_mr = scope.root(mr);
    let mt = prop_h!(scope, h_m, "makeTable");
    let h_mt = scope.root(mt);
    let ld = prop_h!(scope, h_m, "loopDirect");
    let h_ld = scope.root(ld);
    let le = prop_h!(scope, h_m, "loopEmpty");
    let h_le = scope.root(le);
    let median = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };

    let rows_4096 = call_h!(scope, h_mr, &[JsValue::from_f64(4096.0)]);
    let h_r4096 = scope.root(rows_4096);
    let r4096 = scope.get(h_r4096);
    let _ = call_h!(scope, h_mt, &[r4096]);
    let mut make_us = Vec::with_capacity(21);
    for _ in 0..21 {
        let t0 = Instant::now();
        let arg = scope.get(h_r4096);
        let _ = call_h!(scope, h_mt, &[arg]);
        make_us.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    scope.vm().collect_major().unwrap();
    let make_4096_median_us = median(make_us.clone());

    for &(row_count, iters) in &[(1usize, 50_000usize), (4096usize, 5_000usize)] {
        let rows = call_h!(scope, h_mr, &[JsValue::from_f64(row_count as f64)]);
        let h_r = scope.root(rows);
        let rv = scope.get(h_r);
        let tbl = call_h!(scope, h_mt, &[rv]);
        let h_t = scope.root(tbl);
        let tv = scope.get(h_t);
        let table = scope
            .vm()
            .host_data::<TableHandle>(tv)
            .unwrap()
            .0
            .table
            .clone();
        let slab_bytes = table.bytes();
        let raw_args = [
            abi::DirectArg {
                view: abi::View {
                    handle: 1,
                    bytes: abi::Bytes {
                        data: slab_bytes.as_ptr(),
                        length: slab_bytes.len(),
                    },
                },
            },
            abi::DirectArg { number: 10.0 },
        ];
        let mut out = SummaryOut {
            total: 0.0,
            matched: 0.0,
        };
        for _ in 0..100 {
            assert_eq!(
                unsafe { (fn_ptr)(raw_args.as_ptr(), (&raw mut out).cast()) },
                0
            );
        }
        let tv = scope.get(h_t);
        let _ = call_h!(scope, h_ld, &[tv, JsValue::from_f64(100.0)]);
        let (mut alone_ns, mut js_ns, mut empty_ns) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..9 {
            let t0 = Instant::now();
            let mut sink = 0.0f64;
            for _ in 0..iters {
                let _ = unsafe { (fn_ptr)(raw_args.as_ptr(), (&raw mut out).cast()) };
                sink += out.total;
            }
            std::hint::black_box(sink);
            alone_ns.push(t0.elapsed().as_secs_f64() * 1e9 / iters as f64);

            let t1 = Instant::now();
            let tv = scope.get(h_t);
            let res = call_h!(scope, h_ld, &[tv, JsValue::from_f64(iters as f64)]);
            std::hint::black_box(res);
            js_ns.push(t1.elapsed().as_secs_f64() * 1e9 / iters as f64);

            let t2 = Instant::now();
            let res = call_h!(scope, h_le, &[JsValue::from_f64(iters as f64)]);
            std::hint::black_box(res);
            empty_ns.push(t2.elapsed().as_secs_f64() * 1e9 / iters as f64);
        }
        let (alone, js_total, empty) = (median(alone_ns), median(js_ns), median(empty_ns));
        println!(
            "BENCH rows={row_count} slab_bytes={} iters={iters}: alone={alone:.1}ns js_total={js_total:.1}ns js_loop={empty:.1}ns overhead_gross={:.1}ns overhead_net={:.1}ns last_total={} last_matched={}",
            slab_bytes.len(),
            js_total - alone,
            js_total - alone - empty,
            out.total,
            out.matched
        );
    }
    println!(
        "BENCH make_table_4096: median={make_4096_median_us:.1}us (min={:.1}us max={:.1}us)",
        make_us.iter().copied().fold(f64::INFINITY, f64::min),
        make_us.iter().copied().fold(0.0f64, f64::max),
    );
}

#[test]
fn enforces_array_accessors_holes_oversized_proxy_exact_arity_and_http_without_direct() {
    let item_schema = TableSchema {
        name: "Item".into(),
        columns: vec![col("x", TableScalar::F64)],
    };
    let note_schema = TableSchema {
        name: "Note".into(),
        columns: vec![col("text", TableScalar::Str)],
    };
    let take_one = DirectFunction {
        name: "takeOne".into(),
        params: vec![DirectParam::Table(item_schema.clone()), DirectParam::Number],
        ret: DirectReturn::Number,
    };
    unsafe extern "C" fn take_one_fn(args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let view = &(*args).view;
        let bytes = core::slice::from_raw_parts(view.bytes.data, view.bytes.length);
        let rows_off = exact_slab::get32(bytes, 40) as usize;
        let count = exact_slab::get32(bytes, 24) as usize;
        let mut sum = (*args.add(1)).number;
        for i in 0..count {
            sum += exact_slab::read_f64(&bytes[rows_off + i * 8..], 0);
        }
        out.cast::<f64>().write(sum);
        0
    }
    let trailer = DirectTrailer {
        tables: vec![item_schema, note_schema],
        functions: vec![take_one.clone()],
    };
    let lib = make_library(vec![(
        "takeOne".into(),
        take_one.digest(),
        take_one_fn as *const c_void,
    )]);

    // 1.6 oversized Proxy array rejected before iterating a single element; 2.5 non-array rejected,
    // own accessor and prototype-filled hole read as JS reads them; 2.7 extra arg rejected.
    let js = r#"
import { takeOne } from "exact:app";
import { table } from "exact:table";
function run() {
  // 2.5: array-like non-Array rejected
  let nonArrOk = false;
  try { table.Item({ length: 1, 0: { x: 1 } }); } catch (e) { nonArrOk = /array/.test(String(e)); }

  // 1.6: oversized Proxy around Array (> 4 GiB IBSL v1 format limit) fails before touching element 0
  let hits = 0;
  let oversizedOk = false;
  const huge = new Proxy([], {
    get(_t, k) {
      if (k === "length") return 600000000;
      hits++;
      return { x: 1 };
    }
  });
  try { table.Item(huge); } catch (e) { oversizedOk = (e instanceof RangeError) && /4 GiB/.test(String(e)); }

  // 2.5: real Array with own accessor at index 0
  const withGetter = [{ x: 10 }];
  Object.defineProperty(withGetter, 0, { get() { return { x: 7 }; }, enumerable: true, configurable: true });
  const fromGetter = takeOne(table.Item(withGetter), 0);

  // 2.5: sparse Array with hole inheriting from Array.prototype
  const proto = Object.create(Array.prototype);
  proto[0] = { x: 4 };
  const sparse = new Array(2);
  sparse[1] = { x: 5 };
  Object.setPrototypeOf(sparse, proto);
  const fromHole = takeOne(table.Item(sparse), 0);

  // 2.7: extra argument rejected
  let extraArgOk = false;
  try { takeOne(table.Item([{ x: 1 }]), 2, 999); } catch (e) { extraArgOk = /expects 2 arguments, got 3/.test(String(e)); }

  // Native tables have no 16 MiB cap: 17 MiB of strings succeeds.
  const big = "x".repeat(1024 * 1024);
  const bigRows = [];
  for (let i = 0; i < 17; i++) bigRows.push({ text: big });
  const bigTbl = table.Note(bigRows);
  const over16MiBOk = bigTbl.length === 17 && bigTbl.get(16).text.length === 1024 * 1024;

  return JSON.stringify({ nonArrOk, oversizedOk, hits, fromGetter, fromHole, extraArgOk, over16MiBOk });
}
"#;
    let ibc = compile_direct_ibc(js, &trailer);
    let mut plan = PlanBuilder::new(0, 0);
    let str_ty = plan.primitive(exact_plan::TypeKind::String);
    plan.source("run", &[], str_ty);
    let plan = plan.finish().unwrap();

    let mut carrier = IbexAppCarrier::from_plan(plan.clone(), ibc.clone(), EngineConfig::default())
        .unwrap()
        .with_direct_libraries(vec![lib])
        .unwrap();
    let empty_args = Value::list(vec![]).to_bytes();
    let Reply::Called(Ok(bytes)) = carrier.reply(None, "run", &empty_args) else {
        panic!("expected text result");
    };
    let val = Value::from_bytes(&bytes).unwrap();
    assert_eq!(
        val.as_str().unwrap(),
        r#"{"nonArrOk":true,"oversizedOk":true,"hits":0,"fromGetter":7,"fromHole":9,"extraArgOk":true,"over16MiBOk":true}"#
    );

    // 3.3: HTTP transport installed without direct libraries still triggers refuse_unbound_direct.
    struct NoopTransport;
    impl exact_service_http::HttpTransport for NoopTransport {
        fn resolve_ips(&self, _: &str) -> Result<Vec<std::net::IpAddr>, String> {
            Err("unused".into())
        }
        fn send_hop(
            &self,
            _: &exact_service_http::HttpRequest,
            _: std::net::IpAddr,
            _: &mut dyn FnMut(usize) -> Result<(), exact_service_http::CarrierError>,
        ) -> Result<
            exact_service_http::HttpResponse<Box<dyn std::io::Read>>,
            exact_service_http::CarrierError,
        > {
            Err(exact_service_http::CarrierError::Transport("unused".into()))
        }
    }
    impl crate::JsHttpTransport for NoopTransport {}
    let mut http_only = IbexAppCarrier::from_plan(plan, ibc, EngineConfig::default())
        .unwrap()
        .with_http_transport(Arc::new(NoopTransport))
        .unwrap();
    let Reply::Called(Err(fail)) = http_only.reply(None, "run", &empty_args) else {
        panic!("expected unbound direct refusal");
    };
    assert!(
        fail.message.contains("exact:app") && !fail.message.contains("Gate 1 refusal"),
        "expected refuse_unbound_direct message, got: {}",
        fail.message
    );
}

#[test]
fn direct_function_returns_borrowed_table_zero_copy_passback_and_drop_view_on_gc_and_error() {
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    static LAST_PASSBACK_HANDLE: AtomicUsize = AtomicUsize::new(0);
    static LAST_PASSBACK_PTR: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn test_drop_view(handle: u64) {
        DROPS.fetch_add(1, Ordering::Relaxed);
        let ptr = handle as usize as *const Vec<u8>;
        drop(Arc::from_raw(ptr));
    }

    unsafe extern "C" fn make_orders(args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let count = (*args).number as usize;
        let layout = order_schema().row_layout();
        let mut writer = SlabWriter::new(&layout, count).expect("SlabWriter");
        for i in 0..count {
            writer.begin_row(i);
            assert!(writer.write_f64(i, 0, i as f64 * 1.5));
            writer.write_bool(i, 8, i % 2 == 0);
            assert!(writer.write_str_bytes(i, 12, format!("msg-{i}").as_bytes()));
        }
        let (words, total) = writer.finish_words();
        // Store aligned bytes in an Arc<Vec<u8>> so test_drop_view frees it cleanly.
        let raw_bytes =
            unsafe { core::slice::from_raw_parts(words.as_ptr().cast::<u8>(), total).to_vec() };
        let arc = Arc::new(raw_bytes);
        let data = arc.as_ptr();
        let length = arc.len();
        let handle = Arc::into_raw(arc) as usize as u64;
        out.cast::<abi::View>().write(abi::View {
            handle,
            bytes: abi::Bytes { data, length },
        });
        0
    }

    unsafe extern "C" fn make_bad_orders(_args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let arc = Arc::new(b"NOT_IBSL_AT_ALL".to_vec());
        let data = arc.as_ptr();
        let length = arc.len();
        let handle = Arc::into_raw(arc) as usize as u64;
        out.cast::<abi::View>().write(abi::View {
            handle,
            bytes: abi::Bytes { data, length },
        });
        0
    }

    unsafe extern "C" fn inspect_orders(args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let view = (*args).view;
        LAST_PASSBACK_HANDLE.store(view.handle as usize, Ordering::Relaxed);
        LAST_PASSBACK_PTR.store(view.bytes.data as usize, Ordering::Relaxed);
        let bytes = core::slice::from_raw_parts(view.bytes.data, view.bytes.length);
        let Ok(hdr) =
            exact_slab::Header::open(bytes, exact_slab::GOLDEN_ORDER_SCHEMA_ID, 24, false)
        else {
            return -22;
        };
        out.cast::<f64>().write(hdr.row_count as f64);
        0
    }

    let make_spec = DirectFunction {
        name: "makeOrders".into(),
        params: vec![DirectParam::Number],
        ret: DirectReturn::Table(order_schema()),
    };
    let bad_spec = DirectFunction {
        name: "makeBad".into(),
        params: vec![],
        ret: DirectReturn::Table(order_schema()),
    };
    let inspect_spec = DirectFunction {
        name: "inspectOrders".into(),
        params: vec![DirectParam::Table(order_schema())],
        ret: DirectReturn::Number,
    };
    let trailer = DirectTrailer {
        tables: vec![],
        functions: vec![make_spec.clone(), bad_spec.clone(), inspect_spec.clone()],
    };
    let lib = make_library_with_drop(
        vec![
            (
                "makeOrders".into(),
                make_spec.digest(),
                make_orders as *const c_void,
            ),
            (
                "makeBad".into(),
                bad_spec.digest(),
                make_bad_orders as *const c_void,
            ),
            (
                "inspectOrders".into(),
                inspect_spec.digest(),
                inspect_orders as *const c_void,
            ),
        ],
        Some(test_drop_view),
    );

    DROPS.store(0, Ordering::Relaxed);
    LAST_PASSBACK_HANDLE.store(0, Ordering::Relaxed);
    LAST_PASSBACK_PTR.store(0, Ordering::Relaxed);

    let (Some(app_mint), None) = bind(&trailer, &[lib]).unwrap() else {
        panic!("expected app_mint without table_mint");
    };
    let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
    let mut scope = vm.root_scope();
    let app_v = app_mint(scope.vm(), "test").unwrap();
    let h_app = scope.root(app_v);
    let make_fn = prop_h!(scope, h_app, "makeOrders");
    let h_make = scope.root(make_fn);
    let bad_fn = prop_h!(scope, h_app, "makeBad");
    let h_bad = scope.root(bad_fn);
    let inspect_fn = prop_h!(scope, h_app, "inspectOrders");
    let h_inspect = scope.root(inspect_fn);

    // 1. Invalid table bytes with nonzero handle must still call drop_view once (no leak).
    let bv = scope.get(h_bad);
    assert!(scope.vm().call_value(bv, JsValue::UNDEFINED, &[]).is_err());
    assert_eq!(DROPS.load(Ordering::Relaxed), 1);

    // 2. Valid 1000-row table returned from library borrows memory with zero copy, works with
    //    length + lazy get(i) even without importing `exact:table`, and passes back with nonzero handle.
    let mv = scope.get(h_make);
    let tbl = scope
        .vm()
        .call_value(mv, JsValue::UNDEFINED, &[JsValue::from_f64(1000.0)])
        .unwrap();
    let tbl_slot = scope.vm().push_root(tbl);
    assert_eq!(DROPS.load(Ordering::Relaxed), 1);

    let (orig_ptr, orig_handle) = {
        let tv = scope.vm().root_at(tbl_slot);
        let (h, _) = scope.vm().host_data::<TableHandle>(tv).unwrap();
        (
            h.table.bytes().as_ptr() as usize,
            h.table
                .borrowed_from(test_drop_view)
                .expect("borrowed handle") as usize,
        )
    };
    assert_ne!(orig_handle, 0);

    let tv = scope.vm().root_at(tbl_slot);
    assert_eq!(prop(scope.vm(), tv, "length").as_f64(), Some(1000.0));
    let charged_before = scope.vm().heap.charged_bytes();
    let tv = scope.vm().root_at(tbl_slot);
    let get_fn = prop(scope.vm(), tv, "get");
    let tv = scope.vm().root_at(tbl_slot);
    let row = scope
        .vm()
        .call_value(get_fn, tv, &[JsValue::from_f64(42.0)])
        .unwrap();
    let h_row = scope.root(row);
    assert_eq!(prop_h!(scope, h_row, "price").as_f64(), Some(63.0));
    assert_eq!(prop_h!(scope, h_row, "active").as_bool(), Some(true));
    assert!(scope.vm().heap.charged_bytes() - charged_before < 4096);

    // Pass table back into another direct function of the same library: zero copy + same handle!
    let iv = scope.get(h_inspect);
    let tv = scope.vm().root_at(tbl_slot);
    let count = scope
        .vm()
        .call_value(iv, JsValue::UNDEFINED, &[tv])
        .unwrap();
    assert_eq!(count.as_f64(), Some(1000.0));
    assert_eq!(LAST_PASSBACK_PTR.load(Ordering::Relaxed), orig_ptr);
    assert_eq!(LAST_PASSBACK_HANDLE.load(Ordering::Relaxed), orig_handle);

    // 3. Releasing root and running major GC drops the TableHandle and calls drop_view once.
    scope.vm().pop_roots(tbl_slot);
    scope.vm().collect_major().unwrap();
    assert_eq!(DROPS.load(Ordering::Relaxed), 2);
}

#[test]
#[ignore = "LLP 1279 D4 benchmark: run in --release with --features direct --ignored --nocapture"]
fn bench_d4_tables_vs_plan_vs_arc() {
    use exact_js_value::Shape;
    use exact_slab::RowSink;
    use std::fmt::Write as _;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    fn message_schema() -> TableSchema {
        TableSchema {
            name: "Message".into(),
            columns: vec![
                col("id", TableScalar::F64),
                col("sender", TableScalar::Str),
                col("subject", TableScalar::Str),
                col("body", TableScalar::Str),
                col("unread", TableScalar::Bool),
            ],
        }
    }

    fn message_shape() -> Shape {
        Shape::List(Arc::new(Shape::Record(
            vec![
                ("id".into(), Shape::Number),
                ("sender".into(), Shape::String),
                ("subject".into(), Shape::String),
                ("body".into(), Shape::String),
                ("unread".into(), Shape::Bool),
            ]
            .into(),
        )))
    }

    struct PlainMessage {
        id: f64,
        sender: String,
        subject: String,
        body: String,
        unread: bool,
    }

    struct AlignedSlab {
        words: Vec<u64>,
        len: usize,
    }

    impl AlignedSlab {
        fn as_bytes(&self) -> &[u8] {
            unsafe { core::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), self.len) }
        }
    }

    fn build_ibsl_messages(count: usize, schema: &TableSchema) -> Arc<AlignedSlab> {
        let layout = schema.row_layout();
        let mut b = exact_slab::SlabBuilder::with_capacity(
            layout.schema_id,
            layout.stride,
            layout.has_null_mask,
            count,
            count * 61,
            exact_slab::MAX_IBSL_BYTES,
        );
        let mut sender = String::with_capacity(16);
        let mut subject = String::with_capacity(24);
        let mut body = String::with_capacity(40);
        for i in 0..count {
            sender.clear();
            let _ = write!(sender, "user{:04}@ex", i % 10_000);
            subject.clear();
            let _ = write!(subject, "Update #{i:08}");
            body.clear();
            let _ = write!(body, "Message body payload row {i:08}!");
            b.push_with(|sink| {
                sink.write_f64(layout.cols[0].offset, i as f64)?;
                sink.write_str(layout.cols[1].offset, &sender)?;
                sink.write_str(layout.cols[2].offset, &subject)?;
                sink.write_str(layout.cols[3].offset, &body)?;
                sink.write_bool(layout.cols[4].offset, i % 3 == 0);
                Ok(())
            })
            .unwrap();
        }
        let (words, len) = b.finish_words();
        Arc::new(AlignedSlab { words, len })
    }

    static PREBUILT: Mutex<Option<Arc<AlignedSlab>>> = Mutex::new(None);
    static D4_DROPS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn d4_drop_view(handle: u64) {
        if handle != 0 {
            D4_DROPS.fetch_add(1, Ordering::Relaxed);
            drop(Arc::from_raw(handle as usize as *const AlignedSlab));
        }
    }

    unsafe extern "C" fn hand_over_prebuilt(_args: *const abi::DirectArg, out: *mut c_void) -> i32 {
        let arc = PREBUILT
            .lock()
            .unwrap()
            .as_ref()
            .expect("prebuilt slab")
            .clone();
        let data = arc.as_bytes().as_ptr();
        let length = arc.len;
        let handle = Arc::into_raw(arc) as usize as u64;
        out.cast::<abi::View>().write(abi::View {
            handle,
            bytes: abi::Bytes { data, length },
        });
        0
    }

    fn median(mut xs: Vec<f64>) -> f64 {
        xs.sort_by(|a, b| a.total_cmp(b));
        xs[xs.len() / 2]
    }

    let schema = message_schema();
    let hand_spec = DirectFunction {
        name: "messages".into(),
        params: vec![],
        ret: DirectReturn::Table(schema.clone()),
    };
    let trailer = DirectTrailer {
        tables: vec![],
        functions: vec![hand_spec.clone()],
    };
    let lib = make_library_with_drop(
        vec![(
            "messages".into(),
            hand_spec.digest(),
            hand_over_prebuilt as *const c_void,
        )],
        Some(d4_drop_view),
    );
    let (Some(app_mint), None) = bind(&trailer, &[lib]).unwrap() else {
        panic!("expected app_mint");
    };

    for &(label, count, runs, run_plan_js) in &[
        ("4,096 rows", 4_096usize, 7usize, true),
        ("1,000,000 rows (~100 MB)", 1_000_000usize, 3usize, true),
        ("10,000,000 rows (~1 GB)", 10_000_000usize, 1usize, false),
    ] {
        // 1. IBSL v1 zero-copy Table<Message>: build in Rust -> hand over -> TS reads 15 rows.
        let mut ibsl_build_ms = Vec::new();
        let mut ibsl_handoff_read15_us = Vec::new();
        let mut ibsl_bytes = 0usize;
        let mut ibsl_js_bytes = 0usize;

        let mut vm = Vm::new(ibex_vm::VmConfig::default()).unwrap();
        let mut scope = vm.root_scope();
        let app_v = app_mint(scope.vm(), "d4").unwrap();
        let h_app = scope.root(app_v);
        let msg_fn = prop_h!(scope, h_app, "messages");
        let h_fn = scope.root(msg_fn);
        let show15_fn = eval_module_fn(
            scope.vm(),
            r#"export function show15(make) {
                const tbl = make();
                let sum = 0;
                let strBytes = 0;
                for (let i = 0; i < 15; i++) {
                    const r = tbl.get(i);
                    sum += r.id;
                    strBytes += r.sender.length + r.subject.length + r.body.length;
                    if (r.unread) sum += 0;
                }
                return sum * 10000 + strBytes;
            }"#,
            "show15",
        );
        let h_show15 = scope.root(show15_fn);

        for _ in 0..runs {
            let t0 = Instant::now();
            let slab = build_ibsl_messages(count, &schema);
            ibsl_build_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            ibsl_bytes = slab.len;
            *PREBUILT.lock().unwrap() = Some(slab);

            let drops_before = D4_DROPS.load(Ordering::Relaxed);
            scope.vm().collect_major().unwrap();
            let heap_before = scope.vm().heap.charged_bytes();

            let t1 = Instant::now();
            let sf = scope.get(h_show15);
            let fv = scope.get(h_fn);
            let res = scope
                .vm()
                .call_value(sf, JsValue::UNDEFINED, &[fv])
                .unwrap();
            ibsl_handoff_read15_us.push(t1.elapsed().as_secs_f64() * 1_000_000.0);
            assert_eq!(res.as_f64(), Some(105.0 * 10000.0 + (15 * 61) as f64));
            ibsl_js_bytes = scope.vm().heap.charged_bytes().saturating_sub(heap_before);
            scope.vm().collect_major().unwrap();
            assert_eq!(D4_DROPS.load(Ordering::Relaxed), drops_before + 1);
            *PREBUILT.lock().unwrap() = None;
        }
        drop(scope);
        drop(vm);

        // 2. Plain Rust passing Arc<[PlainMessage]> between threads, reading 15 rows.
        let mut arc_build_ms = Vec::new();
        let mut arc_handoff_read15_us = Vec::new();
        for _ in 0..runs {
            let (tx, rx) = std::sync::mpsc::channel::<(Arc<[PlainMessage]>, Instant)>();
            let (done_tx, done_rx) = std::sync::mpsc::channel::<(f64, usize)>();
            let consumer = std::thread::spawn(move || {
                let (msgs, sent_at) = rx.recv().unwrap();
                let mut sum_id = 0.0f64;
                let mut str_bytes = 0usize;
                for m in &msgs[..15] {
                    sum_id += m.id;
                    str_bytes += m.sender.len() + m.subject.len() + m.body.len();
                    std::hint::black_box(m.unread);
                }
                let elapsed_us = sent_at.elapsed().as_secs_f64() * 1_000_000.0;
                assert_eq!(sum_id, 105.0);
                done_tx.send((elapsed_us, str_bytes)).unwrap();
                drop(msgs);
            });
            let t0 = Instant::now();
            let mut vec = Vec::with_capacity(count);
            for i in 0..count {
                vec.push(PlainMessage {
                    id: i as f64,
                    sender: format!("user{:04}@ex", i % 10_000),
                    subject: format!("Update #{i:08}"),
                    body: format!("Message body payload row {i:08}!"),
                    unread: i % 3 == 0,
                });
            }
            let arc: Arc<[PlainMessage]> = Arc::from(vec);
            arc_build_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            tx.send((arc, Instant::now())).unwrap();
            let (elapsed_us, str_bytes) = done_rx.recv().unwrap();
            assert_eq!(str_bytes, 15 * 61);
            arc_handoff_read15_us.push(elapsed_us);
            consumer.join().unwrap();
        }

        // 3. Plan encoding: build Value::List -> to_bytes -> from_bytes -> JS objects -> read 15.
        let mut plan_build_enc_ms = Vec::new();
        let mut plan_dec_ms = Vec::new();
        let mut plan_js_ms = Vec::new();
        let mut plan_bytes_len = 0usize;
        let mut plan_js_bytes = 0usize;
        if run_plan_js {
            let shape = [message_shape()];
            for _ in 0..runs {
                let t0 = Instant::now();
                let mut rows = Vec::with_capacity(count);
                let mut s = String::with_capacity(40);
                for i in 0..count {
                    s.clear();
                    let _ = write!(s, "user{:04}@ex", i % 10_000);
                    let v_sender = Value::str(&s);
                    s.clear();
                    let _ = write!(s, "Update #{i:08}");
                    let v_subject = Value::str(&s);
                    s.clear();
                    let _ = write!(s, "Message body payload row {i:08}!");
                    let v_body = Value::str(&s);
                    rows.push(Value::record(vec![
                        Value::Number(i as f64),
                        v_sender,
                        v_subject,
                        v_body,
                        Value::Bool(i % 3 == 0),
                    ]));
                }
                let list = Value::list(rows);
                let bytes = list.to_bytes();
                plan_build_enc_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                plan_bytes_len = bytes.len();
                drop(list);

                let t1 = Instant::now();
                let decoded = Value::from_bytes(&bytes).unwrap();
                plan_dec_ms.push(t1.elapsed().as_secs_f64() * 1000.0);

                let mut cfg = ibex_vm::VmConfig::default();
                cfg.max_heap_bytes = 1024 * 1024 * 1024;
                let mut pvm = Vm::new(cfg).unwrap();
                let show15_arr = eval_module_fn(
                    &mut pvm,
                    r#"export function show15Arr(arr) {
                        let sum = 0;
                        let strBytes = 0;
                        for (let i = 0; i < 15; i++) {
                            const r = arr[i];
                            sum += r.id;
                            strBytes += r.sender.length + r.subject.length + r.body.length;
                            if (r.unread) sum += 0;
                        }
                        return sum * 10000 + strBytes;
                    }"#,
                    "show15Arr",
                );
                let fn_slot = pvm.push_root(show15_arr);
                let heap_before = pvm.heap.charged_bytes();
                let t2 = Instant::now();
                let range = crate::wire::encode_plan_args_to_vm(&mut pvm, &[decoded], Some(&shape))
                    .unwrap();
                let arr = pvm.root_at(range.start);
                let sf = pvm.root_at(fn_slot);
                let res = pvm.call_value(sf, JsValue::UNDEFINED, &[arr]).unwrap();
                plan_js_ms.push(t2.elapsed().as_secs_f64() * 1000.0);
                assert_eq!(res.as_f64(), Some(105.0 * 10000.0 + (15 * 61) as f64));
                plan_js_bytes = pvm.heap.charged_bytes().saturating_sub(heap_before);
                pvm.pop_roots(fn_slot);
                drop(pvm);
            }
        }

        let ib_b = median(ibsl_build_ms);
        let ib_h = median(ibsl_handoff_read15_us);
        let ar_b = median(arc_build_ms);
        let ar_h = median(arc_handoff_read15_us);
        if run_plan_js {
            let pl_e = median(plan_build_enc_ms);
            let pl_d = median(plan_dec_ms);
            let pl_j = median(plan_js_ms);
            eprintln!(
                "[D4 {label}] IBSL({ibsl_bytes} B): build={ib_b:.3}ms handoff+ts15={ib_h:.2}us total={:.3}ms copy=0B (+915B 15-row strings) js_heap={ibsl_js_bytes}B js_objs=15 | Arc<[T]>: build={ar_b:.3}ms handoff+read15={ar_h:.2}us total={:.3}ms copy=0B | Plan({plan_bytes_len} B): build+enc={pl_e:.3}ms dec={pl_d:.3}ms js_mat+ts15={pl_j:.3}ms total={:.3}ms js_heap={plan_js_bytes}B js_objs={count}",
                ib_b + ib_h / 1000.0,
                ar_b + ar_h / 1000.0,
                pl_e + pl_d + pl_j,
            );
        } else {
            eprintln!(
                "[D4 {label}] IBSL({ibsl_bytes} B): build={ib_b:.3}ms handoff+ts15={ib_h:.2}us total={:.3}ms copy=0B (+915B 15-row strings) js_heap={ibsl_js_bytes}B js_objs=15 | Arc<[T]>: build={ar_b:.3}ms handoff+read15={ar_h:.2}us total={:.3}ms copy=0B | Plan: skipped JS materialization at 10M rows (~1 GB bytes + multi-GB JS heap)",
                ib_b + ib_h / 1000.0,
                ar_b + ar_h / 1000.0,
            );
        }
    }
}
