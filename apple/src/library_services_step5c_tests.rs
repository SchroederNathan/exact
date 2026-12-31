//! Host integration tests for Apple compiled app-code Step 5c services: device packages,
//! main-thread platform handles, streams (latest-value, every-value, zero-copy Bytes),
//! and resource refresh (`LLP 1279` step 5c).

use super::*;
use exact_app::{packages, platform, refresh, refresh_all, Bytes, Error, EveryStream, Stream};
use exact_library_session::{
    abi, AppLibraries, Libraries, NoNetwork, StreamNotice, StreamSampleData,
};
use exact_plan::Value;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Default)]
struct AppleStep5cApp;

impl exact_app::__private::App for AppleStep5cApp {
    fn call(
        self: Rc<Self>,
        source: &str,
        _args: Vec<exact_app::__private::Value>,
        _tables: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "pkg_parallel" => {
                    let a = packages::call(
                        "test.pkg/device",
                        "getInfo",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    );
                    let b = packages::call(
                        "test.pkg/device",
                        "getNetwork",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    );
                    let (ra, rb) = exact_app::join!(a, b);
                    let ra = ra?.0;
                    let rb = rb?.0;
                    let denied = packages::call(
                        "test.pkg/device",
                        "deniedOp",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    )
                    .await
                    .unwrap_err();
                    Ok(exact_app::__private::Value::Text(format!(
                        "{}:{}:{}",
                        ra.text().unwrap_or(""),
                        rb.text().unwrap_or(""),
                        denied.code
                    ))
                    .into())
                }
                "pkg_one" => {
                    let (v, _) = packages::call(
                        "test.pkg/device",
                        "getInfo",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    )
                    .await?;
                    Ok(exact_app::__private::Value::Text(v.text().unwrap_or("").to_owned()).into())
                }
                "pkg_sub_end" => {
                    let mut sub = packages::subscribe(
                        "test.pkg/device",
                        "once",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                        |v, _| v.text().map(str::to_owned),
                    );
                    let res = match sub.next().await {
                        Some(Ok(s)) => format!("item:{s}"),
                        Some(Err(e)) => format!("err:{}", e.code),
                        None => "ended".into(),
                    };
                    Ok(exact_app::__private::Value::Text(res).into())
                }
                "pkg_events" => {
                    let mut sub = packages::subscribe(
                        "test.pkg/device",
                        "networkChanges",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                        |v, _| v.text().map(str::to_owned),
                    );
                    let first = sub.next().await.transpose()?.unwrap_or_default();
                    let second = sub.next().await.transpose()?.unwrap_or_default();
                    drop(sub);
                    Ok(exact_app::__private::Value::Text(format!("{first}|{second}")).into())
                }
                "platform_probe" => {
                    let caller = thread::current().id();
                    let (on_ui, kind, vc_addr, win_addr) = platform::main_thread(move |p| {
                        (
                            thread::current().id() != caller,
                            p.kind(),
                            p.ios_view_controller()
                                .map(|h| h.as_ptr() as usize)
                                .unwrap_or(0),
                            p.macos_window().map(|h| h.as_ptr() as usize).unwrap_or(0),
                        )
                    })
                    .await?;
                    Ok(exact_app::__private::Value::Text(format!(
                        "ui={on_ui}:kind={kind:?}:vc={vc_addr:#x}:win={win_addr:#x}"
                    ))
                    .into())
                }
                "stream_latest" => {
                    let out = Stream::<f64>::open_for_current_call();
                    thread::spawn(move || {
                        for i in 1..=200u64 {
                            if out.try_send(i as f64).is_err() {
                                break;
                            }
                        }
                        out.close();
                    });
                    Ok(exact_app::__private::Answer::StreamDone)
                }
                "stream_every" => {
                    let out = EveryStream::<f64>::open_with_capacity(4);
                    thread::spawn(move || {
                        for i in 1..=10u64 {
                            if out.send_blocking(i as f64).is_err() {
                                break;
                            }
                        }
                        out.close();
                    });
                    Ok(exact_app::__private::Answer::StreamDone)
                }
                "stream_bytes" => {
                    let out = Stream::<Bytes>::open_for_current_call();
                    out.try_send(Bytes::from(b"apple-zero-copy".as_slice()))
                        .unwrap();
                    out.close();
                    Ok(exact_app::__private::Answer::StreamDone)
                }
                "trigger_refresh" => {
                    refresh("pkg_parallel");
                    refresh("not_owned_by_us");
                    refresh_all();
                    Ok(exact_app::__private::Value::Text("refreshed".into()).into())
                }
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

extern "C" fn apple_step5c_entry(_: *const abi::Platform) -> *const abi::Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        exact_app::__private::library::<AppleStep5cApp>(
            exact_app::__private::exports(&[
                "pkg_parallel",
                "pkg_one",
                "pkg_sub_end",
                "pkg_events",
                "platform_probe",
                "stream_latest",
                "stream_every",
                "stream_bytes",
                "trigger_refresh",
            ]),
            &[],
        )
    })
}

fn apple_step5c_app_libraries() -> AppLibraries {
    static ENTRIES: [abi::Entry; 1] = [apple_step5c_entry];
    AppLibraries::linked(&ENTRIES, "")
}

fn ask_str(
    libs: &mut Libraries<u64>,
    wake_rx: &mpsc::Receiver<()>,
    id: u64,
    source: &str,
) -> String {
    assert!(libs.ask(id, id, source, Value::list(Vec::new()).to_bytes()));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline, "timed out waiting for {source}");
        for (ans_id, rep) in libs.answers() {
            if ans_id == id {
                match rep {
                    exact_engine_api::Reply::Called(Ok(bytes)) => {
                        return Value::from_bytes(&bytes)
                            .unwrap()
                            .as_str()
                            .unwrap()
                            .to_owned();
                    }
                    other => panic!("unexpected reply for {source}: {other:?}"),
                }
            }
        }
        let _ = wake_rx.recv_timeout(Duration::from_millis(15));
    }
}

#[test]
fn apple_host_step5c_packages_platform_streams_and_refresh() {
    let mailbox: CompiledPackageMailbox = Arc::new(Mutex::new(Vec::new()));
    let (pkg_tx, pkg_rx) = mpsc::channel::<()>();
    let wake_tx = Arc::new(Mutex::new(pkg_tx));
    let unsub_seen = Arc::new(AtomicBool::new(false));
    let unsub_flag = unsub_seen.clone();

    let mb_worker = mailbox.clone();
    let pkg_thread = thread::spawn(move || {
        let mut held_calls: Vec<(String, CompiledCallReply)> = Vec::new();
        let mut active_sub: Option<(Arc<AtomicBool>, CompiledSubEvent)> = None;
        while pkg_rx.recv_timeout(Duration::from_secs(5)).is_ok() {
            let batch = {
                let mut q = mb_worker.lock().unwrap();
                std::mem::take(&mut *q)
            };
            for req in batch {
                match req {
                    CompiledPackageRequest::Call {
                        operation, reply, ..
                    } => {
                        if operation == "deniedOp" {
                            reply(Err(("E_DENIED".into(), "denied by host".into())));
                        } else {
                            held_calls.push((operation, reply));
                            if held_calls.len() == 2 {
                                for (op, rep) in held_calls.drain(..) {
                                    let val = match op.as_str() {
                                        "getInfo" => Value::str("ios-18").to_bytes(),
                                        "getNetwork" => Value::str("wifi").to_bytes(),
                                        _ => Value::str("other").to_bytes(),
                                    };
                                    rep(Ok((val, Vec::new())));
                                }
                            }
                        }
                    }
                    CompiledPackageRequest::Subscribe {
                        alive, on_event, ..
                    } => {
                        on_event(Ok((Value::str("wifi").to_bytes(), Vec::new())));
                        on_event(Ok((Value::str("cellular").to_bytes(), Vec::new())));
                        active_sub = Some((alive, on_event));
                    }
                }
            }
            if let Some((ref alive, _)) = active_sub {
                if !alive.load(Ordering::Acquire) {
                    unsub_flag.store(true, Ordering::Release);
                    break;
                }
            }
        }
    });

    let (ui_tx, ui_rx) = mpsc::channel::<(
        MainClosure,
        Box<dyn FnOnce(Result<(), ServiceError>) + Send>,
    )>();
    let ui_thread = thread::spawn(move || {
        while let Ok((closure, done)) = ui_rx.recv() {
            let mut handles = abi::PlatformHandles::empty(abi::platform_kind::IOS);
            handles.ios_view_controller = 0x1050usize as *mut c_void;
            handles.macos_window = 0x20A0usize as *mut c_void;
            closure.run_with(&handles);
            done(Ok(()));
        }
    });
    let ui_tx = Arc::new(Mutex::new(ui_tx));
    let platform_hook: ApplePlatformMainHook = Arc::new(move |closure, done| {
        let _ = ui_tx.lock().unwrap().send((closure, done));
    });

    let config = AppleServiceConfig {
        platform_main: Some(platform_hook),
        packages: Some((
            mailbox,
            Arc::new(move || {
                let _ = wake_tx.lock().unwrap().send(());
            }),
        )),
        ..AppleServiceConfig::default()
    };

    let (wake_tx_lib, wake_rx_lib) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx_lib.send(());
    });
    let app = apple_step5c_app_libraries();
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |grants| {
            let prepared = PreparedAppleServices::new(grants, &config)?;
            Ok((
                move |replies: Replies| prepared.compose(NoNetwork(replies.clone()), replies),
                (),
            ))
        })
        .unwrap();
    }

    // 1. Concurrent packages + refusal.
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 1, "pkg_parallel"),
        "ios-18:wifi:E_DENIED"
    );

    // 2. Package event stream + unsubscribe on drop.
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 2, "pkg_events"),
        "wifi|cellular"
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while !unsub_seen.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "ApplePackageBackend unsubscribe not observed"
        );
        thread::sleep(Duration::from_millis(5));
    }

    // 3. Platform handles executed on the dedicated main thread.
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 3, "platform_probe"),
        "ui=true:kind=Ios:vc=0x1050:win=0x20a0"
    );

    // 4. Latest-value stream coalescing.
    assert!(libs.ask(4, 4, "stream_latest", Value::list(vec![]).to_bytes()));
    let mut latest_vals = Vec::new();
    let mut latest_ended = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !latest_ended {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for stream_latest"
        );
        libs.drain_streams(true, |n| match n {
            StreamNotice::Sample {
                sample: StreamSampleData::Bytes(b),
                ..
            } => {
                if let Ok(Value::Number(x)) = Value::from_bytes(&b) {
                    latest_vals.push(x as u64);
                }
            }
            StreamNotice::Ended { .. } => latest_ended = true,
            StreamNotice::Failed { failure, .. } => panic!("latest failed: {failure:?}"),
            _ => {}
        });
        if !latest_ended {
            let _ = wake_rx_lib.recv_timeout(Duration::from_millis(10));
        }
    }
    assert_eq!(latest_vals.last(), Some(&200));

    // 5. Every-value lossless stream with demand credits.
    assert!(libs.ask(5, 5, "stream_every", Value::list(vec![]).to_bytes()));
    let mut every_vals = Vec::new();
    let mut every_ended = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !every_ended {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for stream_every"
        );
        libs.drain_streams(true, |n| match n {
            StreamNotice::Sample {
                sample: StreamSampleData::Bytes(b),
                ..
            } => {
                if let Ok(Value::Number(x)) = Value::from_bytes(&b) {
                    every_vals.push(x as u64);
                }
            }
            StreamNotice::Ended { .. } => every_ended = true,
            StreamNotice::Failed { failure, .. } => panic!("every failed: {failure:?}"),
            _ => {}
        });
        if !every_ended {
            let _ = wake_rx_lib.recv_timeout(Duration::from_millis(10));
        }
    }
    assert_eq!(every_vals, (1..=10).collect::<Vec<_>>());

    // 6. Zero-copy Bytes stream.
    assert!(libs.ask(6, 6, "stream_bytes", Value::list(vec![]).to_bytes()));
    let mut raw_got = Vec::new();
    let mut raw_ended = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !raw_ended {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for stream_bytes"
        );
        libs.drain_streams(true, |n| match n {
            StreamNotice::Sample {
                sample: StreamSampleData::RawBytes(b),
                ..
            } => {
                raw_got = b.as_slice().to_vec();
            }
            StreamNotice::Ended { .. } => raw_ended = true,
            StreamNotice::Failed { failure, .. } => panic!("bytes failed: {failure:?}"),
            _ => {}
        });
        if !raw_ended {
            let _ = wake_rx_lib.recv_timeout(Duration::from_millis(10));
        }
    }
    assert_eq!(raw_got, b"apple-zero-copy");

    // 7. Refresh: owned-only filtering + refresh_all expansion.
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 7, "trigger_refresh"),
        "refreshed"
    );
    let mut refreshed = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(3);
    while refreshed.len() < 7 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for refreshes: {refreshed:?}"
        );
        refreshed.extend(libs.take_refreshes());
        if refreshed.len() < 7 {
            let _ = wake_rx_lib.recv_timeout(Duration::from_millis(10));
        }
    }
    assert!(refreshed.iter().any(|s| s == "pkg_parallel"));
    assert!(!refreshed.iter().any(|s| s == "not_owned_by_us"));
    assert!(refreshed.iter().any(|s| s == "trigger_refresh"));

    drop(libs);
    drop(config);
    let _ = pkg_thread.join();
    let _ = ui_thread.join();
}

#[test]
fn apple_package_backend_does_not_leak_after_10000_calls_and_ended_subs() {
    use exact_library_session::services::{PackageBackend, ServiceBundle};
    use exact_library_session::{PackageCallRequest, PackageSubscribeRequest};

    struct InspectBackend(Arc<Mutex<MailboxPackageBackend>>);
    impl PackageBackend for InspectBackend {
        fn call(&mut self, token: Token, req: PackageCallRequest, replies: &Replies) {
            self.0.lock().unwrap().call(token, req, replies);
        }
        fn subscribe(
            &mut self,
            opening: u64,
            call: u64,
            sub_id: u64,
            req: PackageSubscribeRequest,
            replies: &Replies,
        ) {
            self.0
                .lock()
                .unwrap()
                .subscribe(opening, call, sub_id, req, replies);
        }
        fn unsubscribe(&mut self, opening: u64, sub_id: u64) {
            self.0.lock().unwrap().unsubscribe(opening, sub_id);
        }
        fn stop(&mut self, token: Token) {
            self.0.lock().unwrap().stop(token);
        }
        fn close_opening(&mut self, opening: u64) {
            self.0.lock().unwrap().close_opening(opening);
        }
    }

    let mailbox: CompiledPackageMailbox = Arc::new(Mutex::new(Vec::new()));
    let (pkg_tx, pkg_rx) = mpsc::channel::<()>();
    let wake_tx = Arc::new(Mutex::new(pkg_tx));
    let backend = Arc::new(Mutex::new(MailboxPackageBackend::new(
        mailbox.clone(),
        Arc::new(move || {
            let _ = wake_tx.lock().unwrap().send(());
        }),
    )));

    let mb_worker = mailbox.clone();
    let stop_worker = Arc::new(AtomicBool::new(false));
    let stop_flag = stop_worker.clone();
    let sub_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sub_c = sub_counter.clone();
    let pkg_thread = thread::spawn(move || {
        while !stop_flag.load(Ordering::Acquire) {
            let _ = pkg_rx.recv_timeout(Duration::from_millis(20));
            let batch = std::mem::take(&mut *mb_worker.lock().unwrap());
            for req in batch {
                match req {
                    CompiledPackageRequest::Call { reply, .. } => {
                        reply(Ok((Value::str("ok").to_bytes(), Vec::new())));
                    }
                    CompiledPackageRequest::Subscribe { on_event, .. } => {
                        let n = sub_c.fetch_add(1, Ordering::AcqRel);
                        if n % 2 == 0 {
                            on_event(Err(None));
                        } else {
                            on_event(Err(Some(("E_END".into(), "done".into()))));
                        }
                    }
                }
            }
        }
    });

    let (wake_tx_lib, wake_rx_lib) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx_lib.send(());
    });
    let app = apple_step5c_app_libraries();
    let backend_c = backend.clone();
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |_| {
            let b = backend_c.clone();
            Ok((
                move |replies: Replies| {
                    ServiceBundle::new(NoNetwork(replies.clone()), replies)
                        .with_packages(InspectBackend(b))
                },
                (),
            ))
        })
        .unwrap();
    }

    // Batch 10,000 package calls in groups of 100 so the test finishes fast.
    let mut next_id = 1u64;
    for _ in 0..100 {
        let mut waiting = 0usize;
        for _ in 0..100 {
            assert!(libs.ask(next_id, next_id, "pkg_one", Value::list(vec![]).to_bytes()));
            next_id += 1;
            waiting += 1;
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while waiting > 0 {
            assert!(
                Instant::now() < deadline,
                "timed out in 10,000 package calls"
            );
            let answers = libs.answers();
            waiting -= answers.len();
            if waiting > 0 {
                let _ = wake_rx_lib.recv_timeout(Duration::from_millis(5));
            }
        }
    }

    // Run 40 subscriptions that end via END / ERROR without explicit unsubscribe.
    for _ in 0..40 {
        let ans = ask_str(&mut libs, &wake_rx_lib, next_id, "pkg_sub_end");
        assert!(ans == "ended" || ans == "err:E_END", "got {ans}");
        next_id += 1;
    }

    let (live_calls, live_subs) = backend.lock().unwrap().live_counts();
    stop_worker.store(true, Ordering::Release);
    drop(libs);
    let _ = pkg_thread.join();

    assert_eq!(live_calls, 0, "10,000 finished calls leaked in live_calls");
    assert_eq!(live_subs, 0, "ended subscriptions leaked in live_subs");
}

#[test]
fn apple_platform_main_without_hook_never_runs_on_turn_thread() {
    use exact_library_session::abi::MainClosureRaw;
    use exact_library_session::services::PlatformMainBackend;

    struct InspectNoHook {
        inner: super::ApplePlatformMainBackend,
        turn_tid: Arc<Mutex<Option<std::thread::ThreadId>>>,
    }
    impl PlatformMainBackend for InspectNoHook {
        fn run_main(
            &mut self,
            token: exact_library_session::Token,
            closure: exact_library_session::MainClosure,
            replies: &Replies,
        ) {
            *self.turn_tid.lock().unwrap() = Some(std::thread::current().id());
            self.inner.run_main(token, closure, replies);
        }
        fn stop(&mut self, token: exact_library_session::Token) {
            self.inner.stop(token);
        }
        fn close_opening(&mut self, opening: u64) {
            self.inner.close_opening(opening);
        }
    }

    let _ = MainClosureRaw {
        run: {
            unsafe extern "C" fn r(_: *mut std::ffi::c_void, _: *const abi::PlatformHandles) {}
            r
        },
        drop_ctx: {
            unsafe extern "C" fn d(_: *mut std::ffi::c_void) {}
            d
        },
        user_data: std::ptr::null_mut(),
    };
    let turn_tid: Arc<Mutex<Option<std::thread::ThreadId>>> = Arc::default();
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx.send(());
    });
    let app = apple_step5c_app_libraries();
    let tid_c = turn_tid.clone();
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |_| {
            let tid_c = tid_c.clone();
            Ok((
                move |replies: Replies| {
                    ServiceBundle::new(NoNetwork(replies.clone()), replies).with_platform_main(
                        InspectNoHook {
                            inner: super::ApplePlatformMainBackend::new(None),
                            turn_tid: tid_c,
                        },
                    )
                },
                (),
            ))
        })
        .unwrap();
    }
    assert!(libs.ask(1, 1, "platform_probe", Value::list(vec![]).to_bytes()));
    let _ = wake_rx.recv_timeout(Duration::from_millis(200));
    let got_sync_answer = libs
        .answers()
        .into_iter()
        .any(|(id, rep)| id == 1 && matches!(rep, exact_engine_api::Reply::Called(Ok(_))));
    drop(libs);
    assert!(
        !got_sync_answer,
        "ApplePlatformMainBackend::new(None) MUST NOT synchronously execute main_thread on the library turn thread (turn_tid={:?})",
        turn_tid.lock().unwrap()
    );
}

#[test]
fn apple_platform_main_stop_cancels_queued_closure_before_running() {
    let queued: Arc<
        Mutex<
            Vec<(
                exact_library_session::MainClosure,
                Box<dyn FnOnce(Result<(), exact_library_session::ServiceError>) + Send>,
            )>,
        >,
    > = Arc::default();
    let (queued_tx, queued_rx) = mpsc::channel::<()>();
    let q_c = queued.clone();
    let hook: super::ApplePlatformMainHook = Arc::new(move |closure, done| {
        q_c.lock().unwrap().push((closure, done));
        let _ = queued_tx.send(());
    });

    static RAN_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    RAN_COUNT.store(0, Ordering::SeqCst);
    #[derive(Default)]
    struct CountingProbe;
    impl exact_app::__private::App for CountingProbe {
        fn call(
            self: Rc<Self>,
            _: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            Box::pin(async move {
                let _ = exact_app::platform::main_thread(|_| {
                    RAN_COUNT.fetch_add(1, Ordering::SeqCst);
                })
                .await;
                Ok(exact_app::__private::Value::Unit.into())
            })
        }
    }
    extern "C" fn probe_entry(_: *const abi::Platform) -> *const abi::Library {
        static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
        LIB.get_or_init(|| {
            exact_app::__private::library::<CountingProbe>(
                exact_app::__private::exports(&["run_main"]),
                &[],
            )
        })
    }
    static ENTRIES: [abi::Entry; 1] = [probe_entry];
    let app = AppLibraries::linked(&ENTRIES, "");

    let (wake_tx, _wake_rx) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx.send(());
    });
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |_| {
            let h = hook.clone();
            Ok((
                move |replies: Replies| {
                    ServiceBundle::new(NoNetwork(replies.clone()), replies)
                        .with_platform_main(super::ApplePlatformMainBackend::new(Some(h)))
                },
                (),
            ))
        })
        .unwrap();
    }

    assert!(libs.ask(1, 1, "run_main", Value::list(vec![]).to_bytes()));
    queued_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("closure should queue on ApplePlatformMainHook");
    // Drop the call -> carrier sends `stop(token)` to `ApplePlatformMainBackend`.
    libs.retain(|_| false);
    // Give carrier worker a moment to process Drop -> stop(token).
    std::thread::sleep(Duration::from_millis(50));

    // Now drain the queued closure on the simulated main thread: body MUST NOT run!
    for (c, done) in queued.lock().unwrap().drain(..) {
        let handles = abi::PlatformHandles::empty(abi::platform_kind::MACOS);
        c.run_with(&handles);
        done(Ok(()));
    }
    drop(libs);
    assert_eq!(
        RAN_COUNT.load(Ordering::SeqCst),
        0,
        "stopping a queued main_thread request on Apple must prevent the closure from running"
    );
}
