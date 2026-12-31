//! Release comparison benchmark for 10 MB bytes sent into and returned from a package by `app.ts`
//! (`IbexAppCarrier::with_local_arrays`), using the same counting allocator and metrics as
//! `app-library/session/tests/bench_step5c.rs` (LLP 1279 step 5c).

use exact_engine_api::Reply;
use exact_js_api::EngineConfig;
use exact_js_ibex::carrier::arrays;
use exact_js_ibex::IbexAppCarrier;
use exact_plan::{builder::PlanBuilder, TypeKind, Value};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static LIVE_BYTES: AtomicU64 = AtomicU64::new(0);
static PEAK_BYTES: AtomicU64 = AtomicU64::new(0);
static BIG_ALLOCS: AtomicU64 = AtomicU64::new(0);

fn record_alloc(size: usize) {
    if TRACKING.load(Ordering::Relaxed) {
        let s = size as u64;
        if size >= 1_000_000 {
            BIG_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        let live = LIVE_BYTES.fetch_add(s, Ordering::Relaxed) + s;
        PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
    }
}

fn record_dealloc(size: usize) {
    if TRACKING.load(Ordering::Relaxed) {
        let s = size as u64;
        let _ = LIVE_BYTES.try_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
            Some(cur.saturating_sub(s))
        });
    }
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc(layout.size());
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_dealloc(layout.size());
        System.dealloc(ptr, layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc(layout.size());
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_dealloc(layout.size());
        record_alloc(new_size);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset_allocs() {
    LIVE_BYTES.store(0, Ordering::SeqCst);
    PEAK_BYTES.store(0, Ordering::SeqCst);
    BIG_ALLOCS.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);
}

fn finish_allocs() -> (u64, u64) {
    TRACKING.store(false, Ordering::SeqCst);
    (
        PEAK_BYTES.load(Ordering::SeqCst),
        BIG_ALLOCS.load(Ordering::SeqCst),
    )
}

fn pct(sorted: &[u128], num: usize, den: usize) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[(sorted.len() - 1) * num / den]
}

#[test]
#[ignore = "benchmarks app.ts 10 MB bytes through a package in --release"]
fn bench_app_ts_10mb_package_bytes() {
    let mut b = PlanBuilder::new(0, 0);
    let num_ty = b.primitive(TypeKind::Number);
    let str_ty = b.primitive(TypeKind::String);
    let _send_src = b.source("send10mb", &[num_ty], num_ty);
    let _recv_src = b.source("recv10mb", &[num_ty], num_ty);
    let digest_opts = b.record("DigestOpts", &[("data", str_ty)]);
    let digest_src = b.source("digestBytes", &[digest_opts], num_ty);
    b.module(
        digest_src,
        ("probe", "local/probe"),
        "digestBytes",
        true,
        false,
        "",
        "",
        "",
    );
    let ret_opts = b.record("RetOpts", &[("size", num_ty)]);
    let ret_src = b.source("returnBytes", &[ret_opts], str_ty);
    b.module(
        ret_src,
        ("probe", "local/probe"),
        "returnBytes",
        true,
        false,
        "",
        "",
        "",
    );
    let plan = b.finish().unwrap();

    let js = r#"
let finish;
function __exactLocalPump() {
  const reply = __exact_turn_host("poll", "");
  if (!reply) return false;
  finish(JSON.parse(reply.slice(reply.indexOf(":+") + 2)));
  return true;
}
function digestBytes(data) {
  __exact_turn_host("@open", "");
  const place = __exact_turn_host("@give", data);
  __exact_turn_host("local/probe#digestBytes", JSON.stringify({ data: place }));
  return new Promise(resolve => { finish = resolve; });
}
function returnBytes(size) {
  __exact_turn_host("local/probe#returnBytes", JSON.stringify({ size }));
  return new Promise(resolve => { finish = resolve; });
}
export async function send10mb(size) {
  const buf = new Uint8Array(size);
  buf.fill(0x3c);
  return await digestBytes(buf);
}
export async function recv10mb(size) {
  const place = await returnBytes(size);
  const raw = __exact_turn_host("@take", place);
  const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  return bytes.length + bytes[bytes.length - 1];
}
export { __exactLocalPump };
"#;
    let ibc = exact_js_ibex_compile::compile_module("app.ts", js)
        .unwrap()
        .bytes;
    let config = EngineConfig {
        memory_limit_bytes: 128 * 1024 * 1024,
        ..EngineConfig::default()
    };
    let carrier = IbexAppCarrier::from_plan(plan, ibc, config)
        .unwrap()
        .with_local_arrays();

    let size = 10 * 1024 * 1024usize;
    let args = Value::list(vec![Value::Number(size as f64)]).to_bytes();

    // 1. 10 MB argument from app.ts -> package provider (with 0xfe sidecar framing).
    let mut arg_ns = Vec::with_capacity(5);
    let mut arg_peak = 0u64;
    let mut arg_big = 0u64;
    for i in 0..5 {
        if i == 1 {
            reset_allocs();
        }
        let t0 = Instant::now();
        let mut call = carrier.start_local_call("send10mb", &args);
        let reqs = call.take_requests();
        assert_eq!(reqs.len(), 1);
        let (arrays, _) = arrays::split(&reqs[0].args).unwrap();
        let checksum = arrays[0].len() as f64 + arrays[0][0] as f64;
        call.complete(reqs[0].id, Ok(Value::Number(checksum).to_bytes()))
            .unwrap();
        let Some(Reply::Called(Ok(out))) = call.take_reply() else {
            panic!("send10mb failed");
        };
        assert_eq!(
            Value::from_bytes(&out).unwrap(),
            Value::Number(size as f64 + 0x3c as f64)
        );
        arg_ns.push(t0.elapsed().as_nanos());
        if i == 1 {
            let (p, b) = finish_allocs();
            arg_peak = p;
            arg_big = b;
        }
    }
    arg_ns.sort_unstable();
    println!(
        "BENCH_APP_TS_10MB_ARG p50={:.2}ms p95={:.2}ms peak_heap_mb={:.2} big_allocs={arg_big}",
        pct(&arg_ns, 50, 100) as f64 / 1e6,
        pct(&arg_ns, 95, 100) as f64 / 1e6,
        arg_peak as f64 / (1024.0 * 1024.0),
    );

    // 2. 10 MB result from package provider -> app.ts (with 0xfe sidecar framing).
    let mut ret_ns = Vec::with_capacity(5);
    let mut ret_peak = 0u64;
    let mut ret_big = 0u64;
    for i in 0..5 {
        if i == 1 {
            reset_allocs();
        }
        let t0 = Instant::now();
        let mut call = carrier.start_local_call("recv10mb", &args);
        let reqs = call.take_requests();
        assert_eq!(reqs.len(), 1);
        let payload = vec![0x5au8; size];
        let framed = arrays::frame(&[payload], &Value::str("@0").to_bytes());
        call.complete(reqs[0].id, Ok(framed)).unwrap();
        let reply = call.take_reply();
        let Some(Reply::Called(Ok(out))) = reply else {
            panic!("recv10mb failed: {reply:?}");
        };
        assert_eq!(
            Value::from_bytes(&out).unwrap(),
            Value::Number(size as f64 + 0x5a as f64)
        );
        ret_ns.push(t0.elapsed().as_nanos());
        if i == 1 {
            let (p, b) = finish_allocs();
            ret_peak = p;
            ret_big = b;
        }
    }
    ret_ns.sort_unstable();
    println!(
        "BENCH_APP_TS_10MB_RET p50={:.2}ms p95={:.2}ms peak_heap_mb={:.2} big_allocs={ret_big}",
        pct(&ret_ns, 50, 100) as f64 / 1e6,
        pct(&ret_ns, 95, 100) as f64 / 1e6,
        ret_peak as f64 / (1024.0 * 1024.0),
    );
}
