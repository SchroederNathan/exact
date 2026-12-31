//! Isolated JNI shim tests covering global-ref balance, TLS/detach lifecycle, concurrent direct
//! calls, `take_platform` write-once behavior, and `JniBridge` visibility (LLP 1279, step 1).
//!
//! Kept in its own process so process-wide JNI shim counters (`g_open_global_refs`,
//! `g_class_loader`) never race with parallel tests in `tests/kotlin.rs`.
#![cfg(exact_kotlin_jvm)]

use exact_js_value::slab::{encode_rows, ColumnKind, SlabLayout, StringOffsetUnit};
use exact_library_abi as abi;
use exact_library_carrier::{Carrier, Failure, Library, Request, Services, Table, Token};
use exact_library_kotlin_fixture::{
    ensure_jvm, exact_library_careless_kotlin, exact_library_notes_kotlin, kotlin_best_direct,
    kotlin_best_primitive, kotlin_best_reused, kotlin_shim_open_global_refs,
    kotlin_test_check_jni_bridge_private, kotlin_test_counting_loader_hits,
    kotlin_test_get_java_vm, kotlin_test_make_counting_loader, kotlin_test_open_mid_failure_closes,
    kotlin_test_second_loader_registers_natives, Best, SDK_JAR,
};
use exact_plan::Value;
use std::{
    ffi::c_void,
    sync::{mpsc::channel, Arc, Barrier},
    time::Duration,
};

const LONG: Duration = Duration::from_secs(10);

struct Offline;

impl Services for Offline {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }
    fn service(&mut self, _: exact_library_carrier::ServiceOp) {}
}

fn orders(rows: u32) -> (Table, Best) {
    let layout = SlabLayout::from_fields(
        None,
        vec![
            ("price".into(), ColumnKind::F64, false),
            ("quantity".into(), ColumnKind::F64, false),
            ("active".into(), ColumnKind::Bool, false),
            ("name".into(), ColumnKind::String, false),
        ],
    )
    .unwrap();
    let mut best = Best::default();
    let mut most = 0.0;
    let mut random = 1u32;
    let row = |row| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let price = f64::from(random >> 16);
        let quantity = f64::from(random >> 8 & 0xff);
        let active = random >> 31 == 1;
        if active {
            best.total += price * quantity;
            if best.active == 0 || price * quantity > most {
                (most, best.row) = (price * quantity, row);
            }
            best.active += 1;
        }
        Value::record(vec![
            Value::Number(price),
            Value::Number(quantity),
            Value::Bool(active),
            Value::str(&format!("order {row}")),
        ])
    };
    let rows: Vec<_> = (0..rows).map(row).collect();
    let bytes = encode_rows(&rows, &layout, StringOffsetUnit::Utf8Bytes).unwrap();
    (Table::new(&bytes), best)
}

fn ask_sync(
    carrier: &Carrier,
    source: &str,
    args: Vec<Value>,
    tables: Vec<Table>,
) -> Result<Value, Failure> {
    let (tx, rx) = channel();
    carrier.ask(source, Value::list(args).to_bytes(), tables, move |ans| {
        let _ = tx.send(ans);
    });
    rx.recv_timeout(LONG)
        .expect("call answered")
        .map(|val| match val {
            exact_library_carrier::AnswerValue::Bytes(bytes) => Value::from_bytes(&bytes).unwrap(),
            exact_library_carrier::AnswerValue::Table(_) => panic!("expected Value answer"),
        })
}

/// Runs all isolated JNI shim assertions sequentially in one process so process-wide JNI state
/// (`g_open_global_refs`, `g_class_loader`, first-call direct cache init) is deterministic.
#[test]
fn jni_shim_lifecycle_visibility_concurrency_and_platform() {
    ensure_jvm();

    // 1. Finding 4.1: JniBridge.nativeWake and JNI entry methods must be private.
    let mut failures = Vec::new();
    let vis = unsafe { kotlin_test_check_jni_bridge_private() };
    if vis != 0 {
        failures.push(format!("4.1 JniBridge visibility check returned {vis}"));
    }

    // 2. Finding 2.5: concurrent first-time direct calls from 8 threads share no data race.
    let (table, expected) = orders(128);
    let table = Arc::new(table);
    let barrier = Arc::new(Barrier::new(8));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let table = table.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            let bytes = table.bytes();
            let view = abi::View {
                handle: 1,
                bytes: abi::Bytes {
                    data: bytes.as_ptr(),
                    length: bytes.len(),
                },
            };
            barrier.wait();
            for _ in 0..50 {
                let mut d1 = Best::default();
                let mut d2 = Best::default();
                let mut d3 = Best::default();
                assert_eq!(unsafe { kotlin_best_direct(&view, &mut d1) }, 0);
                assert_eq!(unsafe { kotlin_best_reused(&view, &mut d2) }, 0);
                assert_eq!(unsafe { kotlin_best_primitive(&view, &mut d3) }, 0);
                assert_eq!(d1, expected);
                assert_eq!(d2, expected);
                assert_eq!(d3, expected);
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(
        unsafe { kotlin_shim_open_global_refs() },
        0,
        "direct-call TLS global refs must be freed when threads exit"
    );

    // 3. Finding 2.7: calling `kotlin_best_direct` after `kotlin_close` detaches the thread must
    //    re-attach cleanly, and `destroy_direct_tls` must free `out_bb`/`in_bb` even if detached.
    unsafe extern "C" fn noop_wake(_: *mut c_void, _: u64) {}
    let lib: &'static abi::Library = unsafe { &*exact_library_notes_kotlin(&abi::Platform::NONE) };
    let table_for_tls = table.clone();
    let after_close_rc = std::thread::spawn(move || {
        let host = abi::Host {
            opening: 1,
            context: std::ptr::null_mut(),
            wake: noop_wake,
        };
        let app = unsafe { (lib.open)(&host) };
        assert!(!app.is_null());

        let bytes = table_for_tls.bytes();
        let view = abi::View {
            handle: 1,
            bytes: abi::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len(),
            },
        };
        let mut out = Best::default();
        assert_eq!(unsafe { kotlin_best_direct(&view, &mut out) }, 0);
        assert_eq!(unsafe { kotlin_best_reused(&view, &mut out) }, 0);

        // `close` detaches this thread because `open` attached it.
        unsafe { (lib.close)(app) };

        // A later direct call on this same thread must still succeed by re-attaching.
        let mut after_close = Best::default();
        let rc = unsafe { kotlin_best_direct(&view, &mut after_close) };
        if rc == 0 {
            assert_eq!(after_close, expected);
        }
        rc
    })
    .join()
    .unwrap();
    if after_close_rc != 0 {
        failures.push(format!(
            "2.7 kotlin_best_direct after kotlin_close detached thread returned {after_close_rc}"
        ));
    }
    let refs_after_1 = unsafe { kotlin_shim_open_global_refs() };
    if refs_after_1 != 0 {
        failures.push(format!(
            "2.7 global refs after close+direct+exit: {refs_after_1}"
        ));
    }

    // Also verify a thread that exits immediately after `open` + `best_direct` + `close` (while
    // detached) still frees its TLS global refs in `destroy_direct_tls`.
    let table_for_tls2 = table.clone();
    std::thread::spawn(move || {
        let host = abi::Host {
            opening: 2,
            context: std::ptr::null_mut(),
            wake: noop_wake,
        };
        let app = unsafe { (lib.open)(&host) };
        assert!(!app.is_null());
        let bytes = table_for_tls2.bytes();
        let view = abi::View {
            handle: 1,
            bytes: abi::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len(),
            },
        };
        let mut out = Best::default();
        assert_eq!(unsafe { kotlin_best_direct(&view, &mut out) }, 0);
        assert_eq!(unsafe { kotlin_best_reused(&view, &mut out) }, 0);
        unsafe { (lib.close)(app) };
        // Thread exits while detached: `destroy_direct_tls` must temporarily attach to free refs.
    })
    .join()
    .unwrap();
    let refs_after_2 = unsafe { kotlin_shim_open_global_refs() };
    if refs_after_2 != 0 {
        failures.push(format!(
            "2.7 destroy_direct_tls leaked global refs when thread exited detached: {refs_after_2}"
        ));
    }

    // 4. Finding 5.1b: isolated 10,000-turn local-ref check and 20 open/crash/close global-ref check.
    let library = unsafe { Library::new(lib) }.unwrap();
    let carrier = Carrier::start(library.clone(), |_| Offline);
    let (small_table, small_expected) = orders(16);
    for round in 1..=5_000u32 {
        assert_eq!(
            ask_sync(&carrier, "count", vec![], vec![]),
            Ok(Value::record(vec![
                Value::Number(f64::from(round)),
                Value::Bool(false),
            ]))
        );
    }
    assert_eq!(
        ask_sync(&carrier, "sum", vec![Value::Number(1.0)], vec![small_table],),
        Ok(Value::Number(small_expected.total))
    );
    for round in 5_001..=10_000u32 {
        assert_eq!(
            ask_sync(&carrier, "count", vec![], vec![]),
            Ok(Value::record(vec![
                Value::Number(f64::from(round)),
                Value::Bool(false),
            ]))
        );
    }
    carrier.close();

    for _ in 0..20 {
        let c = Carrier::start(library.clone(), |_| Offline);
        assert!(ask_sync(&c, "count", vec![], vec![]).is_ok());
        assert!(matches!(
            ask_sync(&c, "crash", vec![], vec![]),
            Err(Failure::Unavailable(_))
        ));
        assert_eq!(
            ask_sync(&c, "count", vec![], vec![]),
            Ok(Value::record(vec![Value::Number(1.0), Value::Bool(true)]))
        );
        c.close();
    }
    let refs_after_sessions = unsafe { kotlin_shim_open_global_refs() };
    if refs_after_sessions != 0 {
        failures.push(format!(
            "5.1b closed libraries left {refs_after_sessions} open global refs"
        ));
    }

    // 5. `take_platform` takes the first loader, accepts the same loader and `{ vm, NULL }`, and
    //    refuses any different class loader by returning NULL.
    let loader = unsafe { kotlin_test_make_counting_loader() };
    let loader2 = unsafe { kotlin_test_make_counting_loader() };
    assert!(!loader.is_null() && !loader2.is_null());
    let vm = unsafe { kotlin_test_get_java_vm() };
    assert!(!vm.is_null());
    let p_loader_only = abi::Platform {
        java_vm: std::ptr::null_mut(),
        class_loader: loader,
    };
    let p_other_loader = abi::Platform {
        java_vm: vm,
        class_loader: loader2,
    };
    let p_vm_only = abi::Platform {
        java_vm: vm,
        class_loader: std::ptr::null_mut(),
    };
    let (lib_after, lib_same, lib_diff) = unsafe {
        let _ = exact_library_notes_kotlin(&p_loader_only);
        (
            exact_library_notes_kotlin(&p_vm_only),
            exact_library_notes_kotlin(&p_loader_only),
            exact_library_notes_kotlin(&p_other_loader),
        )
    };
    if lib_after.is_null() || lib_same != lib_after || !lib_diff.is_null() {
        failures.push(format!(
            "2.8 take_platform loader binding mismatch: after={lib_after:p} same={lib_same:p} diff={lib_diff:p}"
        ));
    }
    let c = Carrier::start(unsafe { Library::new(lib_after) }.unwrap(), |_| Offline);
    assert_eq!(
        ask_sync(&c, "count", vec![], vec![]),
        Ok(Value::record(vec![Value::Number(1.0), Value::Bool(false)]))
    );
    c.close();
    let hits = unsafe { kotlin_test_counting_loader_hits() };
    if hits <= 0 {
        failures.push(format!(
            "2.8 take_platform failed to keep counting class loader (hits={hits})"
        ));
    }

    // 6. Two openings on the same native thread: closing the first must never detach the thread
    //    while the second is still live; thread exit detaches via TLS destructor.
    let two_openings_rc = std::thread::spawn(move || {
        let h1 = abi::Host {
            opening: 10,
            context: std::ptr::null_mut(),
            wake: noop_wake,
        };
        let h2 = abi::Host {
            opening: 11,
            context: std::ptr::null_mut(),
            wake: noop_wake,
        };
        let a1 = unsafe { (lib.open)(&h1) };
        let a2 = unsafe { (lib.open)(&h2) };
        assert!(!a1.is_null() && !a2.is_null());
        unsafe { (lib.close)(a1) };

        let opened_event = Value::list(vec![Value::list(vec![
            Value::Number(f64::from(abi::event::OPENED)),
            Value::Bool(false),
        ])])
        .to_bytes();
        let events = abi::Batch {
            records: abi::Bytes {
                data: opened_event.as_ptr(),
                length: opened_event.len(),
            },
            views: std::ptr::null(),
            view_count: 0,
        };
        let mut work = abi::Batch {
            records: abi::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: std::ptr::null(),
            view_count: 0,
        };
        let turn_rc = unsafe { (lib.turn)(a2, &events, &mut work) };
        unsafe { (lib.release)(a2) };

        // 7. Invalid view_count (overflowing jint or non-zero with null views) is rejected safely.
        let huge = abi::Batch {
            records: abi::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: std::ptr::null(),
            view_count: usize::MAX,
        };
        let huge_rc = unsafe { (lib.turn)(a2, &huge, &mut work) };
        unsafe { (lib.close)(a2) };
        (turn_rc, huge_rc)
    })
    .join()
    .unwrap();
    if two_openings_rc != (0, 2) {
        failures.push(format!(
            "two-openings / bounded view_count returned {two_openings_rc:?}, expected (0, 2)"
        ));
    }

    // 8. RegisterNatives runs per JniBridge class (a second isolated ClassLoader wakes cleanly).
    static SECOND_WAKE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    unsafe extern "C" fn record_wake(_: *mut c_void, opening: u64) {
        SECOND_WAKE.store(opening, std::sync::atomic::Ordering::SeqCst);
    }
    let sdk_jar = std::ffi::CString::new(SDK_JAR).unwrap();
    let wake_host = abi::Host {
        opening: 77,
        context: std::ptr::null_mut(),
        wake: record_wake,
    };
    let second_rc =
        unsafe { kotlin_test_second_loader_registers_natives(sdk_jar.as_ptr(), &wake_host) };
    if second_rc != 0 || SECOND_WAKE.load(std::sync::atomic::Ordering::SeqCst) != 77 {
        failures.push(format!(
            "second ClassLoader RegisterNatives failed: rc={second_rc}, wake={}",
            SECOND_WAKE.load(std::sync::atomic::Ordering::SeqCst)
        ));
    }

    // 9. Per-library class loader isolation: setting a loader on `notes` does not affect `careless`.
    let hits_before_careless = unsafe { kotlin_test_counting_loader_hits() };
    let careless_lib = unsafe { &*exact_library_careless_kotlin(&abi::Platform::NONE) };
    let careless_host = abi::Host {
        opening: 78,
        context: std::ptr::null_mut(),
        wake: noop_wake,
    };
    let careless_app = unsafe { (careless_lib.open)(&careless_host) };
    assert!(!careless_app.is_null());
    unsafe { (careless_lib.close)(careless_app) };
    let hits_after_careless = unsafe { kotlin_test_counting_loader_hits() };
    if hits_after_careless != hits_before_careless {
        failures.push(format!(
            "notes class loader leaked into careless library ({hits_before_careless} -> {hits_after_careless})"
        ));
    }

    // 10. Mid-open failure closes the Java session and leaks zero global refs.
    let mid_rc = unsafe { kotlin_test_open_mid_failure_closes(&careless_host) };
    let refs_after_mid = unsafe { kotlin_shim_open_global_refs() };
    if mid_rc != 0 || refs_after_mid != 0 {
        failures.push(format!(
            "mid-open failure cleanup: rc={mid_rc}, refs={refs_after_mid}"
        ));
    }

    // 11. Flat-record list parameter crosses through exact_library_session::Libraries into app.kt
    // over JNI as a direct ByteBuffer IBSL v1 table view.
    {
        use exact_engine_api::{Call, Reply as EngineReply};
        use exact_library_session::{AppLibraries, Libraries, NoNetwork};
        use exact_plan::{builder::PlanBuilder, TypeKind};

        let mut pb = PlanBuilder::new(0, 0);
        let num = pb.primitive(TypeKind::Number);
        let boolean = pb.primitive(TypeKind::Bool);
        let string = pb.primitive(TypeKind::String);
        let order = pb.record(
            "Order",
            &[
                ("price", num),
                ("quantity", num),
                ("active", boolean),
                ("name", string),
            ],
        );
        let orders_list = pb.list(order);
        pb.source("sum", &[orders_list, num], num);
        let plan = pb.finish().unwrap();

        let (wake_tx, wake_rx) = channel();
        let mut libs: Libraries<u64> = Libraries::new(move || {
            let _ = wake_tx.send(());
        });
        static NOTES_ENTRIES: [abi::Entry; 1] = [exact_library_notes_kotlin];
        let app = AppLibraries::linked(&NOTES_ENTRIES, "");
        unsafe { libs.install(&app, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) }.unwrap();
        libs.set_plan(&plan);

        let args = Value::list(vec![
            Value::list(vec![
                Value::record(vec![
                    Value::Number(12.5),
                    Value::Number(2.0),
                    Value::Bool(true),
                    Value::str("coffee"),
                ]),
                Value::record(vec![
                    Value::Number(4.0),
                    Value::Number(5.0),
                    Value::Bool(true),
                    Value::str("tea"),
                ]),
                Value::record(vec![
                    Value::Number(30.0),
                    Value::Number(1.0),
                    Value::Bool(false),
                    Value::str("kettle"),
                ]),
            ]),
            Value::Number(1.0),
        ])
        .to_bytes();
        let mut calls = vec![Call {
            capability: 1,
            target: "total".into(),
            source: "sum".into(),
            args,
        }];
        libs.take(&mut calls, |cap| *cap);
        assert!(calls.is_empty(), "Kotlin library must claim `sum`");
        wake_rx.recv_timeout(LONG).expect("JNI sum answered");
        let answers = libs.answers();
        assert_eq!(answers.len(), 1);
        let got = match &answers[0].1 {
            EngineReply::Called(Ok(bytes)) => Value::from_bytes(bytes).unwrap(),
            other => panic!("unexpected JNI session reply: {other:?}"),
        };
        assert_eq!(got, Value::Number(45.0));
    }

    assert!(
        failures.is_empty(),
        "JNI shim failures:\n{}",
        failures.join("\n")
    );
}
