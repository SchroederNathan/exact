//! The shared library tests plus Kotlin-specific dispatcher, JNI, codec, and limit tests
//! (LLP 1279, step 1).
#![cfg(exact_kotlin_jvm)]

use exact_js_value::slab::{encode_rows, ColumnKind, SlabLayout, StringOffsetUnit};
use exact_library_abi as abi;
use exact_library_carrier::{
    Answer, Carrier, Export, Failure, Library, Replies, Reply, Request, Services, Table, Token,
};
use exact_library_fixtures::{Best, BestFunction, SOURCES, TYPES};
use exact_library_kotlin_fixture::{
    ensure_jvm, exact_library_careless_kotlin, exact_library_notes_kotlin,
    exact_library_waiting_kotlin, kotlin_best_direct, kotlin_best_primitive, kotlin_best_reused,
    kotlin_careless_load_bg_status, kotlin_careless_reset_bg_status,
    kotlin_careless_take_read_at_close, kotlin_value_encode_sample, kotlin_value_roundtrip,
    Best as KotlinBest,
};
use exact_plan::Value;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{channel, Receiver, Sender},
        Mutex,
    },
    time::Duration,
};

fn libraries() -> Vec<(&'static str, Library)> {
    ensure_jvm();
    let kotlin = unsafe {
        Library::new(exact_library_notes_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    };
    vec![("Kotlin", kotlin.unwrap())]
}

include!("../../../carrier/tests/shared/suite.rs");

fn careless() -> Session {
    ensure_jvm();
    let library = unsafe {
        Library::new(exact_library_careless_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    }
    .unwrap();
    Session::new(library)
}

#[test]
fn kotlin_value_codec_matches_rust_byte_for_byte() {
    ensure_jvm();

    // 1. Sample record from `app-library/sdk/src/value.rs` encoded on both sides.
    let rust_sample = exact_app::__private::Value::Record(vec![
        exact_app::__private::Value::Number(-1.5),
        exact_app::__private::Value::Bool(true),
        "héllo".into(),
        exact_app::__private::Value::Unit,
        exact_app::__private::Value::Option(None),
        exact_app::__private::Value::some(exact_app::__private::Value::List(vec![
            "".into(),
            exact_app::__private::Value::Number(9e15),
        ])),
    ]);
    let mut rust_bytes = Vec::new();
    rust_sample.encode(&mut rust_bytes);
    let plan = Value::from_bytes(&rust_bytes).unwrap();
    assert_eq!(plan.to_bytes(), rust_bytes);

    let mut kotlin_bytes = vec![0u8; 256];
    let len = unsafe { kotlin_value_encode_sample(kotlin_bytes.as_mut_ptr(), kotlin_bytes.len()) };
    assert!(len > 0);
    kotlin_bytes.truncate(len as usize);
    assert_eq!(kotlin_bytes, rust_bytes);

    // 2. Round-trip rich values through Kotlin decode + encode and compare exact bytes.
    let cases = [
        exact_app::__private::Value::Number(0.0),
        exact_app::__private::Value::Number(-0.0),
        exact_app::__private::Value::Number(f64::MIN_POSITIVE),
        exact_app::__private::Value::Bool(false),
        exact_app::__private::Value::Bool(true),
        exact_app::__private::Value::Text("".into()),
        exact_app::__private::Value::Text("héllo 🚀 日本語".into()),
        exact_app::__private::Value::Unit,
        exact_app::__private::Value::Option(None),
        exact_app::__private::Value::some(exact_app::__private::Value::Option(None)),
        exact_app::__private::Value::List(vec![]),
        exact_app::__private::Value::Record(vec![]),
        rust_sample,
    ];
    for case in &cases {
        let mut encoded = Vec::new();
        case.encode(&mut encoded);
        let mut out = vec![0u8; encoded.len() + 16];
        let written = unsafe {
            kotlin_value_roundtrip(encoded.as_ptr(), encoded.len(), out.as_mut_ptr(), out.len())
        };
        assert_eq!(written as usize, encoded.len());
        assert_eq!(&out[..encoded.len()], &encoded[..]);

        for end in 0..encoded.len() {
            let cut = unsafe {
                kotlin_value_roundtrip(encoded.as_ptr(), end, out.as_mut_ptr(), out.len())
            };
            assert_eq!(cut, -1, "truncated at {end}");
        }
        let mut with_tail = encoded.clone();
        with_tail.push(0);
        let tail = unsafe {
            kotlin_value_roundtrip(
                with_tail.as_ptr(),
                with_tail.len(),
                out.as_mut_ptr(),
                out.len(),
            )
        };
        assert_eq!(tail, -1);
    }

    // 3. Nesting limit: 64 levels decode; 65 levels are rejected, matching Rust `DEEPEST`.
    let nested = |depth: usize| {
        let mut v = exact_app::__private::Value::Unit;
        for _ in 0..depth {
            v = exact_app::__private::Value::some(v);
        }
        let mut out = Vec::new();
        v.encode(&mut out);
        out
    };
    let mut scratch = vec![0u8; 256];
    let ok64 = nested(64);
    assert_eq!(
        unsafe {
            kotlin_value_roundtrip(
                ok64.as_ptr(),
                ok64.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        ok64.len() as isize
    );
    let fail65 = nested(65);
    assert_eq!(
        unsafe {
            kotlin_value_roundtrip(
                fail65.as_ptr(),
                fail65.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        -1
    );

    // 4. Invalid UTF-8 in text is rejected.
    let invalid_utf8 = [2u8, 2, 0, 0, 0, 0xFF, 0xFE];
    assert_eq!(
        unsafe {
            kotlin_value_roundtrip(
                invalid_utf8.as_ptr(),
                invalid_utf8.len(),
                scratch.as_mut_ptr(),
                scratch.len(),
            )
        },
        -1
    );
}

#[test]
fn kotlin_table_is_direct_read_only_bytebuffer_and_all_best_variants_agree() {
    ensure_jvm();
    let session = careless();
    let data: Vec<u8> = (0u8..64).collect();
    let (_, checked) = session.ask_with("direct buffer checks", vec![], vec![Table::new(&data)]);
    assert_eq!(
        value(&checked),
        Ok(Value::record(vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
        ]))
    );
    session.carrier.close();

    // Compare all three direct-function JNI variants against `orders(4_096)`.
    let (table, expected) = orders(4_096);
    let bytes = table.bytes();
    let view = abi::View {
        handle: 1,
        bytes: abi::Bytes {
            data: bytes.as_ptr(),
            length: bytes.len(),
        },
    };
    let want = KotlinBest {
        total: expected.total,
        active: expected.active,
        row: expected.row,
    };
    for (name, func) in [
        (
            "bestDirect",
            kotlin_best_direct as unsafe extern "C" fn(*const abi::View, *mut KotlinBest) -> i32,
        ),
        ("bestReused", kotlin_best_reused),
        ("bestPrimitive", kotlin_best_primitive),
    ] {
        let mut found = KotlinBest::default();
        assert_eq!(unsafe { func(&view, &mut found) }, 0, "{name}");
        assert_eq!(found, want, "{name}");
    }
}

#[test]
fn kotlin_dispatcher_stays_on_turn_thread_and_wakes_from_other_threads() {
    let session = careless();
    let checked = session.ask("thread checks", vec![]);
    let (token, _) = session.sent();
    session.replies.give(token, ok(200, ""));
    let Value::Record(fields) = value(&checked).unwrap() else {
        panic!("expected record");
    };
    assert_eq!(
        fields[0],
        Value::Bool(true),
        "suspend helper on turn thread"
    );
    assert_eq!(fields[1], Value::Bool(true), "after yield on turn thread");
    assert_eq!(fields[2], Value::Bool(true), "async child on turn thread");
    assert_eq!(
        fields[3],
        Value::Bool(true),
        "after HTTP reply on turn thread"
    );
    assert_eq!(
        fields[4],
        Value::Bool(true),
        "exact.app.thread ran off turn thread"
    );
    assert_eq!(
        fields[5],
        Value::Bool(true),
        "after exact.app.thread woke Exact on turn thread"
    );
    assert_eq!(
        fields[6],
        Value::Bool(true),
        "raw foreign Thread resumed continuation off turn thread"
    );
    assert_eq!(
        fields[7],
        Value::Bool(true),
        "after foreign Thread resume, coroutine ran on turn thread"
    );
    session.carrier.close();
}

#[test]
fn a_table_that_is_kept_twice_stays_until_both_are_released() {
    ensure_jvm();
    static KEEPS: AtomicU32 = AtomicU32::new(0);
    static RELEASES: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn spy_turn(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        let base = unsafe { &*exact_library_careless_kotlin(&exact_library_abi::Platform::NONE) };
        let rc = unsafe { (base.turn)(app, events, work) };
        if rc == 0 {
            let out = unsafe { &*work };
            if out.records.length > 0 && !out.records.data.is_null() {
                let bytes =
                    unsafe { std::slice::from_raw_parts(out.records.data, out.records.length) };
                if let Ok(Value::List(records)) = Value::from_bytes(bytes) {
                    for rec in records.iter() {
                        if let Value::List(fields) = rec {
                            if let Some(Value::Number(kind)) = fields.first() {
                                if *kind == f64::from(abi::work::KEEP) {
                                    KEEPS.fetch_add(1, Ordering::Relaxed);
                                } else if *kind == f64::from(abi::work::RELEASE) {
                                    RELEASES.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                }
            }
        }
        rc
    }
    let base = unsafe { &*exact_library_careless_kotlin(&exact_library_abi::Platform::NONE) };
    let wrapped = Box::leak(Box::new(abi::Library {
        turn: spy_turn,
        ..*base
    }));
    KEEPS.store(0, Ordering::Relaxed);
    RELEASES.store(0, Ordering::Relaxed);

    let session = Session::new(unsafe { Library::new(wrapped) }.unwrap());
    let table = Table::new(&[1; 100_000]);
    let (_, sum) = session.ask_with("keep twice", vec![], vec![table]);
    let (token, _) = session.sent();
    // `k1` closed before sending HTTP GET, while `k2` is still live: must not have released yet.
    assert_eq!(KEEPS.load(Ordering::Relaxed), 1, "coalesced into one KEEP");
    assert_eq!(
        RELEASES.load(Ordering::Relaxed),
        0,
        "must not emit RELEASE while second Kept is live"
    );
    session.replies.give(token, ok(200, ""));
    assert_eq!(value(&sum), Ok(Value::Number(100_000.0)));
    assert_eq!(
        RELEASES.load(Ordering::Relaxed),
        1,
        "must emit exactly one RELEASE when final Kept closes"
    );
    // A library that released a table too often would have ended and restarted.
    let sent = session.ask("send", vec![]);
    for _ in 0..3 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sent), Ok(Value::Number(3.0)));
    session.carrier.close();
}

#[test]
fn a_kept_table_stays_when_one_of_two_coroutines_is_cancelled() {
    let session = careless();
    let table = Table::new(&[1; 100_000]);
    let (_, sum) = session.ask_with("keep and cancel", vec![], vec![table]);
    session.replies.give(session.sent().0, ok(200, ""));
    assert_eq!(value(&sum), Ok(Value::Number(100_000.0)));
    session.carrier.close();
}

#[test]
fn a_call_that_always_yields_holds_no_other_and_close_is_bounded() {
    let session = careless();
    let spins = session.ask("spin", vec![]);
    assert_eq!(session.get("sign out", vec![]), Ok(Value::Number(0.0)));
    assert!(matches!(value(&spins), Err(Failure::Unavailable(_))));

    let (spin, _spins) = session.ask_with("spin", vec![], vec![]);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held), Ok(Value::Number(1.0)));
    session.carrier.drop_call(spin);
    close_bounded(session.carrier);

    // Even a coroutine that catches cancellation must not prevent `close` from ending.
    let session = careless();
    let stuck = session.ask("spin uncooperative", vec![]);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1, 2])]);
    assert_eq!(value(&held), Ok(Value::Number(2.0)));
    close_bounded(session.carrier);
    assert!(matches!(value(&stuck), Err(Failure::Unavailable(_))));
}

#[test]
fn native_batches_and_kept_tables_have_no_16_mib_or_256_mib_cap() {
    let session = careless();
    let large = session.ask("large", vec![]);
    assert_eq!(value(&large).unwrap().text().len(), 18usize << 20);

    let post = session.ask("large post", vec![]);
    let (token, req) = session.sent();
    assert_eq!(req.body.unwrap().bytes().len(), 18usize << 20);
    session.replies.give(token, ok(201, ""));
    assert_eq!(value(&post), Ok(Value::Number(201.0)));

    let chunk = Table::new(&vec![7u8; 96usize << 20]);
    let mut kept_calls = Vec::new();
    for _ in 0..3 {
        let (_, ans) = session.ask_with("keep large", vec![], vec![chunk.clone()]);
        kept_calls.push(ans);
    }
    let tokens: Vec<_> = (0..3).map(|_| session.sent().0).collect();
    for token in tokens {
        session.replies.give(token, ok(200, ""));
    }
    for ans in kept_calls {
        assert_eq!(value(&ans), Ok(Value::Number((96usize << 20) as f64)));
    }
    session.carrier.close();
}

#[test]
fn a_call_dropped_in_the_same_batch_never_runs() {
    ensure_jvm();
    let library = unsafe {
        Library::new(exact_library_notes_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    }
    .unwrap();
    let session = Session::new(library);
    assert_eq!(session.get("count", vec![]), Ok(count(1, false)));

    let open = session.block();
    let (dropped_count, _) = session.ask_with("count", vec![], vec![]);
    session.carrier.drop_call(dropped_count);
    let (dropped_signout, _) = session.ask_with("signOut", vec![], vec![]);
    session.carrier.drop_call(dropped_signout);
    drop(open);

    assert_eq!(session.get("count", vec![]), Ok(count(3, false)));
    assert_eq!(session.get("count", vec![]), Ok(count(4, false)));
    session.carrier.close();
}

#[test]
fn malformed_events_return_code_two_without_truncating() {
    ensure_jvm();
    unsafe extern "C" fn noop_wake(_: *mut c_void, _: u64) {}
    let lib = unsafe { &*exact_library_careless_kotlin(&abi::Platform::NONE) };
    let host = abi::Host {
        opening: 1,
        context: std::ptr::null_mut(),
        wake: noop_wake,
    };
    let app = unsafe { (lib.open)(&host) };
    assert!(!app.is_null());

    let run_turn = |records: &[u8], views: &[abi::View]| -> i32 {
        let events = abi::Batch {
            records: abi::Bytes {
                data: records.as_ptr(),
                length: records.len(),
            },
            views: if views.is_empty() {
                std::ptr::null()
            } else {
                views.as_ptr()
            },
            view_count: views.len(),
        };
        let mut work = abi::Batch {
            records: abi::Bytes {
                data: std::ptr::null(),
                length: 0,
            },
            views: std::ptr::null(),
            view_count: 0,
        };
        let rc = unsafe { (lib.turn)(app, &events, &mut work) };
        if rc == 0 {
            unsafe { (lib.release)(app) };
        }
        rc
    };

    let opened = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::OPENED)),
        Value::Bool(false),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&opened, &[]), 0);

    // Malformed encoding must return code 2 (not collapsed to 1).
    assert_eq!(run_turn(&[255], &[]), 2);

    // Out-of-range event kind (2^32 + 1) must not truncate to EVENT_OPENED.
    let bad_kind = Value::list(vec![Value::list(vec![
        Value::Number(4_294_967_297.0),
        Value::Bool(false),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_kind, &[]), 2);

    let one_byte = [1u8];
    let one_view = [abi::View {
        handle: 1,
        bytes: abi::Bytes {
            data: one_byte.as_ptr(),
            length: one_byte.len(),
        },
    }];

    // Out-of-range view index (2^32) must not truncate to 0.
    let bad_place = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::CALL)),
        Value::Number(1.0),
        Value::str("hold"),
        Value::list(vec![]),
        Value::list(vec![Value::Number(4_294_967_296.0)]),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_place, &one_view), 2);

    // Out-of-range HTTP status (2^32 + 200) must not truncate to 200.
    let bad_status = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::REPLY)),
        Value::Number(1.0),
        Value::Number(4_294_967_496.0),
        Value::list(vec![]),
        Value::Number(0.0),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_status, &one_view), 2);

    // Malformed reply headers must return code 2 without truncating or throwing.
    let bad_reply_headers = Value::list(vec![Value::list(vec![
        Value::Number(f64::from(abi::event::REPLY)),
        Value::Number(1.0),
        Value::Number(200.0),
        Value::list(vec![Value::list(vec![Value::str("only-name")])]),
        Value::Number(0.0),
    ])])
    .to_bytes();
    assert_eq!(run_turn(&bad_reply_headers, &one_view), 2);

    unsafe { (lib.close)(app) };
}

fn close_bounded(carrier: Carrier) {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        carrier.close();
        let _ = tx.send(());
    });
    rx.recv_timeout(LONG)
        .expect("carrier.close() did not finish within limit");
}

static PROBE_LOCK: Mutex<()> = Mutex::new(());

fn block_careless(session: &Session) -> Sender<()> {
    let (inside, entered) = channel();
    let (open, gate) = channel::<()>();
    let none = Value::list(vec![]).to_bytes();
    session.carrier.ask("noop", none, vec![], move |_| {
        inside.send(()).unwrap();
        let _ = gate.recv();
    });
    entered.recv_timeout(LONG).unwrap();
    open
}

#[test]
fn close_waits_for_kept_readers_even_when_calls_are_still_live() {
    ensure_jvm();
    let _guard = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Case A: raw Thread reading Kept inside `use { suspendCoroutine { ... } }` (`liveCalls > 0`).
    unsafe { kotlin_careless_reset_bg_status() };
    let session = careless();
    let table = Table::new(&[0x5a; 32_768]);
    let (_, reader) = session.ask_with("bg kept thread", vec![], vec![table]);
    while session.get("bg entered", vec![]) != Ok(Value::Bool(true)) {
        assert!(waits(&reader));
    }
    close_bounded(session.carrier);
    assert_eq!(
        unsafe { kotlin_careless_load_bg_status() },
        2,
        "close() returned before raw Thread finished reading Kept"
    );
    assert!(matches!(value(&reader), Err(Failure::Unavailable(_))));

    // Case B: detached raw Thread reading Kept alongside an uncooperative spinning call.
    unsafe { kotlin_careless_reset_bg_status() };
    let session2 = careless();
    let table2 = Table::new(&[0x5a; 32_768]);
    let (_, started) = session2.ask_with("bg kept detached", vec![], vec![table2]);
    assert_eq!(value(&started), Ok(Value::Unit));
    while session2.get("bg entered", vec![]) != Ok(Value::Bool(true)) {}
    let stuck = session2.ask("spin uncooperative", vec![]);
    assert_eq!(session2.get("noop", vec![]), Ok(Value::Unit));
    close_bounded(session2.carrier);
    assert_eq!(
        unsafe { kotlin_careless_load_bg_status() },
        2,
        "close() skipped waiting for Kept while spin uncooperative was live"
    );
    assert!(matches!(value(&stuck), Err(Failure::Unavailable(_))));
}

#[test]
fn crash_mid_wave_does_not_drop_remaining_jobs() {
    let short = Duration::from_secs(3);
    let session = careless();
    let (_, kept_wait) = session.ask_with("keep and wait", vec![], vec![Table::new(&[1; 1024])]);
    let (tok, _) = session.sent();
    let open = block_careless(&session);
    let crashed = session.ask("crash", vec![]);
    session.replies.give(tok, ok(200, ""));
    drop(open);
    assert!(matches!(
        crashed.recv_timeout(short).expect("crash did not deadlock"),
        Err(Failure::Unavailable(_))
    ));
    assert!(matches!(
        kept_wait
            .recv_timeout(short)
            .expect("kept_wait ended cleanly"),
        Err(Failure::Unavailable(_))
    ));
    close_bounded(session.carrier);
}

#[test]
fn shared_deferred_wakes_all_awaiters() {
    let session = careless();
    let short = Duration::from_secs(2);

    // Two child coroutines awaiting one Deferred.
    let both = session.ask("shared deferred", vec![]);
    let (token, _) = session.sent();
    session.replies.give(token, ok(200, "tok"));
    let ans = value(&both);
    assert_eq!(ans, Ok(Value::str("tok:tok")));

    // Two separate calls awaiting one Deferred cached on App.
    let call1 = session.ask("shared token", vec![]);
    let (token2, _) = session.sent();
    let call2 = session.ask("shared token", vec![]);
    session.replies.give(token2, ok(200, "abc"));
    let a1 = value(&call1);
    let a2 = value(&call2);
    assert_eq!(a1, Ok(Value::str("abc")));
    assert_eq!(a2, Ok(Value::str("abc")));
    close_bounded(session.carrier);
    let _ = short;
}

#[test]
fn finishing_or_failing_parent_cancels_async_children() {
    ensure_jvm();
    static LAST_AGAIN: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn spy_turn(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        let base = unsafe { &*exact_library_careless_kotlin(&abi::Platform::NONE) };
        let rc = unsafe { (base.turn)(app, events, work) };
        if rc == 0 {
            let mut saw_again = 0u32;
            let out = unsafe { &*work };
            if out.records.length > 0 && !out.records.data.is_null() {
                let bytes =
                    unsafe { std::slice::from_raw_parts(out.records.data, out.records.length) };
                if let Ok(Value::List(records)) = Value::from_bytes(bytes) {
                    for rec in records.iter() {
                        if let Value::List(fields) = rec {
                            if let Some(Value::Number(kind)) = fields.first() {
                                if *kind == f64::from(abi::work::AGAIN) {
                                    saw_again = 1;
                                }
                            }
                        }
                    }
                }
            }
            LAST_AGAIN.store(saw_again, Ordering::Relaxed);
        }
        rc
    }
    let base = unsafe { &*exact_library_careless_kotlin(&abi::Platform::NONE) };
    let wrapped = Box::leak(Box::new(abi::Library {
        turn: spy_turn,
        ..*base
    }));

    // 1. Orphaned infinite-yield child and grandchild must be cancelled when parent finishes.
    let session = Session::new(unsafe { Library::new(wrapped) }.unwrap());
    assert_eq!(session.get("orphan spin", vec![]), Ok(Value::Number(1.0)));
    assert_eq!(
        session.get("orphan grandchild spin", vec![]),
        Ok(Value::Number(2.0))
    );
    // Once orphans exit, a subsequent call must settle with no trailing EXACT_AGAIN.
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held), Ok(Value::Number(1.0)));
    let (_, held2) = session.ask_with("hold", vec![], vec![Table::new(&[2])]);
    assert_eq!(value(&held2), Ok(Value::Number(1.0)));
    assert_eq!(
        LAST_AGAIN.load(Ordering::Relaxed),
        0,
        "orphaned async child kept emitting EXACT_AGAIN"
    );
    close_bounded(session.carrier);

    // 2. Orphaned `keep()` child when sibling fails must not leak a Kept hold and deadlock close().
    let session2 = careless();
    let (_, failed) = session2.ask_with("orphan keep on error", vec![], vec![Table::new(&[7; 64])]);
    let (token, _) = session2.sent();
    session2.replies.give(token, Err("boom".into()));
    assert!(matches!(value(&failed), Err(Failure::App { code, .. }) if code == "E_NETWORK"));
    // Run one turn so EXACT_KEPT (if emitted) is delivered before close.
    let (_, held3) = session2.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held3), Ok(Value::Number(1.0)));
    close_bounded(session2.carrier);
}

#[test]
fn deep_async_cancellation_and_close_do_not_overflow_stack() {
    // 1. Dropping a deeply nested async call must not overflow the stack or kill a sibling call.
    let session = careless();
    let sibling = session.ask("send", vec![]);
    let (sib_token, _) = session.sent();
    let (deep_id, _deep) = session.ask_with("deep async", vec![Value::Number(40_000.0)], vec![]);
    let (token, _) = session.sent();
    session.carrier.drop_call(deep_id);
    assert_eq!(session.stopped(), token);
    // Sibling call must still be alive on the same opening (library was not killed by SOE).
    session.replies.give(sib_token, ok(200, ""));
    for _ in 0..2 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sibling), Ok(Value::Number(3.0)));
    close_bounded(session.carrier);

    // 2. Closing a library with a deeply nested async call must not abort close().
    let session2 = careless();
    let _deep2 = session2.ask("deep async", vec![Value::Number(40_000.0)]);
    let _ = session2.sent();
    close_bounded(session2.carrier);
}

#[test]
fn deeply_nested_return_value_fails_only_the_call() {
    let session = careless();
    let deep = session.get("deep", vec![Value::Number(100.0)]);
    assert!(
        matches!(deep, Err(Failure::App { ref code, .. }) if code == "E_TOO_DEEP"),
        "expected E_TOO_DEEP, got {deep:?}"
    );
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1, 2, 3])]);
    assert_eq!(value(&held), Ok(Value::Number(3.0)));
    session.carrier.close();
}

#[test]
fn a_dropped_call_leaves_nothing_behind_that_another_waits_for() {
    let session = careless();
    let (lend, _lent) = session.ask_with("lend", vec![], vec![]);
    let (token, _) = session.sent();
    let borrow = session.ask("borrow", vec![]);
    session.carrier.drop_call(lend);
    assert_eq!(session.stopped(), token);
    assert!(matches!(value(&borrow), Err(Failure::App { code, .. }) if code == "E_NETWORK"));
    session.carrier.close();
}

#[test]
fn a_dropped_call_sends_no_more_of_its_requests() {
    let session = careless();
    let (flood, _flooded) = session.ask_with("flood", vec![Value::Number(10_000.0)], vec![]);
    session.sent();
    session.carrier.drop_call(flood);
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1])]);
    assert_eq!(value(&held), Ok(Value::Number(1.0)));
    session.carrier.close();
    let sent = session
        .heard
        .try_iter()
        .filter(|heard| matches!(heard, Heard::Sent(..)))
        .count();
    assert!(sent < 9_999, "expected dropped flood to stop, sent {sent}");
}

#[test]
fn a_reply_runs_one_of_the_calls_that_wait() {
    ensure_jvm();
    let library = unsafe {
        Library::new(exact_library_waiting_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    }
    .unwrap();
    for waiting in [10, 100, 1_000] {
        let session = Session::new(library.clone());
        let calls: Vec<_> = (0..waiting).map(|_| session.ask("any", vec![])).collect();
        let requests: Vec<_> = calls.iter().map(|_| session.sent().0).collect();
        session.replies.give(requests[waiting / 2], ok(200, ""));
        assert_eq!(value(&calls[waiting / 2]), Ok(Value::Unit));
        // Read the exact dispatcher task count of the reply turn (O(1), independent of `waiting`).
        assert_eq!(
            session.get("jobs", vec![]),
            Ok(Value::Number(1.0)),
            "with {waiting} calls"
        );
        close_bounded(session.carrier);
    }
}

#[test]
fn a_reply_takes_one_turn() {
    ensure_jvm();
    static TURNS: AtomicU32 = AtomicU32::new(0);
    unsafe extern "C" fn counting_turn(
        app: *mut c_void,
        events: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        TURNS.fetch_add(1, Ordering::Relaxed);
        let base = unsafe { &*exact_library_careless_kotlin(&exact_library_abi::Platform::NONE) };
        unsafe { (base.turn)(app, events, work) }
    }
    let base = unsafe { &*exact_library_careless_kotlin(&exact_library_abi::Platform::NONE) };
    let wrapped = Box::leak(Box::new(abi::Library {
        turn: counting_turn,
        ..*base
    }));
    TURNS.store(0, Ordering::Relaxed);
    let session = Session::new(unsafe { Library::new(wrapped) }.unwrap());
    let sent = session.ask("send", vec![]);
    for _ in 0..3 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sent), Ok(Value::Number(3.0)));
    session.carrier.close();
    assert_eq!(
        TURNS.load(Ordering::Relaxed),
        4,
        "one for the call and one for each reply"
    );
}

#[test]
fn thread_resolution_racing_drop_stays_safe() {
    let session = careless();
    for _ in 0..200 {
        let (id, _) = session.ask_with("quick thread", vec![], vec![]);
        session.carrier.drop_call(id);
    }
    assert_eq!(session.get("noop", vec![]), Ok(Value::Unit));
    close_bounded(session.carrier);
}

#[test]
fn thread_errors_fail_only_the_call_with_expected_codes() {
    let session = careless();
    let sibling = session.ask("send", vec![]);
    let (sib_tok, _) = session.sent();

    let panicked = session.get("thread panic", vec![]);
    assert!(
        matches!(panicked, Err(Failure::App { ref code, .. }) if code == "E_PANIC"),
        "expected E_PANIC from non-ExactError in thread, got {panicked:?}"
    );

    let custom = session.get("thread exact error", vec![]);
    assert!(
        matches!(custom, Err(Failure::App { ref code, .. }) if code == "E_CUSTOM"),
        "expected E_CUSTOM from ExactError in thread, got {custom:?}"
    );

    session.replies.give(sib_tok, ok(200, ""));
    for _ in 0..2 {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    assert_eq!(value(&sibling), Ok(Value::Number(3.0)));
    close_bounded(session.carrier);
}

#[test]
fn a_table_cannot_be_read_after_its_turn_off_thread_or_while_closing() {
    let _guard = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let session = careless();
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held), Ok(Value::Number(64.0)));

    let stale_read = session.get("read stale", vec![]);
    assert!(
        matches!(stale_read, Err(Failure::Unavailable(_))),
        "expected stale read to end library, got {stale_read:?}"
    );

    let (_, held2) = session.ask_with("hold", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held2), Ok(Value::Number(64.0)));
    let stale_keep = session.get("keep stale", vec![]);
    assert!(
        matches!(stale_keep, Err(Failure::Unavailable(_))),
        "expected stale keep to end library, got {stale_keep:?}"
    );

    let (_, off_thread) = session.ask_with("read on thread", vec![], vec![Table::new(&[1; 64])]);
    let off_res = value(&off_thread);
    assert!(
        matches!(off_res, Err(Failure::App { ref code, .. }) if code == "E_PANIC"),
        "expected E_PANIC for off-thread Table read, got {off_res:?}"
    );

    let _ = unsafe { kotlin_careless_take_read_at_close() };
    let (_, held3) = session.ask_with("hold for close", vec![], vec![Table::new(&[1; 64])]);
    assert_eq!(value(&held3), Ok(Value::Number(64.0)));
    close_bounded(session.carrier);
    assert_eq!(unsafe { kotlin_careless_take_read_at_close() }, 0);
}

#[test]
fn many_calls_at_once_can_each_send_several_requests() {
    let session = careless();
    let calls: Vec<_> = (0..4_000).map(|_| session.ask("burst", vec![])).collect();
    for _ in 0..5 * calls.len() {
        session.replies.give(session.sent().0, ok(200, ""));
    }
    for call in &calls {
        assert_eq!(value(call), Ok(Value::Number(5.0)));
    }
    session.carrier.close();
}

#[test]
fn uncaught_java_exceptions_never_cross_jni_and_fail_only_the_turn() {
    let session = careless();
    assert!(matches!(
        session.get("throw npe", vec![]),
        Err(Failure::Unavailable(_))
    ));
    let (_, held) = session.ask_with("hold", vec![], vec![Table::new(&[1, 2])]);
    assert_eq!(value(&held), Ok(Value::Number(2.0)));
    session.carrier.close();

    // Cleanly recover after a StackOverflowError inside a turn as well.
    let session2 = careless();
    assert!(matches!(
        session2.get("throw soe", vec![]),
        Err(Failure::Unavailable(_))
    ));
    let (_, held2) = session2.ask_with("hold", vec![], vec![Table::new(&[7, 8, 9])]);
    assert_eq!(value(&held2), Ok(Value::Number(3.0)));
    session2.carrier.close();
}

#[test]
fn kotlin_platform_main_thread_borrows_android_handles_on_main_thread() {
    use exact_library_carrier::{ServiceOp, ServiceReply};
    use exact_library_kotlin_fixture::{kotlin_test_get_java_vm, kotlin_test_make_counting_loader};
    ensure_jvm();
    struct MainServices {
        replies: Replies,
    }
    impl Services for MainServices {
        fn send(&mut self, token: Token, _: Request) {
            self.replies.give(token, ok(200, ""));
        }
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
            None
        }
        fn service(&mut self, op: ServiceOp) {
            if let ServiceOp::PlatformMain { token, closure } = op {
                let replies = self.replies.clone();
                std::thread::spawn(move || {
                    let vm = unsafe { kotlin_test_get_java_vm() };
                    let loader = unsafe { kotlin_test_make_counting_loader() };
                    let mut handles = abi::PlatformHandles::empty(abi::platform_kind::ANDROID);
                    handles.java_vm = vm;
                    handles.class_loader = loader;
                    closure.run_with(&handles);
                    replies.give_service(token, ServiceReply::PlatformMain(Ok(())));
                });
            }
        }
    }
    let library = unsafe {
        Library::new(exact_library_careless_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    }
    .unwrap();
    let carrier = Carrier::start(library, |replies| MainServices { replies });
    let (tx, rx) = channel();
    carrier.ask(
        "platform main",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(bytes.bytes()).unwrap(),
        Value::record(vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(true),
            Value::Bool(false),
        ])
    );
    close_bounded(carrier);
}
