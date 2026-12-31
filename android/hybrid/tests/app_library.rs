//! Hostless Android session tests for compiled Rust app code (`app.rs`, LLP 1279).
//! Covers standalone execution, non-blocking concurrency, session isolation, dropped calls,
//! shutdown under load, coexistence with `app.ts`, HTTP writes through `app_http::Step`,
//! grant enforcement, in-flight request cancellation, and panic recovery (`E_UNKNOWN`).
#![cfg(exact_app_library)]

use exact_android::app_library::{abi, AppLibraries};
use exact_android::{FixedMeasure, Session};
use exact_app::__private::{Answer, Answering, App, RawTable as Table, Value};
use exact_app::{http, Error};
use exact_engine_api::{SafeAreaInsets, Viewport};
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::rc::Rc;
#[cfg(all(exact_app_direct, exact_local_calls, feature = "ibex-carrier"))]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::task::{Poll, Waker};
use std::time::Duration;
use wire::Mirror;

mod wire;

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Probe {
    asked: Cell<u32>,
    open: Cell<bool>,
    waiting: RefCell<Vec<Waker>>,
}

impl App for Probe {
    fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<Table>) -> Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match (source.as_str(), &args[..]) {
                ("count", [_]) => {
                    self.asked.set(self.asked.get() + 1);
                    Ok(Answer::Value(Value::Number(self.asked.get().into())))
                }
                ("held", [gate]) => {
                    let turn = |context: &mut std::task::Context<'_>| {
                        if self.open.get() || *gate != Value::Number(1.) {
                            return Poll::Ready(());
                        }
                        self.waiting.borrow_mut().push(context.waker().clone());
                        Poll::Pending
                    };
                    poll_fn(turn).await;
                    Ok(Answer::Value(gate.clone()))
                }
                ("release", []) => {
                    self.open.set(true);
                    self.waiting.take().into_iter().for_each(Waker::wake);
                    Ok(Answer::Value(Value::Bool(true)))
                }
                ("add", [Value::Text(url)]) => {
                    let reply = http::post(url.as_str()).body("milk").send().await?;
                    let text = std::str::from_utf8(&reply.body).unwrap_or("");
                    Ok(Answer::Value(Value::Text(format!(
                        "{} {text}",
                        reply.status
                    ))))
                }
                ("burst", [Value::Text(url), Value::Number(n)]) => {
                    let count = *n as usize;
                    let results = exact_app::join_all(
                        (0..count).map(|i| http::get(format!("{url}/{i}")).send()),
                    )
                    .await;
                    let mut ok = 0usize;
                    for r in results {
                        if r?.status == 200 {
                            ok += 1;
                        }
                    }
                    Ok(Answer::Value(Value::Number(ok as f64)))
                }
                ("crashAfterWrite", [Value::Text(url)]) => {
                    let _ = http::post(url.as_str()).body("milk").send().await?;
                    panic!("lost between write and reply");
                }
                ("fromRust", []) => Ok(Answer::Value(Value::Text("rust-side".into()))),
                ("latestStream", []) => {
                    let out = exact_app::Stream::<f64>::open_for_current_call();
                    std::thread::spawn(move || {
                        let _ = out.try_send(42.0);
                        std::thread::sleep(Duration::from_millis(250));
                        let _ = out.try_send(99.0);
                        out.close();
                    });
                    Ok(Answer::StreamDone)
                }
                _ => Err(Error::code("E_ARGUMENTS", source)),
            }
        })
    }
}

unsafe extern "C" fn probe_entry(_: *const abi::Platform) -> *const abi::Library {
    static LIBRARY: OnceLock<abi::Library> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        exact_app::__private::library::<Probe>(
            exact_app::__private::exports(&[
                "count",
                "held",
                "release",
                "add",
                "burst",
                "crashAfterWrite",
                "fromRust",
                "latestStream",
            ]),
            &[],
        )
    })
}

struct Window {
    session: Session,
    mirror: Mirror,
    wakes: mpsc::Receiver<()>,
}

impl Window {
    fn open(source: &str) -> Self {
        Self::open_with(source, "", None)
    }

    fn open_with(source: &str, grants: &'static str, ibc: Option<Vec<u8>>) -> Self {
        let plan = contract::compile(source).unwrap().encode();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            ibc,
        )
        .unwrap();
        let (tx, wakes) = mpsc::channel::<()>();
        let tx = std::sync::Mutex::new(tx);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        let entries: &'static [abi::Entry] = &[probe_entry as abi::Entry];
        let app = AppLibraries::linked(entries, grants);
        // SAFETY: `entries` and `Platform::NONE` live for `'static`.
        unsafe {
            session
                .install_app_libraries(&app, &abi::Platform::NONE, wake, 0)
                .unwrap();
        }
        let mut mirror = Mirror::default();
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        Self {
            session,
            mirror,
            wakes,
        }
    }

    fn press(&mut self, id: &str) {
        let node = self.mirror.by_test_id(id).unwrap();
        let generation = self.mirror.nodes[&node].generation;
        let revision = self.mirror.revision;
        assert!(self.session.press(revision, node, generation, 1));
        if let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
    }

    fn texts(&self) -> Vec<String> {
        self.mirror
            .roots
            .first()
            .map(|&root| self.mirror.texts_under(root))
            .unwrap_or_default()
    }

    fn wait_text(&mut self, expected: &str) -> Vec<String> {
        let deadline = std::time::Instant::now() + LIMIT;
        loop {
            if let Some(delta) = self.session.take_and_acknowledge_delta() {
                self.mirror.apply(&delta);
            }
            let texts = self.texts();
            if texts.iter().any(|t| t == expected) {
                return texts;
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting for `{expected}`, last texts: {texts:?}"
            );
            self.wakes.recv_timeout(remaining).unwrap_or_else(|_| {
                panic!("never woken while waiting for `{expected}`, last texts: {texts:?}")
            });
            let _ = self.session.wake_app_libraries(2);
        }
    }
}

#[test]
fn a_source_that_waits_holds_no_other_source() {
    let mut window = Window::open(
        r#"component App:
  state open = false
  resource first = held(1) as shape number
  resource second = count(1) as shape number
  resource opened = release() when open as shape bool
  action go:
    open = true
  view:
    column:
      button "Go" press=go testId="go"
      text `second=${second}`
      text `first=${first}`
"#,
    );
    let texts = window.wait_text("second=1");
    assert!(!texts.contains(&"first=1".into()), "{texts:?}");
    window.press("go");
    window.wait_text("first=1");
}

#[test]
fn two_sessions_of_one_library_share_no_state() {
    let app =
        "component App:\n  resource n = count(1) as shape number\n  view:\n    text n.toString()\n";
    let (mut one, mut other) = (Window::open(app), Window::open(app));
    one.wait_text("1");
    other.wait_text("1");
}

#[test]
fn a_call_that_the_session_dropped_is_no_longer_waited_for() {
    let mut window = Window::open(
        r#"component App:
  state n = 1
  resource v = held(n) as shape number
  action next:
    n = 7
  view:
    column:
      button "Next" press=next testId="next"
      text v.toString()
"#,
    );
    assert!(!window.session.app_libraries_idle());
    window.press("next");
    window.wait_text("7");
    assert!(window.session.app_libraries_idle());
}

#[test]
fn closing_a_session_while_a_library_works_neither_hangs_nor_crashes() {
    let window = Window::open(
        r#"component App:
  resource v = held(1) as shape number
  view:
    text v.toString()
"#,
    );
    assert!(!window.session.app_libraries_idle());
    let wakes = window.wakes;
    drop(window.session);
    // Dropping the session disconnects the strong wake owner immediately.
    while wakes.recv_timeout(LIMIT).is_ok() {}
    assert_eq!(wakes.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}

#[cfg(feature = "ibex-carrier")]
#[test]
fn app_ts_and_app_rs_coexist_each_answering_its_own_sources() {
    let source = r#"function fromTs() { return "ts-side"; }
export { fromTs };"#;
    let range = source.rfind("export {").unwrap()..source.len();
    let bindings = vec![("fromTs".to_owned(), "fromTs".to_owned())];
    let input =
        exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &bindings).unwrap();
    let module = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .bytes;
    let mut window = Window::open_with(
        r#"component App:
  resource rustText = fromRust() as shape string
  resource tsText = fromTs() as shape string
  view:
    column:
      text rustText
      text tsText
"#,
        "",
        Some(module),
    );
    let texts = window.wait_text("rust-side");
    assert!(
        texts.iter().any(|t| t == "ts-side"),
        "expected ts-side in {texts:?}"
    );
    assert!(window.session.app_libraries_idle());
}

#[cfg(exact_app_http)]
mod network {
    use super::*;
    use exact_service_http::{AsyncHttpClient, HopBody, HopEvent, HopRequest, OnHopEvent};
    use std::collections::BTreeMap;
    use std::sync::{Condvar, Mutex};

    fn emit_reply(
        on_event: &OnHopEvent,
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) {
        on_event(HopEvent::Head { status, headers });
        on_event(HopEvent::Chunk {
            bytes: body,
            done: true,
        });
    }

    fn boot_http(
        source: &str,
        grants: &'static str,
        make: impl Fn() -> Result<Arc<dyn AsyncHttpClient>, String> + Send + Sync + 'static,
    ) -> Window {
        let plan = contract::compile(source).unwrap().encode();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            None,
        )
        .unwrap();
        let (tx, wakes) = mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        session.install_library_http(Arc::new(make));
        let entries: &'static [abi::Entry] = &[probe_entry as abi::Entry];
        let app = AppLibraries::linked(entries, grants);
        // SAFETY: `entries` and `Platform::NONE` live for `'static`.
        unsafe {
            session
                .install_app_libraries(&app, &abi::Platform::NONE, wake, 0)
                .unwrap();
        }
        let mut mirror = Mirror::default();
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        Window {
            session,
            mirror,
            wakes,
        }
    }

    struct FnClient<F: Fn(u64, HopRequest, OnHopEvent) + Send + Sync>(F);

    impl<F: Fn(u64, HopRequest, OnHopEvent) + Send + Sync> AsyncHttpClient for FnClient<F> {
        fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
            (self.0)(id, req, on_event);
        }
        fn read_next(&self, _: u64) {}
        fn push_body(&self, _: u64, _: Vec<u8>, _: bool) {}
        fn cancel(&self, _: u64) {}
    }

    #[test]
    fn a_source_sends_a_write_and_waits_for_the_reply() {
        let written = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sink = written.clone();
        let mut window = boot_http(
            r#"component App:
  mutation saved as shape string
  action go:
    send saved = add("http://127.0.0.1:4799/notes")
  view:
    column:
      button "Add" press=go testId="add"
      text `${saved ?? "idle"}`
"#,
            "net.fetch http://127.0.0.1:4799",
            move || {
                let sink = sink.clone();
                Ok(Arc::new(FnClient(move |_, req, on_event| {
                    assert!(req.writes);
                    if let HopBody::Bytes(b) = &req.body {
                        sink.lock().unwrap().extend_from_slice(b);
                    }
                    emit_reply(&on_event, 201, Vec::new(), b"saved".to_vec());
                })))
            },
        );
        window.press("add");
        window.wait_text("201 saved");
        assert_eq!(written.lock().unwrap().as_slice(), b"milk");
    }

    #[test]
    fn two_hundred_concurrent_requests_run_on_one_pooled_client_and_close_with_session() {
        #[derive(Default)]
        struct Pool {
            created: AtomicUsize,
            dropped: AtomicUsize,
            in_flight: Mutex<BTreeMap<u64, OnHopEvent>>,
        }
        struct Client(Arc<Pool>);
        impl Drop for Client {
            fn drop(&mut self) {
                self.0.dropped.fetch_add(1, Ordering::SeqCst);
            }
        }
        impl AsyncHttpClient for Client {
            fn start(&self, id: u64, _: HopRequest, on_event: OnHopEvent) {
                self.0.in_flight.lock().unwrap().insert(id, on_event);
            }
            fn read_next(&self, _: u64) {}
            fn push_body(&self, _: u64, _: Vec<u8>, _: bool) {}
            fn cancel(&self, id: u64) {
                self.0.in_flight.lock().unwrap().remove(&id);
            }
        }

        let pool = Arc::<Pool>::default();
        let p = pool.clone();
        let mut window = boot_http(
            r#"component App:
  resource total = burst("http://127.0.0.1:4799/item", 200) as shape number
  view:
    text `ok=${total}`
"#,
            "net.fetch http://127.0.0.1:4799",
            move || {
                p.created.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(Client(p.clone())))
            },
        );
        let deadline = std::time::Instant::now() + LIMIT;
        while pool.in_flight.lock().unwrap().len() < 200 {
            assert!(
                std::time::Instant::now() < deadline,
                "only {} of 200 requests in flight",
                pool.in_flight.lock().unwrap().len()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pool.created.load(Ordering::SeqCst), 1);
        let pending = std::mem::take(&mut *pool.in_flight.lock().unwrap());
        for (_, on_event) in pending {
            emit_reply(&on_event, 200, Vec::new(), b"ok".to_vec());
        }
        window.wait_text("ok=200");
        drop(window);
        let deadline = std::time::Instant::now() + LIMIT;
        while pool.dropped.load(Ordering::SeqCst) < 1 {
            assert!(std::time::Instant::now() < deadline, "pool not dropped");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_request_outside_the_grants_is_not_sent() {
        let opened = Arc::new(AtomicUsize::new(0));
        let seen = opened.clone();
        let mut window = boot_http(
            r#"component App:
  resource added = add("http://127.0.0.1:4799/notes") as shape string
  derive code = match failure(added) { case some(f) => f.code, case none => "" }
  view:
    text code
"#,
            "net.fetch https://example.com",
            move || {
                let seen = seen.clone();
                Ok(Arc::new(FnClient(move |_, _, on_event| {
                    seen.fetch_add(1, Ordering::SeqCst);
                    on_event(HopEvent::Failed("unexpected".into()));
                })))
            },
        );
        window.wait_text("E_NETWORK");
        assert_eq!(opened.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_dropped_call_and_a_closed_session_cancel_in_flight_requests() {
        #[derive(Default)]
        struct Server {
            seen: Mutex<(usize, usize)>,
            changed: Condvar,
        }
        impl Server {
            fn wait(&self, done: impl Fn(&(usize, usize)) -> bool) -> bool {
                let seen = self.seen.lock().unwrap();
                let waited = self.changed.wait_timeout_while(seen, LIMIT, |s| !done(s));
                !waited.unwrap().1.timed_out()
            }
        }
        struct Hanging(Arc<Server>, Mutex<BTreeMap<u64, OnHopEvent>>);
        impl AsyncHttpClient for Hanging {
            fn start(&self, id: u64, _: HopRequest, on_event: OnHopEvent) {
                self.1.lock().unwrap().insert(id, on_event);
                self.0.seen.lock().unwrap().0 += 1;
                self.0.changed.notify_all();
            }
            fn read_next(&self, _: u64) {}
            fn push_body(&self, _: u64, _: Vec<u8>, _: bool) {}
            fn cancel(&self, id: u64) {
                if self.1.lock().unwrap().remove(&id).is_some() {
                    self.0.seen.lock().unwrap().1 += 1;
                    self.0.changed.notify_all();
                }
            }
        }

        let app = r#"component App:
  state shown = true
  resource added = add("http://127.0.0.1:4799/notes") when shown as shape string
  action hide:
    shown = false
  view:
    column:
      button "Hide" press=hide testId="hide"
      text added
"#;
        let grants = "net.fetch http://127.0.0.1:4799";
        let (hidden, closed) = (Arc::<Server>::default(), Arc::<Server>::default());
        let h = hidden.clone();
        let c = closed.clone();
        let mut hides = boot_http(app, grants, move || {
            Ok(Arc::new(Hanging(h.clone(), Mutex::default())))
        });
        let closes = boot_http(app, grants, move || {
            Ok(Arc::new(Hanging(c.clone(), Mutex::default())))
        });
        assert!(hidden.wait(|s| s.0 == 1) && closed.wait(|s| s.0 == 1));
        hides.press("hide");
        assert!(hidden.wait(|s| s.1 == 1), "the dropped call");
        drop(closes);
        assert!(closed.wait(|s| s.1 == 1), "the closed session");
    }

    #[test]
    fn an_account_change_while_a_compiled_call_waits_closes_the_library_and_cancels_its_request() {
        #[derive(Default)]
        struct Server {
            seen: Mutex<(usize, usize)>,
            changed: Condvar,
        }
        impl Server {
            fn wait(&self, done: impl Fn(&(usize, usize)) -> bool) -> bool {
                let seen = self.seen.lock().unwrap();
                let waited = self.changed.wait_timeout_while(seen, LIMIT, |s| !done(s));
                !waited.unwrap().1.timed_out()
            }
        }
        struct Hanging(Arc<Server>, Mutex<BTreeMap<u64, OnHopEvent>>);
        impl AsyncHttpClient for Hanging {
            fn start(&self, id: u64, _: HopRequest, on_event: OnHopEvent) {
                self.1.lock().unwrap().insert(id, on_event);
                self.0.seen.lock().unwrap().0 += 1;
                self.0.changed.notify_all();
            }
            fn read_next(&self, _: u64) {}
            fn push_body(&self, _: u64, _: Vec<u8>, _: bool) {}
            fn cancel(&self, id: u64) {
                if self.1.lock().unwrap().remove(&id).is_some() {
                    self.0.seen.lock().unwrap().1 += 1;
                    self.0.changed.notify_all();
                }
            }
        }

        let source = r#"routes nav
  home "/" Home
    secret "/secret" Home window=reuse
      when signedIn else redirect login
  login "/login" Login
  notfound Login

component App
  state signedIn = true
  action signOut
    signedIn = false
    nav = reset(nav, "/login")
  provide
    signOut = signOut
  view
    main width="100%" height="100%"
      outlet

component Home
  inject
    signOut: action
  state run = 0
  state ask = false
  resource seen = count(run) when run > 0 as shape number
  resource added = add("http://127.0.0.1:4799/notes") when ask as shape string
  action start
    ask = true
  action again
    run = run + 1
  view
    column
      text `seen=${seen}`
      text `${added}`
      button "Start" press=start testId="start"
      button "Again" press=again testId="again"
      button "Sign out" press=signOut testId="sign-out"

component Login
  state ready = false
  resource after = count(99) when ready as shape number
  action check
    ready = true
  view
    column
      button "Check" press=check testId="check"
      text `after=${after}`
"#;
        let plan = contract::compile(source).unwrap().encode();
        let app = exact_android::window::AndroidApp::from_bytes(&plan).unwrap();
        let vp = Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        };
        let mut primary = Session::new_in_app(
            &app,
            1,
            true,
            false,
            "/",
            None,
            vp,
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        )
        .unwrap();
        let mut secondary = Session::new_in_app(
            &app,
            2,
            false,
            true,
            "/",
            None,
            vp,
            SafeAreaInsets::default(),
            FixedMeasure,
            || {},
        )
        .unwrap();
        let (tx, wakes) = mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        let server = Arc::<Server>::default();
        let srv = server.clone();
        secondary.install_library_http(Arc::new(move || {
            Ok(Arc::new(Hanging(srv.clone(), Mutex::default())))
        }));
        let entries: &'static [abi::Entry] = &[probe_entry as abi::Entry];
        let libs = AppLibraries::linked(entries, "net.fetch http://127.0.0.1:4799");
        // SAFETY: `entries` and `Platform::NONE` live for `'static`.
        unsafe {
            secondary
                .install_app_libraries(&libs, &abi::Platform::NONE, wake, 0)
                .unwrap();
        }
        primary.install_no_app_libraries(0);
        let mut primary_mirror = Mirror::default();
        if let Some(delta) = primary.take_and_acknowledge_delta() {
            primary_mirror.apply(&delta);
        }
        let mut sec_mirror = Mirror::default();
        if let Some(delta) = secondary.take_and_acknowledge_delta() {
            sec_mirror.apply(&delta);
        }
        let mut window = Window {
            session: secondary,
            mirror: sec_mirror,
            wakes,
        };
        window.press("again");
        window.wait_text("seen=1");
        window.press("again");
        window.wait_text("seen=2");

        // Start a compiled HTTP call that blocks on the server, then sign out from the sibling.
        window.press("start");
        assert!(server.wait(|s| s.0 == 1), "request did not start");

        let sign_out = primary_mirror.by_test_id("sign-out").unwrap();
        let sign_out_gen = primary_mirror.nodes[&sign_out].generation;
        assert!(primary.press(primary_mirror.revision, sign_out, sign_out_gen, 10));
        assert_eq!(app.auth_epoch(), 1);

        assert!(window.session.sync_auth_fence_at(20));
        if let Some(delta) = window.session.take_and_acknowledge_delta() {
            window.mirror.apply(&delta);
        }
        assert!(
            server.wait(|s| s.1 == 1),
            "account change did not cancel the in-flight compiled HTTP request"
        );
        // The library closed and reopened fresh: `count` starts from 1 again, not 3.
        window.press("check");
        window.wait_text("after=1");
    }

    #[test]
    fn panic_between_write_and_reply_gives_e_unknown_one_write_and_working_next_call() {
        let writes = Arc::new(AtomicUsize::new(0));
        let w = writes.clone();
        let mut window = boot_http(
            r#"component App:
  mutation failedWrite as shape string
  mutation nextWrite as shape string
  derive outcome = match failedWrite { case none => "idle", case some(v) => v }
  derive errCode = match failure(failedWrite) { case some(f) => f.code, case none => "none" }
  derive second = match nextWrite { case none => "idle", case some(v) => v }
  action doCrash:
    send failedWrite = crashAfterWrite("http://127.0.0.1:4799/notes")
  action doNext:
    send nextWrite = add("http://127.0.0.1:4799/notes")
  view:
    column:
      button "Crash" press=doCrash testId="crash"
      button "Next" press=doNext testId="next"
      text errCode
      text second
"#,
            "net.fetch http://127.0.0.1:4799",
            move || {
                let w = w.clone();
                Ok(Arc::new(FnClient(move |_, _, on_event| {
                    w.fetch_add(1, Ordering::SeqCst);
                    emit_reply(&on_event, 201, Vec::new(), b"ok".to_vec());
                })))
            },
        );
        window.press("crash");
        window.wait_text("E_UNKNOWN");
        assert_eq!(writes.load(Ordering::SeqCst), 1);

        // Next call reopens cleanly and completes.
        window.press("next");
        window.wait_text("201 ok");
        assert_eq!(writes.load(Ordering::SeqCst), 2);
    }

    #[cfg(all(exact_app_direct, exact_local_calls, feature = "ibex-carrier"))]
    #[test]
    fn ts_mutation_uses_both_exact_http_and_exact_app_direct() {
        use exact_android::app_http::Step;
        use exact_android::encode_http_headers;
        use exact_js_api::direct::{DirectFunction, DirectParam, DirectReturn, DirectTrailer};

        unsafe extern "C" fn scale_fn(
            args: *const abi::DirectArg,
            out: *mut std::ffi::c_void,
        ) -> i32 {
            out.cast::<f64>().write((*args).number * 3.0);
            0
        }

        fn scale_spec() -> DirectFunction {
            DirectFunction {
                name: "scale".into(),
                params: vec![DirectParam::Number],
                ret: DirectReturn::Number,
            }
        }

        unsafe extern "C" fn direct_entry(_: *const abi::Platform) -> *const abi::Library {
            static LIBRARY: OnceLock<abi::Library> = OnceLock::new();
            LIBRARY.get_or_init(|| {
                let digest = scale_spec().digest();
                exact_app::__private::library::<Probe>(
                    exact_app::__private::exports_with_functions(
                        &[],
                        &[("scale", digest.as_str())],
                    ),
                    &[exact_app::__private::Function(
                        scale_fn as *const std::ffi::c_void,
                    )],
                )
            })
        }

        let source = r#"import { fetch } from "exact:http";
import { scale } from "exact:app";
function save(url) {
    const reply = fetch(url, { method: "POST", body: "ok" });
    return reply.status + ":" + scale(7);
}
export { save };"#;
        let range = source.rfind("export {").unwrap()..source.len();
        let bindings = vec![("save".to_owned(), "save".to_owned())];
        let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &bindings)
            .unwrap()
            .with_http()
            .with_direct_app();
        let trailer = DirectTrailer {
            tables: Vec::new(),
            functions: vec![scale_spec()],
        };
        let ibc = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
            .unwrap()
            .with_fetch_grants(&["net.fetch https://127.0.0.1:4433".into()])
            .with_direct_trailer(&trailer)
            .bytes;

        let plan = contract::compile(
            r#"component App:
  mutation saved as shape string
  action go:
    send saved = save("https://127.0.0.1:4433/items")
  view:
    column:
      button "Save" press=go testId="save"
      text `${saved ?? "idle"}`
"#,
        )
        .unwrap()
        .encode();
        let mut session = Session::boot_with_kept_and_ibc(
            &plan,
            1,
            Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            SafeAreaInsets::default(),
            FixedMeasure,
            None,
            Some(ibc),
        )
        .unwrap();
        let (tx, wakes) = mpsc::channel::<()>();
        let tx = Mutex::new(tx);
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.lock().unwrap().send(());
        });
        let read = AtomicBool::new(false);
        session.install_app_http(
            Arc::new(move |step, _id, _data| match step {
                Step::Open | Step::Close => None,
                Step::Write => Some(Vec::new()),
                Step::Head => {
                    Some(encode_http_headers(&[(":status".into(), "201".into())]).unwrap())
                }
                Step::Read => Some(if read.swap(true, Ordering::AcqRel) {
                    Vec::new()
                } else {
                    b"ok".to_vec()
                }),
                _ => None,
            }),
            wake.clone(),
        );
        let entries: &'static [abi::Entry] = &[direct_entry as abi::Entry];
        let app = AppLibraries::linked(entries, "");
        // SAFETY: `entries` and `Platform::NONE` live for `'static`.
        unsafe {
            session
                .install_app_libraries(&app, &abi::Platform::NONE, wake, 0)
                .unwrap();
        }
        let mut mirror = Mirror::default();
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        let node = mirror.by_test_id("save").unwrap();
        let gen = mirror.nodes[&node].generation;
        assert!(session.press(mirror.revision, node, gen, 1));
        wakes.recv_timeout(LIMIT).unwrap();
        assert!(session.wake_app_http(2));
        let delta = session.take_and_acknowledge_delta().unwrap();
        mirror.apply(&delta);
        let texts = mirror.texts_under(mirror.roots[0]);
        assert!(
            texts.iter().any(|t| t == "201:21"),
            "expected exact:http + exact:app direct reply 201:21, got {texts:?}"
        );
    }
}

#[cfg(exact_app_streams)]
#[test]
fn android_ordinary_wake_holds_latest_stream_until_frame_flush() {
    let app = r#"component App:
  resource live = latestStream() as shape number else empty()
  view:
    text `${live}`
"#;
    let mut win = Window::open(app);
    let _ = win.wakes.recv_timeout(Duration::from_secs(2));
    std::thread::sleep(Duration::from_millis(30));
    let _ = win.session.wake_app_libraries(1);
    if let Some(delta) = win.session.take_and_acknowledge_delta() {
        win.mirror.apply(&delta);
    }
    let texts = win.mirror.texts_under(win.mirror.roots[0]);
    assert!(
        !texts.iter().any(|t| t == "42"),
        "ordinary wake_app_libraries must NOT flush latest-value samples before a Choreographer frame (got {texts:?})"
    );
    assert!(win.session.has_pending_latest_streams());
    assert!(win.session.wake_app_libraries_frame(2));
    if let Some(delta) = win.session.take_and_acknowledge_delta() {
        win.mirror.apply(&delta);
    }
    let texts = win.mirror.texts_under(win.mirror.roots[0]);
    assert!(
        texts.iter().any(|t| t == "42"),
        "wake_app_libraries_frame must flush the coalesced latest-value sample (got {texts:?})"
    );
    assert!(!win.session.has_pending_latest_streams());
}

#[cfg(exact_rust_sources)]
#[test]
fn app_library_combines_with_linked_rust_queries_in_one_session() {
    use exact_android::BootInputs;
    let plan = contract::compile(
        r#"component App:
  resource a = fromRust() as shape string
  resource b = fromModule() as shape string
  view:
    column:
      text a
      text b
"#,
    )
    .unwrap()
    .encode();
    let (tx, wakes) = mpsc::channel::<()>();
    let tx = std::sync::Mutex::new(tx);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = tx.lock().unwrap().send(());
    });
    let provider: exact_android::SourceRegistration = (&["fromModule"], |wake| {
        Box::new(exact_android::query_worker(wake, |_| {
            move |name: &str, _args: &[u8], _waits: &dyn Fn() -> bool| {
                assert_eq!(name, "fromModule");
                exact_engine_api::Reply::Called(Ok(
                    exact_plan::Value::from("module-side").to_bytes()
                ))
            }
        }))
    });
    let mut session = Session::boot_with_inputs(
        &plan,
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
        BootInputs::default().with_linked_sources(provider, wake.clone()),
    )
    .unwrap();
    let entries: &'static [abi::Entry] = &[probe_entry as abi::Entry];
    let app = AppLibraries::linked(entries, "");
    // SAFETY: `entries` and `Platform::NONE` live for `'static`.
    unsafe {
        session
            .install_app_libraries(&app, &abi::Platform::NONE, wake, 0)
            .unwrap();
    }
    let mut mirror = Mirror::default();
    let deadline = std::time::Instant::now() + LIMIT;
    loop {
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        let texts = mirror
            .roots
            .first()
            .map(|&root| mirror.texts_under(root))
            .unwrap_or_default();
        if texts.iter().any(|t| t == "rust-side") && texts.iter().any(|t| t == "module-side") {
            return;
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for both replies: {texts:?}"
        );
        wakes.recv_timeout(remaining).unwrap();
        let _ = session.wake_app_libraries(2);
        let _ = session.owner_wake(2);
    }
}
