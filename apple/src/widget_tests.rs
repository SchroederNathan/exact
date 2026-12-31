use super::*;
use crate::tests::{presented, Measured};

#[test]
fn a_ticking_time_names_its_instant_and_a_fixed_one_does_not() {
    let source = r#"component App:
  view:
    column:
      time datetime=1700000300000 format="countdown"
      time datetime=1700000300000 format="timer"
      time datetime=1700000300000 format="relative"
      time datetime=1700000300000 format="date-medium"
      time datetime=1700000300000
      text "Plain"
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 905, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let shown = presented(&mut session);
    let texts = shown.texts.iter().map(|row| row.node);
    let raw = std::ptr::from_mut(&mut session).cast();
    let mut read = Vec::new();
    for node in texts {
        let mut instant = 0.;
        let kind = unsafe { exact_widget_time(raw, node, &raw mut instant) };
        read.push((kind, instant));
    }
    let instant = 1_700_000_300_000.;
    assert_eq!(
        read,
        [
            (3, instant),
            (2, instant),
            (1, instant),
            (0, instant),
            (0, instant),
            (0, 0.)
        ]
    );
}

#[test]
fn progress_reads_the_interval_and_the_nearest_accent() {
    let source = r##"component App:
  state start = 1000
  view:
    column:
      column accent-color="light-dark(#112233, #445566)":
        progress start=start end=3000 accent-color="#9ccc65"
        progress start=start end=3000 format="countdown"
        progress start=3000 end=start accent-color="auto"
      progress value=1 max=4
"##;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 909, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let mut scene = exact_scene::Snapshot::default();
    scene.apply(&presented(&mut session)).unwrap();
    let raw = std::ptr::from_mut(&mut session).cast();
    let mut intervals = Vec::new();
    let mut accents = Vec::new();
    for item in &scene.tables().items {
        if item.node.kind != exact_scene::Kind::Progress as u32 {
            continue;
        }
        let node = item.node.node;
        let (mut start, mut end, mut down) = (0., 0., false);
        let timed = unsafe { exact_widget_interval(raw, node, &mut start, &mut end, &mut down) };
        intervals.push(timed.then_some((start, end, down)));
        let (mut light, mut dark) = (0, 0);
        let tinted = unsafe { exact_widget_accent(raw, node, &mut light, &mut dark) };
        accents.push(tinted.then_some([light, dark]));
    }
    assert_eq!(
        intervals,
        [
            Some((1000., 3000., false)),
            Some((1000., 3000., true)),
            None,
            None
        ]
    );
    assert_eq!(
        accents,
        [
            Some([0x9ccc65ff; 2]),
            Some([0x112233ff, 0x445566ff]),
            None,
            None
        ]
    );
}

/// Whether each text settles in the slot, and what the slot then holds.
fn settled(slot: &str, texts: &[&str]) -> Vec<(bool, String)> {
    let source = format!(
        "type Props = {{ title: string, at: number? }}\ncomponent App:\n  state {slot} = Props(title=\"Preview\", at=none)\n  view:\n    text {slot}.title\n"
    );
    let plan = contract::compile(&source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 906, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let raw = std::ptr::from_mut(&mut session).cast();
    let settle = |saved: &&str| {
        let settled = unsafe { exact_widget_settle(raw, saved.as_ptr(), saved.len()) };
        let value = session.engine().unwrap().engine.slot_by_name(slot);
        (settled, format!("{value:?}"))
    };
    texts.iter().map(settle).collect()
}

#[test]
fn saved_props_replace_the_preview_and_others_do_not() {
    let tea = r#"["{title:s,at:?n,}",["Tea",3]]"#;
    let all = settled(
        "snapshot_props",
        &[tea, r#"["{title:s,}",["Milk"]]"#, "", "[1"],
    );
    assert!(all[0].0 && all[0].1.contains("Tea"), "{all:?}");
    for other in &all[1..] {
        assert_eq!(*other, (false, all[0].1.clone()));
    }
}

#[test]
fn a_choice_that_the_app_does_not_offer_leaves_the_default() {
    // An enum's default can be any member, and a `string` field takes what the menu offers.
    let source = r#"type Choices = { rows: enum<"one", "two">, unit: string }
component App:
  state snapshot_configuration = Choices(rows="two", unit="°C")
  view:
    text `${snapshot_configuration.rows} ${snapshot_configuration.unit}`
"#;
    let plan = contract::compile(source).unwrap().encode();
    for (choices, shown) in [
        ("unit\0°F\0rows\0one", ["one", "°F"]),
        ("rows\0three\0unit\0°F", ["two", "°F"]),
        ("rows\0one", ["one", "°C"]),
        ("gone\0one\0rows", ["two", "°C"]),
    ] {
        let mut session =
            Session::boot::<false>(&plan, 907, 390., 700., 17., Box::new(Measured)).unwrap();
        assert!(session.open("/"), "{}", session.error);
        let raw = std::ptr::from_mut(&mut session).cast();
        assert!(unsafe { exact_widget_choose(raw, choices.as_ptr(), choices.len()) });
        let engine = &session.engine().unwrap().engine;
        let value = engine.slot_by_name("snapshot_configuration").unwrap();
        let shown = Value::Record(shown.map(Value::str).into_iter().collect());
        assert_eq!(value, &shown, "{choices}");
    }
}

#[test]
fn a_chosen_row_of_the_app_is_its_id_and_none_before() {
    let source = r#"type Choices = { city: string? }
component App:
  state snapshot_configuration = Choices(city=none)
  view:
    text (snapshot_configuration.city ?? "none")
"#;
    let plan = contract::compile(source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 908, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let raw = std::ptr::from_mut(&mut session).cast();
    let oslo = Value::some(Value::str("oslo"));
    for (choices, city) in [
        ("city\0oslo", oslo),
        ("land\0no", Value::NONE),
        ("", Value::NONE),
    ] {
        assert!(unsafe { exact_widget_choose(raw, choices.as_ptr(), choices.len()) });
        let engine = &session.engine().unwrap().engine;
        let value = engine.slot_by_name("snapshot_configuration").unwrap();
        assert_eq!(value, &Value::record(vec![city]), "{choices}");
    }
}

/// ActivityKit keeps the fields of a state by name, in any order.
#[test]
fn the_state_of_an_activity_is_its_json() {
    let tea = r#"{"at":3,"title":"Tea"}"#;
    let all = settled(
        "snapshot_state",
        &[tea, r#"{"title":"Milk"}"#, r#"{"title":1,"at":null}"#, "{"],
    );
    assert!(all[0].0 && all[0].1.contains("Tea"), "{all:?}");
    for other in &all[1..] {
        assert_eq!(*other, (false, all[0].1.clone()));
    }
}

fn departures(requires_secrets: bool) -> Vec<u8> {
    let widget = contract::Widget {
        kind: "departures".into(),
        title: None,
        description: None,
        families: vec!["systemSmall".into()],
        watch_families: vec![],
        component: "Card".into(),
        props: "Props".into(),
        refresh: "nextTrains".into(),
        requires_secrets,
        preview: serde_json::json!({"title": "Preview"}),
        configuration: None,
    };
    let source = r#"type Props = { title: string }
component App:
  view:
    text "App"
component Card:
  props:
    title: string
  view:
    text title
"#;
    let snapshot = contract::snapshot::compile(source, &widget).unwrap();
    let mut plan = b"departures\0".to_vec();
    plan.extend(snapshot.encode());
    plan
}

#[test]
fn standalone_refresh_uses_the_declared_source_and_only_the_supplied_clock() {
    let plan = departures(false);
    let module = exact_js_ibex_compile::compile_module(
        "widget.ts",
        r#"export function nextTrains(now: number) {
            if (now === 0) return [];
            if (now === 1) return [{date: now, props: {title: 1}}];
            if (now === 2) return [{date: Date.now(), props: {title: "Clock"}}];
            if (now === 3) while (true) {}
            if (now === 4) return [{date: Infinity, props: {title: "Invalid"}}];
            if (now === 5) return [{date: new Uint8Array(16 << 20).length, props: {title: "Large"}}];
            return [{date: now + 60, props: {title: "Later"}}, {date: now, props: {title: "Now"}}];
        }"#,
    )
    .unwrap()
    .with_grants(exact_js_api::StatelessGrants::CLOCK);
    let call = |plan: &[u8], now, out: &mut [u8]| unsafe {
        exact_widget_refresh(
            plan.as_ptr(),
            plan.len(),
            module.bytes.as_ptr(),
            module.bytes.len(),
            now,
            out.as_mut_ptr(),
            out.len(),
        )
    };
    let expected = b"100 [\"{title:s,}\",[\"Now\"]]\n160 [\"{title:s,}\",[\"Later\"]]\n";
    let mut out = [0; 128];
    assert_eq!(call(&plan, 100., &mut out), expected.len() as isize);
    assert_eq!(&out[..expected.len()], expected);
    out.fill(0);
    assert_eq!(call(&plan, 0., &mut out), 0);
    for now in [1., 2., 3., 4., 5., f64::NAN] {
        assert!(call(&plan, now, &mut out) < 0, "{now}");
    }
    assert!(call(&plan, 100., &mut out[..1]) < 0);
    assert!(call(&plan[1..], 100., &mut out) < 0);
    assert_eq!(out, [0; 128]);
}

#[test]
fn signed_standalone_refresh_reads_only_declared_secrets_and_cannot_change_them() {
    use exact_js_ibex::JsHttpTransport;
    use exact_service_http::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
    use exact_service_secrets::SecretStore;
    use std::net::IpAddr;
    use std::sync::Arc;

    struct Store;
    impl SecretStore for Store {
        fn read(&self, name: &str) -> Result<Option<String>, String> {
            assert_eq!(name, "token");
            Ok(Some("fake-credential".into()))
        }

        fn write(&self, _: &str, _: Option<Option<&str>>, _: Option<&str>) -> Result<bool, String> {
            panic!("a widget changed a secret")
        }

        fn protect(&self, _: &str, _: &str) -> bool {
            panic!("a widget requested user presence")
        }
    }

    struct Server;
    impl HttpTransport for Server {
        fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String> {
            assert_eq!(host, "api.example.test");
            Ok(vec![IpAddr::from([93, 184, 216, 34])])
        }

        fn send_hop(
            &self,
            request: &HttpRequest,
            _: IpAddr,
            reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
            assert_eq!(request.url, "https://api.example.test/next");
            assert!(request.headers.iter().any(|(key, value)| {
                key.eq_ignore_ascii_case("authorization") && value == "Bearer fake-credential"
            }));
            reserve(3)?;
            Ok(HttpResponse {
                status: 203,
                headers: vec![],
                body: Box::new(std::io::empty()),
            })
        }
    }
    impl JsHttpTransport for Server {}

    let source = r#"import { read, write, remove } from "exact:secrets";
import { fetch } from "exact:http";
async function nextTrains(now) {
    if (now === 0) return [];
    const token = await read("token");
    if (now === 1) return [{date: now, props: {title: token}}];
    try { await write("token", "changed"); return []; }
    catch (e) { if (e.code !== "CAP_DENIED") throw e; }
    try { await remove("token"); return []; }
    catch (e) { if (e.code !== "CAP_DENIED") throw e; }
    try { await read("other"); return []; }
    catch (e) { if (e.code !== "CAP_DENIED") throw e; }
    const reply = fetch("https://api.example.test/next", {headers: {Authorization: "Bearer " + token}});
    return [{date: now, props: {title: String(reply.status)}}];
}
export { nextTrains };"#;
    let range = source.rfind("export {").unwrap()..source.len();
    let exports = [("nextTrains".into(), "nextTrains".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(source, range.clone(), &exports)
        .unwrap()
        .with_http()
        .with_secrets();
    let module =
        exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let plan = departures(true);
    let run = |now, fetch: &str, secret: &str| {
        let module = module
            .clone()
            .with_fetch_grants(&[fetch.into()])
            .with_secret_grants(&[secret.into()])
            .confined_stateless();
        assert!(refresh(&plan, &module.bytes, now).is_none());
        auth::signed_refresh(&plan, &module.bytes, now, Arc::new(Store), Arc::new(Server))
    };
    let https = "net.fetch https://api.example.test";
    let keep = "secret.keep token";
    assert_eq!(
        run(100., https, keep).as_deref(),
        Some("100 [\"{title:s,}\",[\"203\"]]\n")
    );
    // Reject the module before invoking even a refresh that makes no request.
    assert_eq!(run(0., https, keep).as_deref(), Some(""));
    for origin in ["https://169.254.169.254", "https://127.0.0.1"] {
        assert!(
            run(0., &format!("net.fetch {origin}"), keep).is_none(),
            "{origin}"
        );
    }
    assert!(run(1., https, keep).is_none());
    assert!(run(100., https, "secret.keep token user-presence").is_none());
    assert!(run(100., "net.fetch https://*.example.test", keep).is_none());
    assert!(run(100., "net.fetch http://api.example.test", keep).is_none());
    assert!(run(100., "net.fetch https://other.example.test", keep).is_none());
}

#[cfg(exact_app_library)]
#[test]
fn compiled_library_refresh_answers_timeline_without_size_cap() {
    use exact_app::__private::{exports, library, Answering, App, RawTable, Value as AppValue};
    use exact_app::abi::{Library, Platform};
    use exact_library_session::AppLibraries;
    use std::rc::Rc;

    #[derive(Default)]
    struct Trains;
    impl App for Trains {
        fn call(self: Rc<Self>, source: &str, args: Vec<AppValue>, _: Vec<RawTable>) -> Answering {
            let source = source.to_owned();
            Box::pin(async move {
                if source != "nextTrains" {
                    return Err(exact_app::Error::code("E_UNKNOWN", source));
                }
                let Some(&AppValue::Number(now)) = args.first() else {
                    return Err(exact_app::Error::code("E_ARGS", "expected now"));
                };
                if now == 0.0 {
                    return Ok(AppValue::List(Vec::new()).into());
                }
                if now == 1.0 {
                    return Ok(AppValue::List(vec![AppValue::Record(vec![
                        AppValue::Number(now),
                        AppValue::Record(vec![AppValue::Number(1.0)]),
                    ])])
                    .into());
                }
                if now == 2.0 {
                    panic!("seeded widget refresh panic");
                }
                if now == 3.0 {
                    // > 300 KiB formatted timeline: proves no 256 KiB output buffer cap.
                    let big = "S".repeat(1200);
                    let entries = (0..300)
                        .map(|i| {
                            AppValue::Record(vec![
                                AppValue::Number(now + i as f64),
                                AppValue::Record(vec![AppValue::Text(format!("{big}-{i}"))]),
                            ])
                        })
                        .collect();
                    return Ok(AppValue::List(entries).into());
                }
                Ok(AppValue::List(vec![
                    AppValue::Record(vec![
                        AppValue::Number(now + 60.0),
                        AppValue::Record(vec![AppValue::Text("Later".into())]),
                    ]),
                    AppValue::Record(vec![
                        AppValue::Number(now),
                        AppValue::Record(vec![AppValue::Text("Now".into())]),
                    ]),
                ])
                .into())
            })
        }
    }

    extern "C" fn entry(_: *const Platform) -> *const Library {
        Box::leak(Box::new(library::<Trains>(exports(&["nextTrains"]), &[])))
    }

    static ENTRIES: [exact_app::abi::Entry; 1] = [entry];
    let libs = AppLibraries::linked_with_sources(&ENTRIES, "", "nextTrains");
    let plan = departures(false);

    unsafe extern "C" fn capture(ctx: *mut c_void, ptr: *const u8, len: usize) {
        let out = &mut *ctx.cast::<Option<String>>();
        let slice = if ptr.is_null() || len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(ptr, len)
        };
        *out = Some(String::from_utf8(slice.to_vec()).unwrap());
    }

    let call = |plan: &[u8], now: f64| -> Option<String> {
        let mut out: Option<String> = None;
        let ok = unsafe {
            exact_widget_library_refresh(
                plan.as_ptr(),
                plan.len(),
                &libs,
                now,
                (&raw mut out).cast(),
                Some(capture),
            )
        };
        ok.then(|| out.unwrap())
    };

    assert_eq!(
        call(&plan, 100.0).as_deref(),
        Some("100 [\"{title:s,}\",[\"Now\"]]\n160 [\"{title:s,}\",[\"Later\"]]\n")
    );
    assert_eq!(call(&plan, 0.0).as_deref(), Some(""));
    let big = call(&plan, 3.0).expect("large timeline > 300 KiB must succeed without cap");
    assert!(big.len() > 300_000, "got {} bytes", big.len());
    assert!(big.contains("-299\"]]\n"));
    for bad in [1.0, 2.0, f64::NAN] {
        assert!(call(&plan, bad).is_none(), "{bad}");
    }
    assert!(call(&plan[1..], 100.0).is_none());
}

#[cfg(all(exact_app_library, exact_app_http))]
#[test]
fn compiled_library_refresh_http_sends_concurrent_requests_and_enforces_grants() {
    use exact_app::__private::{exports, library, Answering, App, RawTable, Value as AppValue};
    use exact_app::abi::{Library, Platform};
    use exact_library_session::AppLibraries;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::rc::Rc;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut req = Vec::new();
            let mut buf = [0u8; 512];
            while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                req.extend_from_slice(&buf[..n]);
            }
            let req = String::from_utf8_lossy(&req);
            let body = if req.starts_with("GET /north ") {
                "SF"
            } else {
                "SJ"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    #[derive(Default)]
    struct HttpTrains;
    impl App for HttpTrains {
        fn call(self: Rc<Self>, _: &str, args: Vec<AppValue>, _: Vec<RawTable>) -> Answering {
            Box::pin(async move {
                let Some(&AppValue::Number(port)) = args.first() else {
                    return Err(exact_app::Error::code("E_ARGS", "expected port"));
                };
                let port = port as u16;
                let denied = exact_app::http::get("https://denied.example.invalid/feed")
                    .send()
                    .await;
                let denied_code = match denied {
                    Err(e) => exact_app::Error::from(e).code,
                    Ok(_) => "ALLOWED".into(),
                };
                let (north, south) = exact_app::join!(
                    exact_app::http::get(format!("http://127.0.0.1:{port}/north")).send(),
                    exact_app::http::get(format!("http://127.0.0.1:{port}/south")).send(),
                );
                let north = String::from_utf8_lossy(&north?.body).into_owned();
                let south = String::from_utf8_lossy(&south?.body).into_owned();
                Ok(AppValue::List(vec![AppValue::Record(vec![
                    AppValue::Number(1000.0),
                    AppValue::Record(vec![AppValue::Text(format!(
                        "{north}+{south}:{denied_code}"
                    ))]),
                ])])
                .into())
            })
        }
    }

    extern "C" fn entry(_: *const Platform) -> *const Library {
        Box::leak(Box::new(library::<HttpTrains>(
            exports(&["nextTrains"]),
            &[],
        )))
    }

    // Minimal C-ABI pool hooks backed by std::net::TcpStream for hostless testing.
    struct Pool {
        ctx: *mut c_void,
        on_event: crate::library_http::OnHttpEvent,
        release: crate::library_http::Release,
    }
    unsafe impl Send for Pool {}
    unsafe extern "C" fn open_pool(
        ctx: *mut c_void,
        on_event: crate::library_http::OnHttpEvent,
        release: crate::library_http::Release,
    ) -> *mut c_void {
        Box::into_raw(Box::new(Pool {
            ctx,
            on_event,
            release,
        }))
        .cast()
    }
    unsafe extern "C" fn start_hop(
        pool: *mut c_void,
        id: u64,
        head: *const u8,
        head_len: usize,
        _: u8,
        _: *const u8,
        _: usize,
        _: u64,
        _: i64,
        _: u8,
        _: *const u8,
        _: usize,
        _: u8,
        _: u64,
    ) {
        let pool = &*pool.cast::<Pool>();
        let bytes = std::slice::from_raw_parts(head, head_len);
        let url_len = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
        let url = std::str::from_utf8(&bytes[4..4 + url_len])
            .unwrap()
            .to_owned();
        let ctx = pool.ctx as usize;
        let on_event = pool.on_event;
        std::thread::spawn(move || {
            let run = || -> Result<String, String> {
                let addr = url.strip_prefix("http://").ok_or("not http")?;
                let (host, path) = addr.split_once('/').ok_or("no path")?;
                let mut stream = std::net::TcpStream::connect(host).map_err(|e| e.to_string())?;
                let raw_req =
                    format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
                stream
                    .write_all(raw_req.as_bytes())
                    .map_err(|e| e.to_string())?;
                let mut raw = Vec::new();
                stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
                let text = String::from_utf8(raw).map_err(|e| e.to_string())?;
                let (_, body) = text.split_once("\r\n\r\n").ok_or("no headers")?;
                Ok(body.to_owned())
            };
            match run() {
                Ok(body) => {
                    let headers = 0u32.to_le_bytes();
                    on_event(
                        ctx as *mut c_void,
                        id,
                        1, // EV_HEAD
                        200,
                        headers.as_ptr(),
                        headers.len(),
                        0,
                    );
                    on_event(
                        ctx as *mut c_void,
                        id,
                        2, // EV_CHUNK
                        0,
                        body.as_ptr(),
                        body.len(),
                        1, // done = true
                    );
                }
                Err(msg) => {
                    on_event(
                        ctx as *mut c_void,
                        id,
                        5, // EV_FAILED
                        0,
                        msg.as_ptr(),
                        msg.len(),
                        0,
                    );
                }
            }
        });
    }
    unsafe extern "C" fn read_next(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn push_body(_: *mut c_void, _: u64, _: *const u8, _: usize, _: bool) {}
    unsafe extern "C" fn cancel_hop(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn close_pool(pool: *mut c_void) {
        let pool = Box::from_raw(pool.cast::<Pool>());
        (pool.release)(pool.ctx);
    }

    static ENTRIES: [exact_app::abi::Entry; 1] = [entry];
    let grants = format!("net.fetch http://127.0.0.1:{port}");
    let libs = AppLibraries::linked_with_sources(&ENTRIES, &grants, "nextTrains");
    let plan = departures(false);
    // Without HTTP hooks, the refresh must fail cleanly.
    assert!(refresh_library(&plan, &libs, port as f64, None).is_none());
    let hooks = crate::library_http::Hooks {
        http: crate::library_http::ExactLibraryHttpHooks {
            open: open_pool,
            start: start_hop,
            read_next,
            push_body,
            cancel: cancel_hop,
            close: close_pool,
        },
        transfers: None,
    };
    let text = refresh_library(&plan, &libs, port as f64, Some(hooks)).unwrap();
    assert_eq!(text, "1000 [\"{title:s,}\",[\"SF+SJ:E_NETWORK\"]]\n");
    server.join().unwrap();
}
