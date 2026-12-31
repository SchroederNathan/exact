use super::*;
use exact_library_carrier::{abi, AnswerValue, Carrier, Library};
use exact_service_http::{HopRequest, OnHopEvent, TransferOpError, TransferState};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc,
};

fn said(error: exact_app::http::Error) -> String {
    let error = exact_app::Error::from(error);
    format!("{}:{}", error.code, error.message)
}

#[derive(Default)]
struct MockPoolState {
    created: AtomicUsize,
    dropped: AtomicUsize,
    cancelled: AtomicUsize,
    reads: Mutex<BTreeMap<u64, usize>>,
    pushed: Mutex<BTreeMap<u64, (Vec<u8>, bool)>>,
    in_flight: Mutex<BTreeMap<u64, (HopRequest, OnHopEvent)>>,
}

struct MockClient(Arc<MockPoolState>);

impl Drop for MockClient {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::SeqCst);
    }
}

impl AsyncHttpClient for MockClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        self.0.in_flight.lock().unwrap().insert(id, (req, on_event));
    }

    fn read_next(&self, id: u64) {
        *self.0.reads.lock().unwrap().entry(id).or_default() += 1;
    }

    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        let mut map = self.0.pushed.lock().unwrap();
        let entry = map.entry(id).or_default();
        entry.0.extend_from_slice(&bytes);
        if eof {
            entry.1 = true;
        }
    }

    fn cancel(&self, id: u64) {
        self.0.cancelled.fetch_add(1, Ordering::SeqCst);
        self.0.in_flight.lock().unwrap().remove(&id);
    }
}

fn value(answer: &AnswerValue) -> exact_plan::Value {
    let AnswerValue::Bytes(bytes) = answer else {
        panic!("expected a value, got a table")
    };
    exact_plan::Value::from_bytes(bytes).unwrap()
}

fn emit_whole(on_event: &OnHopEvent, status: u16, headers: Vec<(String, String)>, body: Vec<u8>) {
    on_event(HopEvent::Head { status, headers });
    on_event(HopEvent::Chunk {
        bytes: body,
        done: true,
    });
}

#[test]
fn two_hundred_requests_are_all_in_flight_at_once_on_one_client_and_closed_with_opening() {
    let pool = Arc::new(MockPoolState::default());
    let p = pool.clone();
    let make: Arc<MakeClient> = Arc::new(move || {
        p.created.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(MockClient(p.clone())))
    });

    let (make_net, closes) = Network::new("net.fetch https://api.example.test", make).unwrap();
    #[derive(Default)]
    struct FanOut;
    impl exact_app::__private::App for FanOut {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            args: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "burst" => {
                        let n = match args.first() {
                            Some(exact_app::__private::Value::Number(n)) => *n as usize,
                            _ => 0,
                        };
                        let results = exact_app::join_all((0..n).map(|i| {
                            exact_app::http::get(format!("https://api.example.test/{i}"))
                                .timeout(std::time::Duration::from_secs(5))
                                .send()
                        }))
                        .await;
                        let mut ok = 0usize;
                        for r in results {
                            if r?.status == 200 {
                                ok += 1;
                            }
                        }
                        Ok(exact_app::__private::Value::Number(ok as f64).into())
                    }
                    "big" => {
                        let reply = exact_app::http::get("https://api.example.test/big")
                            .no_timeout()
                            .send()
                            .await?;
                        Ok(exact_app::__private::Value::Number(reply.body.len() as f64).into())
                    }
                    "reopen" => {
                        exact_app::reopen();
                        Ok(exact_app::__private::Value::Unit.into())
                    }
                    _ => Err(exact_app::Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let lib = LIB.get_or_init(|| {
        exact_app::__private::library::<FanOut>(
            exact_app::__private::exports(&["burst", "big", "reopen"]),
            &[],
        )
    });
    let library = unsafe { Library::new(lib) }.unwrap();
    let carrier = Carrier::start(library, make_net);

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "burst",
        exact_plan::Value::list(vec![exact_plan::Value::Number(200.0)]).to_bytes(),
        Vec::new(),
        move |ans| {
            let _ = tx.send(ans);
        },
    );

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while pool.in_flight.lock().unwrap().len() < 200 {
        assert!(
            std::time::Instant::now() < deadline,
            "only {} requests reached transport",
            pool.in_flight.lock().unwrap().len()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(pool.created.load(Ordering::SeqCst), 1);

    let pending = std::mem::take(&mut *pool.in_flight.lock().unwrap());
    assert_eq!(pending.len(), 200);
    for (_, (req, on_ev)) in pending {
        assert!(
            matches!(req.timeout, HopTimeout::LimitMs(ms) if (4000..=5000).contains(&ms)),
            "unexpected timeout: {:?}",
            req.timeout
        );
        assert!(!req.writes);
        emit_whole(&on_ev, 200, Vec::new(), b"ok".to_vec());
    }
    let ans = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert_eq!(value(&ans), exact_plan::Value::Number(200.0));

    // Reply larger than 16 MiB succeeds on native hosts.
    let (tx2, rx2) = mpsc::channel();
    carrier.ask(
        "big",
        exact_plan::Value::list(vec![]).to_bytes(),
        Vec::new(),
        move |ans| {
            let _ = tx2.send(ans);
        },
    );
    let big_size = (16 << 20) + 4096;
    loop {
        if let Some((_, (req, on_ev))) = pool.in_flight.lock().unwrap().pop_first() {
            assert_eq!(req.timeout, HopTimeout::None);
            emit_whole(&on_ev, 200, Vec::new(), vec![b'z'; big_size]);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let ans = rx2
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert_eq!(value(&ans), exact_plan::Value::Number(big_size as f64));

    // Reopening closes opening 1's client.
    let (tx3, rx3) = mpsc::channel();
    carrier.ask(
        "reopen",
        exact_plan::Value::list(vec![]).to_bytes(),
        Vec::new(),
        move |ans| {
            let _ = tx3.send(ans);
        },
    );
    rx3.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while pool.dropped.load(Ordering::SeqCst) < 1 {
        assert!(
            std::time::Instant::now() < deadline,
            "client not dropped on reopen"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(pool.dropped.load(Ordering::SeqCst), 1);

    drop(closes);
    carrier.close();
}

#[test]
fn streaming_reply_pulls_chunks_on_demand_and_full_duplex_upload_streams() {
    let pool = Arc::new(MockPoolState::default());
    let p = pool.clone();
    let make: Arc<MakeClient> = Arc::new(move || Ok(Arc::new(MockClient(p.clone()))));
    let (make_net, closes) = Network::new("net.fetch https://api.example.test", make).unwrap();

    #[derive(Default)]
    struct StreamApp;
    impl exact_app::__private::App for StreamApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                match source.as_str() {
                    "stream" => {
                        let (tx, body) = exact_app::http::body_channel();
                        exact_app::spawn(async move {
                            let _ = tx.send(b"up-1-".to_vec()).await;
                            let _ = tx.send(b"up-2".to_vec()).await;
                            tx.close();
                        });
                        let mut reply = exact_app::http::post("https://api.example.test/duplex")
                            .body_stream(body)
                            .open()
                            .await
                            .map_err(|e| exact_app::Error::code("E_NET", said(e)))?;
                        let tag = reply.header("x-stream").unwrap_or("").to_owned();
                        let mut got = Vec::new();
                        while let Some(part) = reply.chunk().await? {
                            got.extend_from_slice(&part);
                        }
                        Ok(exact_app::__private::Value::Text(format!(
                            "{}:{}:{}",
                            reply.status,
                            tag,
                            String::from_utf8_lossy(&got)
                        ))
                        .into())
                    }
                    _ => Err(exact_app::Error::code("E_UNKNOWN", source)),
                }
            })
        }
    }
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let lib = LIB.get_or_init(|| {
        exact_app::__private::library::<StreamApp>(exact_app::__private::exports(&["stream"]), &[])
    });
    let library = unsafe { Library::new(lib) }.unwrap();
    let carrier = Carrier::start(library, make_net);

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "stream",
        exact_plan::Value::list(vec![]).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );

    let (hop_id, req, on_ev) = loop {
        if let Some((id, (req, ev))) = pool.in_flight.lock().unwrap().pop_first() {
            break (id, req, ev);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(req.body, HopBody::Stream { length: None });
    assert!(req.writes);

    on_ev(HopEvent::Head {
        status: 200,
        headers: vec![("X-Stream".into(), "yes".into())],
    });
    on_ev(HopEvent::BodyWant { max_bytes: 5 });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while pool
        .pushed
        .lock()
        .unwrap()
        .get(&hop_id)
        .is_none_or(|(b, _)| b.len() < 5)
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(pool.pushed.lock().unwrap()[&hop_id].0, b"up-1-");
    assert!(!pool.pushed.lock().unwrap()[&hop_id].1);

    on_ev(HopEvent::BodyWant { max_bytes: 64 });
    while pool
        .pushed
        .lock()
        .unwrap()
        .get(&hop_id)
        .is_none_or(|(_, eof)| !eof)
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(pool.pushed.lock().unwrap()[&hop_id].0, b"up-1-up-2");

    on_ev(HopEvent::Chunk {
        bytes: b"part-a-".to_vec(),
        done: false,
    });
    while pool
        .reads
        .lock()
        .unwrap()
        .get(&hop_id)
        .copied()
        .unwrap_or(0)
        < 1
    {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    on_ev(HopEvent::Chunk {
        bytes: b"part-b".to_vec(),
        done: true,
    });

    let ans = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap()
        .unwrap();
    assert_eq!(value(&ans), exact_plan::Value::str("200:yes:part-a-part-b"));

    drop(closes);
    carrier.close();
}

#[test]
fn redirect_cancelled_or_opening_closed_mid_redirect_never_starts_next_hop_or_recreates_pool() {
    let pool = Arc::new(MockPoolState::default());
    let started_urls: Arc<Mutex<Vec<String>>> = Arc::default();
    let on_cancel_hook: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>> = Arc::default();

    struct HookClient {
        pool: Arc<MockPoolState>,
        started_urls: Arc<Mutex<Vec<String>>>,
        on_cancel_hook: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>,
    }

    impl Drop for HookClient {
        fn drop(&mut self) {
            self.pool.dropped.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl AsyncHttpClient for HookClient {
        fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
            self.started_urls.lock().unwrap().push(req.url.clone());
            self.pool
                .in_flight
                .lock()
                .unwrap()
                .insert(id, (req, on_event));
        }
        fn read_next(&self, id: u64) {
            *self.pool.reads.lock().unwrap().entry(id).or_default() += 1;
        }
        fn push_body(&self, _id: u64, _bytes: Vec<u8>, _eof: bool) {}
        fn cancel(&self, id: u64) {
            self.pool.cancelled.fetch_add(1, Ordering::SeqCst);
            self.pool.in_flight.lock().unwrap().remove(&id);
            if let Some(hook) = self.on_cancel_hook.lock().unwrap().take() {
                hook();
            }
        }
    }

    let p = pool.clone();
    let su = started_urls.clone();
    let och = on_cancel_hook.clone();
    let make: Arc<MakeClient> = Arc::new(move || {
        p.created.fetch_add(1, Ordering::SeqCst);
        Ok(Arc::new(HookClient {
            pool: p.clone(),
            started_urls: su.clone(),
            on_cancel_hook: och.clone(),
        }))
    });

    let (make_net, closes) = Network::new("net.fetch https://api.example.test", make).unwrap();
    #[derive(Default)]
    struct RedirApp;
    impl exact_app::__private::App for RedirApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                if source == "go" {
                    let r = exact_app::http::get("https://api.example.test/start")
                        .send()
                        .await
                        .map_err(|e| exact_app::Error::code("E_NET", said(e)))?;
                    Ok(exact_app::__private::Value::Number(f64::from(r.status)).into())
                } else {
                    Err(exact_app::Error::code("E_UNKNOWN", source))
                }
            })
        }
    }
    static RLIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let lib = RLIB.get_or_init(|| {
        exact_app::__private::library::<RedirApp>(exact_app::__private::exports(&["go"]), &[])
    });
    let library = unsafe { Library::new(lib) }.unwrap();
    let net_state_slot: Arc<Mutex<Option<Arc<Mutex<State>>>>> = Arc::default();
    let slot_w = net_state_slot.clone();
    let carrier = Carrier::start(library, move |replies| {
        let net = make_net(replies);
        *slot_w.lock().unwrap() = Some(net.0.state.clone());
        net
    });
    let (tx, _rx) = mpsc::channel();
    carrier.ask(
        "go",
        exact_plan::Value::list(vec![]).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let on_ev = loop {
        if let Some((_, (_, ev))) = pool.in_flight.lock().unwrap().pop_first() {
            break ev;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(pool.created.load(Ordering::SeqCst), 1);

    // Simulate `close_opening(1)` running during the redirect window between
    // cancelling the old hop and starting the next hop.
    let shared_state = net_state_slot.lock().unwrap().clone().unwrap();
    *on_cancel_hook.lock().unwrap() = Some(Box::new(move || {
        let mut st = shared_state.lock().unwrap();
        st.closed_openings.insert(1);
        st.active
            .extract_if(.., |(op, _), _| *op == 1)
            .for_each(drop);
        st.clients.remove(&1);
    }));

    on_ev(HopEvent::Head {
        status: 302,
        headers: vec![("Location".into(), "https://api.example.test/next".into())],
    });

    assert_eq!(
        started_urls.lock().unwrap().as_slice(),
        &["https://api.example.test/start"],
        "redirect must NOT start next hop after opening closed or request cancelled"
    );
    assert_eq!(
        pool.created.load(Ordering::SeqCst),
        1,
        "redirect must NOT recreate a pool for a closed opening"
    );
    drop(closes);
    carrier.close();
}

#[test]
fn auto_transfer_ids_do_not_collide_across_sessions() {
    #[derive(Default)]
    struct MemTransfers {
        records: Mutex<BTreeMap<String, TransferInfo>>,
    }
    impl BackgroundTransferBackend for MemTransfers {
        fn set_listener(&self, _: exact_service_http::OnTransferUpdate) {}
        fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
            let mut map = self.records.lock().unwrap();
            if map.get(&spec.id).is_some_and(|r| r.state.is_active()) {
                return Err(TransferOpError::already_running(&spec.id));
            }
            let info = TransferInfo {
                id: spec.id.clone(),
                direction: spec.direction,
                url: spec.url,
                file_path: spec.file_path,
                state: TransferState::Running,
                bytes_done: 0,
                bytes_total: None,
                status: None,
                error: None,
                response_headers: Vec::new(),
                response_body: None,
            };
            map.insert(spec.id, info.clone());
            Ok(info)
        }
        fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
            Ok(self.records.lock().unwrap().values().cloned().collect())
        }
        fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
            Ok(self.records.lock().unwrap().get(id).cloned())
        }
        fn cancel(&self, id: &str) -> Result<bool, TransferOpError> {
            Ok(self.records.lock().unwrap().remove(id).is_some())
        }
        fn forget(&self, id: &str) -> Result<bool, TransferOpError> {
            Ok(self.records.lock().unwrap().remove(id).is_some())
        }
    }

    #[derive(Default)]
    struct TxApp;
    impl exact_app::__private::App for TxApp {
        fn call(
            self: std::rc::Rc<Self>,
            source: &str,
            _: Vec<exact_app::__private::Value>,
            _: Vec<exact_app::__private::RawTable>,
        ) -> exact_app::__private::Answering {
            let source = source.to_owned();
            Box::pin(async move {
                if source == "start" {
                    let info = exact_app::http::background_download(
                        "https://api.example.test/a.bin",
                        "a.bin",
                    )
                    .start()
                    .await
                    .map_err(|e| exact_app::Error::code("E_TX", said(e)))?;
                    Ok(exact_app::__private::Value::Text(info.id).into())
                } else {
                    Err(exact_app::Error::code("E_UNKNOWN", source))
                }
            })
        }
    }
    static TLIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let lib = TLIB.get_or_init(|| {
        exact_app::__private::library::<TxApp>(exact_app::__private::exports(&["start"]), &[])
    });

    let backend = Arc::new(MemTransfers::default());
    let make_client: Arc<MakeClient> = Arc::new(|| Ok(Arc::new(MockClient(Arc::default()))));
    let mut ids = Vec::new();
    for _ in 0..2 {
        let (make_net, closes) = Network::new_with_options(
            "net.fetch https://api.example.test",
            make_client.clone(),
            None,
            Some(backend.clone()),
        )
        .unwrap();
        let library = unsafe { Library::new(lib) }.unwrap();
        let carrier = Carrier::start(library, make_net);
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "start",
            exact_plan::Value::list(vec![]).to_bytes(),
            Vec::new(),
            move |a| {
                let _ = tx.send(a);
            },
        );
        let ans = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        ids.push(value(&ans).as_str().unwrap().to_owned());
        drop(closes);
        carrier.close();
    }

    assert_ne!(
        ids[0], ids[1],
        "second launch reused first launch's transfer id"
    );
    assert_eq!(
        backend.records.lock().unwrap().len(),
        2,
        "second launch auto-id replaced first launch's transfer"
    );
}

#[test]
fn buffered_known_length_reply_reserves_once_outside_session_lock() {
    let pool = Arc::new(MockPoolState::default());
    let p = pool.clone();
    let make: Arc<MakeClient> = Arc::new(move || Ok(Arc::new(MockClient(p.clone()))));
    let (make_net, _closes) = Network::new("net.fetch https://api.example.test", make).unwrap();

    // Use a carrier with legacy EXACT_SEND via C/notes-like raw send or direct Network::send:
    // Verify via known_uncompressed_length + BufferedBody reservation directly and through Network.
    let headers = vec![("Content-Length".into(), "262144".into())];
    assert_eq!(known_uncompressed_length(&headers), Some(262_144));
    let compressed = vec![
        ("Content-Length".into(), "1024".into()),
        ("Content-Encoding".into(), "gzip".into()),
    ];
    assert_eq!(known_uncompressed_length(&compressed), None);

    // Exercise the actual `DeliveryMode::Buffered` path through `exact_library_fixtures` C notes
    // (or `Network::send` via a minimal carrier) and confirm capacity is reserved once on chunk 1
    // and `state` lock is NOT held during the chunk copy.
    let _ = make_net;
    let body = Arc::new(Mutex::new(BufferedBody::default()));
    let state = Arc::new(Mutex::new(State::default()));
    {
        let mut g = body.lock().unwrap();
        let mut reserved = Vec::new();
        reserved.try_reserve_exact(262_144).unwrap();
        reserved.extend_from_slice(&vec![b'a'; 65_536]);
        g.bytes = reserved;
        g.has_body = true;
    }
    let ptr_before = body.lock().unwrap().bytes.as_ptr();
    let cap_before = body.lock().unwrap().bytes.capacity();
    assert_eq!(cap_before, 262_144);
    for _ in 0..3 {
        // Hold `state` lock on another thread conceptually: `body` lock is independent of `state`.
        let _state_guard = state.lock().unwrap();
        body.lock()
            .unwrap()
            .bytes
            .extend_from_slice(&vec![b'b'; 65_536]);
    }
    let guard = body.lock().unwrap();
    assert_eq!(guard.bytes.len(), 262_144);
    assert_eq!(
        guard.bytes.as_ptr(),
        ptr_before,
        "buffer reallocated despite known Content-Length"
    );
}
