//! Integration test for the single unified windowless Apple compiled-code path
//! (`exact_library_background_run`) used by iOS `background_tasks`, `live_activities` `press`,
//! and macOS background tasks without an Ibex JavaScript engine (LLP 1266.003, LLP 1279).
#![cfg(all(exact_app_library, exact_app_background))]

use core::ffi::c_void;
use exact_app::__private::{Answer, Answering, App, RawTable as Table, Value};
use exact_app::Error;
use exact_apple_session::library_services::{
    bridge::{ExactAppleFolders, ExactAppleHttpHooks},
    exact_library_background_cancel_free, exact_library_background_cancel_new,
    exact_library_background_cancel_trigger, exact_library_background_run,
};
use exact_library_session::{abi, AppLibraries};
use std::cell::RefCell;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A handler that never answers connects to the address in its first argument. The app holds the
/// connection, which ends when the app is dropped.
#[derive(Default)]
struct BgApp {
    watched: RefCell<Option<TcpStream>>,
}

impl BgApp {
    async fn hang(&self, address: &str) -> ! {
        *self.watched.borrow_mut() = Some(TcpStream::connect(address).unwrap());
        std::future::pending::<()>().await;
        unreachable!()
    }
}

impl App for BgApp {
    fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<Table>) -> Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match (source.as_str(), &args[..]) {
                ("syncFeed", []) => Ok(Answer::Value(Value::Text("done".into()))),
                ("syncSleep", []) => {
                    exact_app::sleep(Duration::from_millis(20)).await;
                    Ok(Answer::Value(Value::Text("done".into())))
                }
                ("syncFile", []) => {
                    let dirs = exact_app::files::dirs().await?;
                    let body = std::fs::read_to_string(dirs.data.join("note.txt"))
                        .map_err(|e| Error::code("E_IO", e.to_string()))?;
                    Ok(Answer::Value(Value::Text(body)))
                }
                ("syncHang", [Value::Text(address)]) => self.hang(address).await,
                ("bumpActivity", [Value::Text(a), Value::Text(n), Value::Text(v)]) => {
                    Ok(Answer::Value(Value::Text(format!("{a}:{n}:{v}"))))
                }
                ("pressSleep", [Value::Text(a), Value::Text(n), Value::Text(v)]) => {
                    exact_app::sleep(Duration::from_millis(20)).await;
                    Ok(Answer::Value(Value::Text(format!("slept:{a}:{n}:{v}"))))
                }
                ("pressHang", [Value::Text(address), Value::Text(_), Value::Text(_)]) => {
                    self.hang(address).await
                }
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

unsafe extern "C" fn bg_entry(_: *const abi::Platform) -> *const abi::Library {
    // The host keeps the library for as long as the process runs.
    Box::leak(Box::new(exact_app::__private::library::<BgApp>(
        exact_app::__private::exports(&[
            "syncFeed",
            "syncSleep",
            "syncFile",
            "syncHang",
            "bumpActivity",
            "pressSleep",
            "pressHang",
        ]),
        &[],
    )))
}

unsafe extern "C" fn capture_reply(ctx: *mut c_void, ptr: *const u8, len: usize) {
    let out = &mut *(ctx as *mut Vec<u8>);
    out.clear();
    if !ptr.is_null() && len > 0 {
        out.extend_from_slice(std::slice::from_raw_parts(ptr, len));
    }
}

#[test]
fn compiled_library_answers_background_task_and_live_activity_press_without_ibex() {
    let plan = contract::compile(
        r#"component App:
  mutation synced as shape string
  mutation bumped as shape string
  action sync:
    send synced = syncFeed()
  action bump:
    send bumped = bumpActivity("act-1", "done", "ok")
  view:
    column:
      button "Sync" press=sync
      button "Bump" press=bump
"#,
    )
    .unwrap()
    .encode();

    let entries: &'static [abi::Entry] = &[bg_entry as abi::Entry];
    let libraries = AppLibraries::linked(entries, "");

    // 1. Background refresh handler through unified `exact_library_background_run`.
    let empty_args = exact_plan::Value::list(Vec::new()).to_bytes();
    let mut reply = Vec::new();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"syncFeed".as_ptr(),
            b"syncFeed".len(),
            empty_args.as_ptr(),
            empty_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 0, "background refresh handler should succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("done")
    );

    // 2. Live Activity press handler with 3 string arguments.
    let press_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("ok"),
    ])
    .to_bytes();
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"bumpActivity".as_ptr(),
            b"bumpActivity".len(),
            press_args.as_ptr(),
            press_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 0, "live activity press handler should succeed");
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("act-1:done:ok")
    );

    // 3. Handler not exported by compiled app code returns 2 so mixed hosts can fall back.
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"tsOnlyHandler".as_ptr(),
            b"tsOnlyHandler".len(),
            std::ptr::null(),
            0,
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(rc, 2, "non-compiled handler must return 2 for fallback");
    assert!(reply.is_empty());

    // 4. Timers (20 ms sleep) on both background_tasks and press handlers when enabled.
    #[cfg(exact_app_timers)]
    {
        for (handler, args, want) in [
            ("syncSleep", empty_args.as_slice(), "done"),
            ("pressSleep", press_args.as_slice(), "slept:act-1:done:ok"),
        ] {
            let t0 = Instant::now();
            reply.clear();
            let rc = unsafe {
                exact_library_background_run(
                    plan.as_ptr(),
                    plan.len(),
                    &libraries,
                    handler.as_ptr(),
                    handler.len(),
                    args.as_ptr(),
                    args.len(),
                    5_000,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    (&mut reply as *mut Vec<u8>).cast(),
                    Some(capture_reply),
                )
            };
            assert_eq!(rc, 0, "{handler} sleep must succeed");
            assert!(
                t0.elapsed() >= Duration::from_millis(15),
                "{handler} must actually sleep"
            );
            assert_eq!(
                exact_plan::Value::from_bytes(&reply).unwrap(),
                exact_plan::Value::from(want)
            );
        }
    }

    // 5. Files through `ExactAppleFolders` when enabled.
    #[cfg(exact_app_files)]
    {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let caches = dir.path().join("caches");
        let temp = dir.path().join("temp");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&caches).unwrap();
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(data.join("note.txt"), "from-apple-folder").unwrap();
        let d = data.to_string_lossy().into_owned();
        let c = caches.to_string_lossy().into_owned();
        let t = temp.to_string_lossy().into_owned();
        let folders = ExactAppleFolders {
            data: d.as_ptr(),
            data_len: d.len(),
            caches: c.as_ptr(),
            caches_len: c.len(),
            temp: t.as_ptr(),
            temp_len: t.len(),
            shared: std::ptr::null(),
            shared_len: 0,
            assets: std::ptr::null(),
            assets_len: 0,
        };
        reply.clear();
        let rc = unsafe {
            exact_library_background_run(
                plan.as_ptr(),
                plan.len(),
                &libraries,
                b"syncFile".as_ptr(),
                b"syncFile".len(),
                empty_args.as_ptr(),
                empty_args.len(),
                5_000,
                std::ptr::null_mut(),
                &folders,
                std::ptr::null(),
                0,
                std::ptr::null(),
                (&mut reply as *mut Vec<u8>).cast(),
                Some(capture_reply),
            )
        };
        assert_eq!(
            rc, 0,
            "file read in headless background handler must succeed"
        );
        assert_eq!(
            exact_plan::Value::from_bytes(&reply).unwrap(),
            exact_plan::Value::from("from-apple-folder")
        );
    }

    // 6. A handler that never answers stops at its budget and at an expiration. Each stop drops
    // the app, which ends its connection.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let listed = |words: &[&str]| {
        let words = words.iter().map(|word| exact_plan::Value::from(*word));
        exact_plan::Value::list(words.collect()).to_bytes()
    };
    for (handler, args) in [
        ("syncHang", listed(&[&address])),
        ("pressHang", listed(&[&address, "done", "ok"])),
    ] {
        for expires in [false, true] {
            let cancel = exact_library_background_cancel_new();
            let shared = cancel as usize;
            let connections = server.try_clone().unwrap();
            let watcher = std::thread::spawn(move || {
                let (stream, _) = connections.accept().unwrap();
                if expires {
                    unsafe { exact_library_background_cancel_trigger(shared as *mut c_void) };
                }
                stream
            });
            let begun = Instant::now();
            reply.clear();
            let rc = unsafe {
                exact_library_background_run(
                    plan.as_ptr(),
                    plan.len(),
                    &libraries,
                    handler.as_ptr(),
                    handler.len(),
                    args.as_ptr(),
                    args.len(),
                    if expires { 10_000 } else { 1_000 },
                    if expires {
                        cancel
                    } else {
                        std::ptr::null_mut()
                    },
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    (&mut reply as *mut Vec<u8>).cast(),
                    Some(capture_reply),
                )
            };
            assert_eq!(rc, 1, "{handler} must fail, expires={expires}");
            assert!(
                begun.elapsed() < Duration::from_secs(5),
                "{handler} must stop promptly, expires={expires}"
            );
            let mut stream = watcher.join().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let ended = stream.read(&mut [0]);
            assert_eq!(ended.unwrap(), 0, "{handler} must release its app");
            unsafe { exact_library_background_cancel_free(cancel) };
        }
    }
}

#[cfg(exact_app_http)]
#[test]
fn compiled_live_activity_press_sends_granted_http_and_refuses_ungranted() {
    type OnEvent = unsafe extern "C" fn(*mut c_void, u64, u8, u16, *const u8, usize, u64);
    const HEAD: u8 = 1;
    const CHUNK: u8 = 2;
    type Release = unsafe extern "C" fn(*mut c_void);

    #[derive(Default)]
    struct HttpPressApp;

    impl App for HttpPressApp {
        fn call(self: Rc<Self>, source: &str, args: Vec<Value>, _: Vec<Table>) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match (source.as_str(), &args[..]) {
                    ("pressAct", [Value::Text(id), Value::Text(name), Value::Text(url)]) => {
                        let reply = exact_app::http::get(url).send().await?;
                        let body = String::from_utf8_lossy(&reply.body);
                        Ok(Answer::Value(Value::Text(format!("{id}:{name}:{body}"))))
                    }
                    _ => Err(Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }

    unsafe extern "C" fn http_press_entry(_: *const abi::Platform) -> *const abi::Library {
        Box::leak(Box::new(exact_app::__private::library::<HttpPressApp>(
            exact_app::__private::exports(&["pressAct"]),
            &[],
        )))
    }

    struct StubPool {
        ctx: *mut c_void,
        deliver: OnEvent,
        done: Release,
    }
    unsafe extern "C" fn open_pool(
        ctx: *mut c_void,
        deliver: OnEvent,
        done: Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(StubPool { ctx, deliver, done })).cast()
    }
    unsafe extern "C" fn start_hop(
        pool: *mut c_void,
        id: u64,
        _head: *const u8,
        _head_len: usize,
        _body_kind: u8,
        _body: *const u8,
        _body_len: usize,
        _body_start: u64,
        _body_size: i64,
        _dest_kind: u8,
        _dest: *const u8,
        _dest_len: usize,
        _timeout_kind: u8,
        _timeout_ms: u64,
    ) {
        let p = &*(pool as *const StubPool);
        let body = b"ok-from-press";
        (p.deliver)(p.ctx, id, HEAD, 200, std::ptr::null(), 0, 0);
        (p.deliver)(p.ctx, id, CHUNK, 0, body.as_ptr(), body.len(), 1);
    }
    unsafe extern "C" fn read_next(_pool: *mut c_void, _id: u64) {}
    unsafe extern "C" fn push_body(
        _pool: *mut c_void,
        _id: u64,
        _bytes: *const u8,
        _len: usize,
        _eof: bool,
    ) {
    }
    unsafe extern "C" fn cancel_hop(_pool: *mut c_void, _id: u64) {}
    unsafe extern "C" fn close_pool(pool: *mut c_void) {
        let p = Box::from_raw(pool as *mut StubPool);
        (p.done)(p.ctx);
    }

    let plan = contract::compile(
        r#"component App:
  resource r = pressAct("act-1", "done", "https://api.example.test/ping") as shape string else empty()
  view:
    text r
"#,
    )
    .unwrap()
    .encode();
    let entries: &'static [abi::Entry] = &[http_press_entry as abi::Entry];
    let libraries = AppLibraries::linked(entries, "net.fetch https://api.example.test");
    let http_hooks = ExactAppleHttpHooks {
        open: open_pool,
        start: start_hop,
        read_next,
        push_body,
        cancel: cancel_hop,
        close: close_pool,
    };

    // 1. Granted origin succeeds in a Live Activity press handler.
    let allowed_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("https://api.example.test/ping"),
    ])
    .to_bytes();
    let mut reply = Vec::new();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"pressAct".as_ptr(),
            b"pressAct".len(),
            allowed_args.as_ptr(),
            allowed_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &http_hooks,
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(
        rc, 0,
        "granted HTTP request in compiled Live Activity press must succeed"
    );
    assert_eq!(
        exact_plan::Value::from_bytes(&reply).unwrap(),
        exact_plan::Value::from("act-1:done:ok-from-press")
    );

    // 2. Ungranted origin is refused by net.fetch grants.
    let denied_args = exact_plan::Value::list(vec![
        exact_plan::Value::from("act-1"),
        exact_plan::Value::from("done"),
        exact_plan::Value::from("https://denied.example.test/ping"),
    ])
    .to_bytes();
    reply.clear();
    let rc = unsafe {
        exact_library_background_run(
            plan.as_ptr(),
            plan.len(),
            &libraries,
            b"pressAct".as_ptr(),
            b"pressAct".len(),
            denied_args.as_ptr(),
            denied_args.len(),
            5_000,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            &http_hooks,
            (&mut reply as *mut Vec<u8>).cast(),
            Some(capture_reply),
        )
    };
    assert_eq!(
        rc, 1,
        "ungranted HTTP origin in compiled Live Activity press must be refused"
    );
}
