//! Host integration tests for Android compiled app-code Step 5c services: device packages,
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
struct AndroidStep5cApp;

impl exact_app::__private::App for AndroidStep5cApp {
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
                        "@exact/device",
                        "getInfo",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    );
                    let b = packages::call(
                        "@exact/device",
                        "getNetwork",
                        exact_app::__private::Value::List(vec![]),
                        vec![],
                    );
                    let (ra, rb) = exact_app::join!(a, b);
                    let ra = ra?.0;
                    let rb = rb?.0;
                    let denied = packages::call(
                        "@exact/device",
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
                "pkg_events" => {
                    let mut sub = packages::subscribe(
                        "@exact/device",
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
                    let (on_ui, kind, app, act, vm, loader) = platform::main_thread(move |p| {
                        (
                            thread::current().id() != caller,
                            p.kind(),
                            p.android_application()
                                .map(|h| h.as_ptr() as usize)
                                .unwrap_or(0),
                            p.android_activity()
                                .map(|h| h.as_ptr() as usize)
                                .unwrap_or(0),
                            p.java_vm().map(|h| h.as_ptr() as usize).unwrap_or(0),
                            p.class_loader().map(|h| h.as_ptr() as usize).unwrap_or(0),
                        )
                    })
                    .await?;
                    Ok(exact_app::__private::Value::Text(format!(
                        "ui={on_ui}:kind={kind:?}:app={app:#x}:act={act:#x}:vm={vm:#x}:loader={loader:#x}"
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
                    out.try_send(Bytes::from(b"android-zero-copy".as_slice()))
                        .unwrap();
                    out.close();
                    Ok(exact_app::__private::Answer::StreamDone)
                }
                "trigger_refresh" => {
                    refresh("pkg_parallel");
                    refresh("foreign_source");
                    refresh_all();
                    Ok(exact_app::__private::Value::Text("refreshed".into()).into())
                }
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

extern "C" fn android_step5c_entry(_: *const abi::Platform) -> *const abi::Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        exact_app::__private::library::<AndroidStep5cApp>(
            exact_app::__private::exports(&[
                "pkg_parallel",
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

fn android_step5c_app_libraries() -> AppLibraries {
    static ENTRIES: [abi::Entry; 1] = [android_step5c_entry];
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
fn android_host_step5c_packages_platform_streams_and_refresh() {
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
                            reply(Err(("E_DENIED".into(), "denied by android host".into())));
                        } else {
                            held_calls.push((operation, reply));
                            if held_calls.len() == 2 {
                                for (op, rep) in held_calls.drain(..) {
                                    let val = match op.as_str() {
                                        "getInfo" => Value::str("android-15").to_bytes(),
                                        "getNetwork" => Value::str("5g").to_bytes(),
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
                        on_event(Ok((Value::str("5g").to_bytes(), Vec::new())));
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

    let has_activity = Arc::new(AtomicBool::new(true));
    let has_act_ui = has_activity.clone();
    let (ui_tx, ui_rx) = mpsc::channel::<(
        MainClosure,
        Box<dyn FnOnce(Result<(), ServiceError>) + Send>,
    )>();
    let ui_thread = thread::spawn(move || {
        while let Ok((closure, done)) = ui_rx.recv() {
            let mut handles = abi::PlatformHandles::empty(abi::platform_kind::ANDROID);
            handles.android_application = 0xAA01usize as *mut std::ffi::c_void;
            handles.android_activity = if has_act_ui.load(Ordering::Acquire) {
                0xBB02usize as *mut std::ffi::c_void
            } else {
                std::ptr::null_mut()
            };
            handles.java_vm = 0xCC03usize as *mut std::ffi::c_void;
            handles.class_loader = 0xDD04usize as *mut std::ffi::c_void;
            closure.run_with(&handles);
            done(Ok(()));
        }
    });
    let ui_tx = Arc::new(Mutex::new(ui_tx));
    let platform_hook: AndroidPlatformMainHook = Arc::new(move |closure, done| {
        let _ = ui_tx.lock().unwrap().send((closure, done));
    });

    let config = AndroidServiceConfig {
        platform_main: Some(platform_hook),
        packages: Some((
            mailbox,
            Arc::new(move || {
                let _ = wake_tx.lock().unwrap().send(());
            }),
        )),
        ..AndroidServiceConfig::default()
    };

    let (wake_tx_lib, wake_rx_lib) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx_lib.send(());
    });
    let app = android_step5c_app_libraries();
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |grants| {
            let prepared = PreparedAndroidServices::new(grants, &config)?;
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
        "android-15:5g:E_DENIED"
    );

    // 2. Package event stream + unsubscribe on drop.
    assert_eq!(ask_str(&mut libs, &wake_rx_lib, 2, "pkg_events"), "wifi|5g");
    let deadline = Instant::now() + Duration::from_secs(2);
    while !unsub_seen.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "AndroidPackageBackend unsubscribe not observed"
        );
        thread::sleep(Duration::from_millis(5));
    }

    // 3. Platform handles with active Activity, then null Activity (headless/background).
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 3, "platform_probe"),
        "ui=true:kind=Android:app=0xaa01:act=0xbb02:vm=0xcc03:loader=0xdd04"
    );
    has_activity.store(false, Ordering::Release);
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 4, "platform_probe"),
        "ui=true:kind=Android:app=0xaa01:act=0x0:vm=0xcc03:loader=0xdd04"
    );

    // 4. Latest-value stream coalescing.
    assert!(libs.ask(5, 5, "stream_latest", Value::list(vec![]).to_bytes()));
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

    // 5. Every-value lossless stream.
    assert!(libs.ask(6, 6, "stream_every", Value::list(vec![]).to_bytes()));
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
    assert!(libs.ask(7, 7, "stream_bytes", Value::list(vec![]).to_bytes()));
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
    assert_eq!(raw_got, b"android-zero-copy");

    // 7. Refresh: owned filtering + refresh_all expansion.
    assert_eq!(
        ask_str(&mut libs, &wake_rx_lib, 8, "trigger_refresh"),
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
    assert!(!refreshed.iter().any(|s| s == "foreign_source"));
    assert!(refreshed.iter().any(|s| s == "trigger_refresh"));

    drop(libs);
    drop(config);
    let _ = pkg_thread.join();
    let _ = ui_thread.join();
}

#[test]
fn android_platform_main_without_hook_refuses_and_stop_cancels_queued() {
    // 1. Fault #4: without a host hook, MUST refuse with E_UNAVAILABLE instead of running on turn thread.
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    let mut libs = Libraries::<u64>::new(move || {
        let _ = wake_tx.send(());
    });
    let app = android_step5c_app_libraries();
    unsafe {
        libs.install(&app, &abi::Platform::NONE, |_| {
            Ok((
                move |replies: Replies| {
                    ServiceBundle::new(NoNetwork(replies.clone()), replies)
                        .with_platform_main(super::AndroidPlatformMainBackend::new(None))
                },
                (),
            ))
        })
        .unwrap();
    }
    assert!(libs.ask(1, 1, "platform_probe", Value::list(vec![]).to_bytes()));
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut reply = None;
    while reply.is_none() && Instant::now() < deadline {
        for (id, rep) in libs.answers() {
            if id == 1 {
                reply = Some(rep);
            }
        }
        if reply.is_none() {
            let _ = wake_rx.recv_timeout(Duration::from_millis(10));
        }
    }
    drop(libs);
    match reply.expect("expected reply from platform_probe") {
        exact_engine_api::Reply::Called(Err(fail)) => {
            assert_eq!(fail.failure_code(), "E_UNAVAILABLE");
        }
        other => panic!(
            "AndroidPlatformMainBackend::new(None) MUST refuse with E_UNAVAILABLE instead of running on turn thread, got {other:?}"
        ),
    }

    // 2. Fault #9: stop(token) must prevent a queued closure from running.
    static STOPPED_RAN: AtomicBool = AtomicBool::new(false);
    STOPPED_RAN.store(false, Ordering::SeqCst);
    #[derive(Default)]
    struct StopProbe;
    impl exact_app::__private::App for StopProbe {
        fn call(
            self: Rc<Self>,
            _: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            Box::pin(async move {
                let _ = exact_app::platform::main_thread(|_| {
                    STOPPED_RAN.store(true, Ordering::SeqCst);
                })
                .await;
                Ok(exact_app::__private::Value::Unit.into())
            })
        }
    }
    extern "C" fn stop_probe_entry(_: *const abi::Platform) -> *const abi::Library {
        static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
        LIB.get_or_init(|| {
            exact_app::__private::library::<StopProbe>(
                exact_app::__private::exports(&["run_main"]),
                &[],
            )
        })
    }
    static ENTRIES: [abi::Entry; 1] = [stop_probe_entry];
    let probe_app = AppLibraries::linked(&ENTRIES, "");

    let queued: Arc<
        Mutex<
            Vec<(
                MainClosure,
                Box<dyn FnOnce(Result<(), ServiceError>) + Send>,
            )>,
        >,
    > = Arc::default();
    let (q_tx, q_rx) = mpsc::channel::<()>();
    let q_c = queued.clone();
    let hook: super::AndroidPlatformMainHook = Arc::new(move |c, done| {
        q_c.lock().unwrap().push((c, done));
        let _ = q_tx.send(());
    });
    let (wake_tx2, _wake_rx2) = mpsc::channel::<()>();
    let mut libs2 = Libraries::<u64>::new(move || {
        let _ = wake_tx2.send(());
    });
    unsafe {
        libs2
            .install(&probe_app, &abi::Platform::NONE, |_| {
                let h = hook.clone();
                Ok((
                    move |replies: Replies| {
                        ServiceBundle::new(NoNetwork(replies.clone()), replies)
                            .with_platform_main(super::AndroidPlatformMainBackend::new(Some(h)))
                    },
                    (),
                ))
            })
            .unwrap();
    }
    assert!(libs2.ask(1, 1, "run_main", Value::list(vec![]).to_bytes()));
    q_rx.recv_timeout(Duration::from_secs(2))
        .expect("closure should queue on Android hook");
    libs2.retain(|_| false);
    std::thread::sleep(Duration::from_millis(50));
    for (c, done) in queued.lock().unwrap().drain(..) {
        let handles = abi::PlatformHandles::empty(abi::platform_kind::ANDROID);
        c.run_with(&handles);
        done(Ok(()));
    }
    drop(libs2);
    assert!(
        !STOPPED_RAN.load(Ordering::SeqCst),
        "AndroidPlatformMainBackend::stop must stop a queued closure from running"
    );
}
