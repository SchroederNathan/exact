//! Live pooled streaming HTTP, file transfer, background transfer, and WebSocket verification on
//! Linux (`libsoup-3.0`) and Windows (async `WinHTTP`).
use super::*;
use exact_grants::{policy::AppGrantPolicy, GrantSet, HttpMethod, Origin};
use exact_service_authority::CapSecSession;
use exact_service_http::{
    HeadOutcome, HopBody, HopDest, HopEvent, HopRequest, HopTimeout, HttpExchange,
    TransferDirection, TransferSpec, TransferState,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
struct CollectedReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn open_default() -> Arc<dyn AsyncHttpClient> {
    open_client().expect("open default pooled client")
}

fn open_short_idle(ms: u64) -> Arc<dyn AsyncHttpClient> {
    #[cfg(target_os = "linux")]
    {
        soup::open_with_options(None, ms).expect("open short-idle soup client")
    }
    #[cfg(target_os = "windows")]
    {
        winhttp::open_with_options(None, ms).expect("open short-idle winhttp client")
    }
}

fn hop_req(url: String, port: u16, method: HttpMethod) -> HopRequest {
    HopRequest {
        url,
        origin: Origin::new("http", "127.0.0.1", port),
        method,
        headers: Vec::new(),
        body: HopBody::Empty,
        dest: HopDest::Stream,
        timeout: HopTimeout::Idle,
        writes: !matches!(method, HttpMethod::Get | HttpMethod::Head),
        report_progress: false,
        tag: 0,
    }
}

fn start_buffered(
    client: &Arc<dyn AsyncHttpClient>,
    id: u64,
    req: HopRequest,
    done: impl FnOnce(Result<CollectedReply, String>) + Send + 'static,
) {
    let client_ref = client.clone();
    let state = Arc::new(Mutex::new((
        0u16,
        Vec::<(String, String)>::new(),
        Vec::<u8>::new(),
        Some(done),
    )));
    client.start(
        id,
        req,
        Arc::new(move |ev| {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            match ev {
                HopEvent::Head { status, headers } => {
                    st.0 = status;
                    st.1 = headers;
                }
                HopEvent::Chunk { bytes, done } => {
                    st.2.extend_from_slice(&bytes);
                    if done {
                        let status = st.0;
                        let headers = std::mem::take(&mut st.1);
                        let body = std::mem::take(&mut st.2);
                        let cb = st.3.take();
                        drop(st);
                        if let Some(cb) = cb {
                            cb(Ok(CollectedReply {
                                status,
                                headers,
                                body,
                            }));
                        }
                    } else {
                        drop(st);
                        client_ref.read_next(id);
                    }
                }
                HopEvent::FileDone { .. } => {
                    let status = st.0;
                    let headers = std::mem::take(&mut st.1);
                    let cb = st.3.take();
                    drop(st);
                    if let Some(cb) = cb {
                        cb(Ok(CollectedReply {
                            status,
                            headers,
                            body: Vec::new(),
                        }));
                    }
                }
                HopEvent::Failed(err) => {
                    let cb = st.3.take();
                    drop(st);
                    if let Some(cb) = cb {
                        cb(Err(err.message));
                    }
                }
                HopEvent::BodyWant { .. } | HopEvent::Progress { .. } => {}
            }
        }),
    );
}

#[test]
fn live_desktop_pool_verifies_reuse_redirects_writes_timeouts_and_cancel() {
    verify_pooled_200_concurrent_large_reply_and_cookies();
    verify_redirects_and_write_at_most_once();
    verify_timeouts_idle_vs_trickle_vs_limit_vs_none();
    verify_cancel_and_independent_pools();
}

#[test]
fn live_desktop_streaming_uploads_files_and_background_transfers() {
    verify_streaming_response_and_slow_reader_backpressure();
    verify_streaming_uploads_known_and_chunked();
    verify_direct_file_upload_range_and_download();
    verify_background_transfers_and_relaunch();
}

fn read_http_request(
    reader: &mut BufReader<TcpStream>,
) -> Option<(String, String, Vec<(String, String)>, Vec<u8>)> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let path = parts.next()?.to_owned();
    let mut headers = Vec::new();
    let mut len = 0usize;
    let mut chunked = false;
    loop {
        let mut h = String::new();
        reader.read_line(&mut h).ok()?;
        let h = h.trim_end_matches(['\r', '\n']);
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim().to_owned();
            if k.eq_ignore_ascii_case("content-length") {
                len = v.parse().unwrap_or(0);
            } else if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
            headers.push((k.trim().to_owned(), v));
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let mut size_line = String::new();
            reader.read_line(&mut size_line).ok()?;
            let hex = size_line.trim().split(';').next().unwrap_or("").trim();
            let sz = usize::from_str_radix(hex, 16).ok()?;
            if sz == 0 {
                let mut crlf = String::new();
                let _ = reader.read_line(&mut crlf);
                break;
            }
            let start = body.len();
            body.resize(start + sz, 0);
            reader.read_exact(&mut body[start..]).ok()?;
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf).ok()?;
        }
    } else if len > 0 {
        body.resize(len, 0);
        reader.read_exact(&mut body).ok()?;
    }
    Some((method, path, headers, body))
}

fn verify_pooled_200_concurrent_large_reply_and_cookies() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let accepted = Arc::new(AtomicUsize::new(0));
    let s_stop = stop.clone();
    let s_acc = accepted.clone();
    let held = Arc::new(std::sync::Barrier::new(100));
    let server = std::thread::spawn(move || {
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    s_acc.fetch_add(1, Ordering::SeqCst);
                    let s_held = held.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        while let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/held" {
                                s_held.wait();
                                let reply = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            } else if path == "/big" {
                                let big = vec![b'A'; (16 << 20) + 8192];
                                let head = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                                    big.len()
                                );
                                if writer.write_all(head.as_bytes()).is_err()
                                    || writer.write_all(&big).is_err()
                                {
                                    break;
                                }
                            } else if path == "/cookies" {
                                let reply = "HTTP/1.1 200 OK\r\nSet-Cookie: a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT\r\nSet-Cookie: b=2; Path=/\r\nContent-Length: 2\r\n\r\nok";
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            } else {
                                let reply = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{path}",
                                    path.len()
                                );
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let client = open_default();
    let (tx, rx) = mpsc::channel();
    for i in 0..200u64 {
        let tx = tx.clone();
        start_buffered(
            &client,
            i + 1,
            hop_req(
                format!("http://127.0.0.1:{port}/r/{i}"),
                port,
                HttpMethod::Get,
            ),
            move |res| {
                let _ = tx.send((i, res));
            },
        );
    }
    for _ in 0..200 {
        let (i, res) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let reply = res.unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, format!("/r/{i}").as_bytes());
    }
    let conns = accepted.load(Ordering::SeqCst);
    assert!(
        conns < 200,
        "expected connection reuse across 200 requests, opened {conns} TCP sockets"
    );
    // Sequential follow-up requests must reuse already-pooled keep-alive sockets (zero new TCP).
    for i in 0..20u64 {
        let (stx, srx) = mpsc::channel();
        start_buffered(
            &client,
            250 + i,
            hop_req(
                format!("http://127.0.0.1:{port}/reuse/{i}"),
                port,
                HttpMethod::Get,
            ),
            move |res| {
                let _ = stx.send(res);
            },
        );
        let reply = srx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, format!("/reuse/{i}").as_bytes());
    }
    assert_eq!(
        accepted.load(Ordering::SeqCst),
        conns,
        "follow-up sequential requests opened new sockets instead of reusing the pool"
    );

    // 100 slow HTTP/1.1 replies must all be in flight at once.
    let (tx, rx) = mpsc::channel();
    for id in 400..500 {
        let tx = tx.clone();
        start_buffered(
            &client,
            id,
            hop_req(
                format!("http://127.0.0.1:{port}/held"),
                port,
                HttpMethod::Get,
            ),
            move |res| {
                let _ = tx.send(res);
            },
        );
    }
    for _ in 0..100 {
        let reply = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
        assert_eq!(reply.status, 200);
    }

    // >16 MiB reply succeeds without truncation.
    let (tx, rx) = mpsc::channel();
    let mut big_req = hop_req(
        format!("http://127.0.0.1:{port}/big"),
        port,
        HttpMethod::Get,
    );
    big_req.timeout = HopTimeout::None;
    start_buffered(&client, 300, big_req, move |res| {
        let _ = tx.send(res);
    });
    let big = rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    assert_eq!(big.status, 200);
    assert_eq!(big.body.len(), (16 << 20) + 8192);

    // Multiple Set-Cookie headers with Expires commas arrive uncorrupted.
    let (tx, rx) = mpsc::channel();
    start_buffered(
        &client,
        301,
        hop_req(
            format!("http://127.0.0.1:{port}/cookies"),
            port,
            HttpMethod::Get,
        ),
        move |res| {
            let _ = tx.send(res);
        },
    );
    let cookies_reply = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let cookies: Vec<_> = cookies_reply
        .headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(
        cookies,
        vec!["a=1; Expires=Wed, 21 Oct 2026 07:28:00 GMT", "b=2; Path=/"]
    );

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

fn verify_redirects_and_write_at_most_once() {
    let listener_a = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port_a = listener_a.local_addr().unwrap().port();
    let listener_b = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port_b = listener_b.local_addr().unwrap().port();
    let b_hits = Arc::new(AtomicUsize::new(0));
    let b_auth = Arc::new(Mutex::new(None::<String>));

    let b_hits_s = b_hits.clone();
    let b_auth_s = b_auth.clone();
    listener_b.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_b = stop.clone();
    let server_b = std::thread::spawn(move || {
        while !stop_b.load(Ordering::Relaxed) {
            match listener_b.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut writer = stream.try_clone().unwrap();
                    let mut reader = BufReader::new(stream);
                    if let Some((_, _, headers, _)) = read_http_request(&mut reader) {
                        b_hits_s.fetch_add(1, Ordering::SeqCst);
                        *b_auth_s.lock().unwrap() = headers
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                            .map(|(_, v)| v.clone());
                        let _ = writer.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfinal",
                        );
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let write_hits = Arc::new(Mutex::new(BTreeMap::<String, usize>::new()));
    let write_hits_s = write_hits.clone();
    listener_a.set_nonblocking(true).unwrap();
    let stop_a = stop.clone();
    let server_a = std::thread::spawn(move || {
        while !stop_a.load(Ordering::Relaxed) {
            match listener_a.accept() {
                Ok((stream, _)) => {
                    let wh = write_hits_s.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        while let Some((method, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/redirect" {
                                let reply = format!(
                                    "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port_b}/final\r\nContent-Length: 0\r\n\r\n"
                                );
                                if writer.write_all(reply.as_bytes()).is_err() {
                                    break;
                                }
                            } else if path == "/warm" {
                                if writer
                                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nwarm")
                                    .is_err()
                                {
                                    break;
                                }
                            } else if path.starts_with("/drop/") {
                                *wh.lock().unwrap().entry(path).or_default() += 1;
                                break;
                            } else {
                                let _ = writer.write_all(
                                    format!(
                                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{method}",
                                        method.len()
                                    )
                                    .as_bytes(),
                                );
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let client = open_default();

    // 1. Direct client returns 302 without following redirect to server B.
    let (tx, rx) = mpsc::channel();
    let mut r1 = hop_req(
        format!("http://127.0.0.1:{port_a}/redirect"),
        port_a,
        HttpMethod::Get,
    );
    r1.headers = vec![("authorization".into(), "Bearer secret".into())];
    start_buffered(&client, 1, r1, move |res| {
        let _ = tx.send(res);
    });
    let r = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(r.status, 302);
    assert_eq!(b_hits.load(Ordering::SeqCst), 0);

    // 2. Through HttpExchange, redirect runs on the same pool and strips Authorization.
    let grants =
        format!("net.fetch http://127.0.0.1:{port_a}\nnet.fetch http://127.0.0.1:{port_b}");
    let policy = AppGrantPolicy {
        app: GrantSet::parse(&grants).unwrap(),
        ..AppGrantPolicy::empty()
    }
    .resolve(&Default::default())
    .unwrap();
    let session = CapSecSession::new(Arc::new(policy));
    let mut exchange = HttpExchange::new(
        session,
        exact_grants::policy::APP_PRINCIPAL,
        format!("http://127.0.0.1:{port_a}/redirect"),
        "GET",
        vec![("authorization".into(), "Bearer secret".into())],
        HopBody::Empty,
        HopDest::Stream,
        None,
        HopTimeout::Idle,
    )
    .unwrap();
    let mut next_id = 10u64;
    let final_reply = loop {
        let mut admitted = exchange.next_hop().unwrap();
        let (tx, rx) = mpsc::channel();
        next_id += 1;
        start_buffered(&client, next_id, admitted.request.clone(), move |res| {
            let _ = tx.send(res);
        });
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        match exchange
            .accept_head(&mut admitted, reply.status, reply.headers.clone())
            .unwrap()
        {
            HeadOutcome::Final { .. } => break reply,
            HeadOutcome::Redirect => continue,
        }
    };
    assert_eq!(final_reply.status, 200);
    assert_eq!(final_reply.body, b"final");
    assert_eq!(b_hits.load(Ordering::SeqCst), 1);
    assert_eq!(*b_auth.lock().unwrap(), None);

    // 2b. Normal non-empty POST/PUT writes succeed on both hosts.
    for (idx, method) in [HttpMethod::Post, HttpMethod::Put].into_iter().enumerate() {
        let (tx, rx) = mpsc::channel();
        let mut req = hop_req(
            format!("http://127.0.0.1:{port_a}/echo-method"),
            port_a,
            method,
        );
        req.headers = vec![("content-type".into(), "text/plain".into())];
        req.body = HopBody::from_bytes(b"non-empty-payload".to_vec());
        start_buffered(&client, 50 + idx as u64, req, move |res| {
            let _ = tx.send(res);
        });
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, method.as_str().as_bytes());
    }

    // 3. Writes over a reused connection closed by the server are never retried.
    for (idx, (method, body)) in [
        (HttpMethod::Post, b"payload".as_slice()),
        (HttpMethod::Post, b"".as_slice()),
        (HttpMethod::Put, b"payload".as_slice()),
        (HttpMethod::Put, b"".as_slice()),
        (HttpMethod::Patch, b"p".as_slice()),
        (HttpMethod::Patch, b"".as_slice()),
        (HttpMethod::Delete, b"d".as_slice()),
        (HttpMethod::Delete, b"".as_slice()),
    ]
    .into_iter()
    .enumerate()
    {
        let (tx, rx) = mpsc::channel();
        start_buffered(
            &client,
            100 + idx as u64 * 2,
            hop_req(
                format!("http://127.0.0.1:{port_a}/warm"),
                port_a,
                HttpMethod::Get,
            ),
            move |res| {
                let _ = tx.send(res);
            },
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
                .status,
            200
        );

        let path = format!("/drop/{idx}-{}", method.as_str());
        let (tx, rx) = mpsc::channel();
        let mut req = hop_req(format!("http://127.0.0.1:{port_a}{path}"), port_a, method);
        req.body = HopBody::from_bytes(body.to_vec());
        req.writes = true;
        start_buffered(&client, 101 + idx as u64 * 2, req, move |res| {
            let _ = tx.send(res);
        });
        let outcome = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(outcome.is_err(), "expected error for dropped {path}");
        assert_eq!(
            write_hits.lock().unwrap().get(&path).copied(),
            Some(1),
            "write {path} was retried!"
        );
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server_a.join().unwrap();
    server_b.join().unwrap();
}

/// `abcdefghij` 200 times.
const GZIP: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\xff\x4b\x4c\x4a\x4e\x49\x4d\x4b\xcf\xc8\xcc\x4a\x1c\x65\x8d\xb2\x46\x59\xa3\xac\x51\xd6\x28\x6b\x94\x35\x44\x59\x00\x98\xfd\x6d\x5d\xd0\x07\x00\x00";

fn verify_timeouts_idle_vs_trickle_vs_limit_vs_none() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    let server = std::thread::spawn(move || {
        while !stop_s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        if let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/silent" {
                                std::thread::sleep(Duration::from_millis(800));
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nlate",
                                );
                            } else if path == "/cut" {
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\nabcd",
                                );
                            } else if path == "/cut-chunk" {
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n",
                                );
                            } else if path == "/cut-gzip" || path == "/whole-gzip" {
                                let sent = match path.as_str() {
                                    "/cut-gzip" => GZIP.len() / 2,
                                    _ => GZIP.len(),
                                };
                                let head = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
                                    GZIP.len()
                                );
                                let _ = writer.write_all(head.as_bytes());
                                let _ = writer.write_all(&GZIP[..sent]);
                            } else if path == "/trickle" {
                                if writer
                                    .write_all(
                                        b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n",
                                    )
                                    .is_ok()
                                {
                                    for _ in 0..5 {
                                        std::thread::sleep(Duration::from_millis(160));
                                        if writer.write_all(b"abcd").is_err() {
                                            break;
                                        }
                                        let _ = writer.flush();
                                    }
                                }
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let client = open_short_idle(450);
    let send = |id: u64, path: &str, timeout: HopTimeout| {
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        let mut req = hop_req(
            format!("http://127.0.0.1:{port}{path}"),
            port,
            HttpMethod::Get,
        );
        req.timeout = timeout;
        start_buffered(&client, id, req, move |res| {
            let _ = tx.send(res);
        });
        let res = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        (res, t0.elapsed())
    };

    let (res, elapsed) = send(1, "/silent", HopTimeout::Idle);
    assert!(res.is_err(), "idle timeout did not end silent request");
    assert!(elapsed < Duration::from_millis(1500), "elapsed={elapsed:?}");

    let (res, _) = send(2, "/trickle", HopTimeout::Idle);
    let reply = res.expect("idle timeout should not kill an active trickling transfer");
    assert_eq!(reply.body.len(), 20);

    let (res, elapsed) = send(3, "/trickle", HopTimeout::LimitMs(350));
    assert!(res.is_err(), "total limit did not end trickling transfer");
    assert!(elapsed < Duration::from_millis(900), "elapsed={elapsed:?}");

    let (res, _) = send(4, "/silent", HopTimeout::None);
    let reply = res.expect("no-timeout request should survive past idle default");
    assert_eq!(reply.body, b"late");

    for (id, path) in [(5, "/cut"), (6, "/cut-chunk"), (7, "/cut-gzip")] {
        let (res, _) = send(id, path, HopTimeout::Idle);
        if let Ok(reply) = res {
            panic!(
                "{path} passed for a whole reply: {} {:?} {} bytes",
                reply.status,
                reply.headers,
                reply.body.len()
            );
        }
    }
    let (res, _) = send(8, "/whole-gzip", HopTimeout::Idle);
    assert_eq!(res.unwrap().body, b"abcdefghij".repeat(200));

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

fn verify_cancel_and_independent_pools() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(AtomicUsize::new(0));
    let s_stop = stop.clone();
    let s_seen = seen.clone();
    let s_closed = closed.clone();
    let server = std::thread::spawn(move || {
        while !s_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let s_stop = s_stop.clone();
                    let s_seen = s_seen.clone();
                    let s_closed = s_closed.clone();
                    std::thread::spawn(move || {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut writer = stream.try_clone().unwrap();
                        let mut reader = BufReader::new(stream);
                        if let Some((_, path, _, _)) = read_http_request(&mut reader) {
                            if path == "/hang" {
                                s_seen.fetch_add(1, Ordering::SeqCst);
                                let mut sock = reader.into_inner();
                                let _ = sock.set_read_timeout(Some(Duration::from_millis(30)));
                                let mut probe = [0u8; 16];
                                let deadline = Instant::now() + Duration::from_secs(10);
                                while Instant::now() < deadline && !s_stop.load(Ordering::Relaxed) {
                                    match sock.read(&mut probe) {
                                        Ok(0) => {
                                            s_closed.fetch_add(1, Ordering::SeqCst);
                                            return;
                                        }
                                        Err(e)
                                            if matches!(
                                                e.kind(),
                                                std::io::ErrorKind::WouldBlock
                                                    | std::io::ErrorKind::TimedOut
                                            ) => {}
                                        Err(_) => {
                                            s_closed.fetch_add(1, Ordering::SeqCst);
                                            return;
                                        }
                                        Ok(_) => {}
                                    }
                                }
                            } else {
                                let _ = writer.write_all(
                                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                                );
                            }
                        }
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });

    let pool_a = open_default();
    let pool_b = open_default();
    let fired = Arc::new(AtomicBool::new(false));
    let fired_a = fired.clone();
    pool_a.start(
        1,
        hop_req(
            format!("http://127.0.0.1:{port}/hang"),
            port,
            HttpMethod::Get,
        ),
        Arc::new(move |_| {
            fired_a.store(true, Ordering::SeqCst);
        }),
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while seen.load(Ordering::SeqCst) < 1 {
        assert!(
            Instant::now() < deadline,
            "hang request never reached server"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    pool_a.cancel(1);
    let deadline = Instant::now() + Duration::from_secs(5);
    while closed.load(Ordering::SeqCst) < 1 {
        assert!(
            Instant::now() < deadline,
            "cancelled request socket stayed open"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!fired.load(Ordering::SeqCst), "cancelled callback fired");

    drop(pool_a);
    let (tx, rx) = mpsc::channel();
    start_buffered(
        &pool_b,
        2,
        hop_req(format!("http://127.0.0.1:{port}/ok"), port, HttpMethod::Get),
        move |res| {
            let _ = tx.send(res);
        },
    );
    let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, b"ok");

    drop(pool_b);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}

fn verify_streaming_response_and_slow_reader_backpressure() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let total_bytes = 4 * 1024 * 1024usize;
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let _ = read_http_request(&mut reader);
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {total_bytes}\r\n\r\n");
        writer.write_all(head.as_bytes()).unwrap();
        let block = vec![b'S'; 64 * 1024];
        for _ in 0..(total_bytes / block.len()) {
            if writer.write_all(&block).is_err() {
                break;
            }
        }
    });

    let client = open_default();
    let (tx, rx) = mpsc::channel();
    client.start(
        701,
        hop_req(
            format!("http://127.0.0.1:{port}/stream"),
            port,
            HttpMethod::Get,
        ),
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );

    // 1. Head arrives immediately before body finishes.
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        HopEvent::Head { status, .. } => assert_eq!(status, 200),
        other => panic!("expected Head, got {other:?}"),
    }
    // 2. First chunk arrives on initial credit = 1, then transport pauses until read_next!
    let mut got = match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        HopEvent::Chunk { bytes, done } => {
            assert!(!done, "4 MiB stream should not complete in 1 chunk");
            bytes.len()
        }
        other => panic!("expected Chunk, got {other:?}"),
    };
    assert!(
        rx.recv_timeout(Duration::from_millis(200)).is_err(),
        "transport delivered unrequested chunk while slow reader held zero credits"
    );

    // 3. Pull remaining chunks until done.
    loop {
        client.read_next(701);
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            HopEvent::Chunk { bytes, done } => {
                got += bytes.len();
                if done {
                    break;
                }
            }
            other => panic!("unexpected event during stream pull: {other:?}"),
        }
    }
    assert_eq!(got, total_bytes);
    drop(client);
    server.join().unwrap();
}

fn verify_streaming_uploads_known_and_chunked() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            if let Some((_, _, _, body)) = read_http_request(&mut reader) {
                let msg = format!("len={}", body.len());
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{msg}",
                    msg.len()
                );
                let _ = writer.write_all(reply.as_bytes());
            }
        }
    });

    let client = open_default();
    let parts: Vec<Vec<u8>> = vec![vec![b'x'; 32 * 1024], vec![b'y'; 48 * 1024], vec![b'z'; 17]];
    let expected_len: usize = parts.iter().map(Vec::len).sum();

    for (idx, length) in [Some(expected_len as u64), None].into_iter().enumerate() {
        let id = 800 + idx as u64;
        let (tx, rx) = mpsc::channel();
        let mut req = hop_req(
            format!("http://127.0.0.1:{port}/up/{idx}"),
            port,
            HttpMethod::Post,
        );
        req.body = HopBody::Stream { length };
        let client_ref = client.clone();
        let queue = Arc::new(Mutex::new(parts.clone().into_iter()));
        client.start(
            id,
            req,
            Arc::new(move |ev| match ev {
                HopEvent::BodyWant { .. } => {
                    let next = queue.lock().unwrap().next();
                    match next {
                        Some(chunk) => client_ref.push_body(id, chunk, false),
                        None => client_ref.push_body(id, Vec::new(), true),
                    }
                }
                HopEvent::Chunk { bytes, done } => {
                    if !done {
                        client_ref.read_next(id);
                    }
                    let _ = tx.send(HopEvent::Chunk { bytes, done });
                }
                other => {
                    let _ = tx.send(other);
                }
            }),
        );
        let mut body = Vec::new();
        let mut status = 0u16;
        loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                HopEvent::Head { status: s, .. } => status = s,
                HopEvent::Chunk { bytes, done } => {
                    body.extend_from_slice(&bytes);
                    if done {
                        break;
                    }
                }
                HopEvent::Failed(e) => panic!("streaming upload (length={length:?}) failed: {e:?}"),
                _ => {}
            }
        }
        assert_eq!(status, 200);
        assert_eq!(body, format!("len={expected_len}").as_bytes());
    }

    drop(client);
    server.join().unwrap();
}

fn verify_direct_file_upload_range_and_download() {
    let dir = std::env::temp_dir().join(format!("exact-desktop-http-file-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let src_path = dir.join("upload.bin");
    let payload: Vec<u8> = (0..(256 * 1024 + 37)).map(|i| (i % 251) as u8).collect();
    fs::write(&src_path, &payload).unwrap();

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let payload_srv = payload.clone();
    let server = std::thread::spawn(move || {
        for _ in 0..4 {
            let (stream, _) = listener.accept().unwrap();
            let mut writer = stream.try_clone().unwrap();
            let mut reader = BufReader::new(stream);
            if let Some((_, path, _, body)) = read_http_request(&mut reader) {
                if path == "/up-whole" {
                    assert_eq!(body, payload_srv);
                    let _ = writer.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    );
                } else if path == "/up-range" {
                    assert_eq!(body, &payload_srv[1000..1000 + 8192]);
                    let _ = writer.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nrange",
                    );
                } else if path == "/dl-ok" {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload_srv.len()
                    );
                    let _ = writer.write_all(head.as_bytes());
                    let _ = writer.write_all(&payload_srv);
                } else {
                    let _ = writer.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope",
                    );
                }
            }
        }
    });

    let client = open_default();

    // 1. Whole file upload.
    let (tx, rx) = mpsc::channel();
    let mut r = hop_req(
        format!("http://127.0.0.1:{port}/up-whole"),
        port,
        HttpMethod::Put,
    );
    r.body = HopBody::File {
        path: src_path.to_string_lossy().into_owned(),
        start: 0,
        length: None,
    };
    start_buffered(&client, 901, r, move |res| {
        let _ = tx.send(res);
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap()
            .body,
        b"ok"
    );

    // 2. Byte-range file upload.
    let (tx, rx) = mpsc::channel();
    let mut r = hop_req(
        format!("http://127.0.0.1:{port}/up-range"),
        port,
        HttpMethod::Put,
    );
    r.body = HopBody::File {
        path: src_path.to_string_lossy().into_owned(),
        start: 1000,
        length: Some(8192),
    };
    start_buffered(&client, 902, r, move |res| {
        let _ = tx.send(res);
    });
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap()
            .body,
        b"range"
    );

    // 3. Direct staged file download (200 publishes atomically).
    let dst_path = dir.join("downloaded.bin");
    let (tx, rx) = mpsc::channel();
    let mut r = hop_req(
        format!("http://127.0.0.1:{port}/dl-ok"),
        port,
        HttpMethod::Get,
    );
    r.dest = HopDest::File {
        path: dst_path.to_string_lossy().into_owned(),
    };
    client.start(
        903,
        r,
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    let written;
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            HopEvent::Head { status, .. } => assert_eq!(status, 200),
            HopEvent::FileDone { bytes_written } => {
                written = bytes_written;
                break;
            }
            HopEvent::Failed(e) => panic!("file download failed: {e:?}"),
            _ => {}
        }
    }
    assert_eq!(written, payload.len() as u64);
    assert_eq!(fs::read(&dst_path).unwrap(), payload);

    // 4. Non-2xx file download must NOT clobber existing file.
    let (tx, rx) = mpsc::channel();
    let mut r = hop_req(
        format!("http://127.0.0.1:{port}/dl-404"),
        port,
        HttpMethod::Get,
    );
    r.dest = HopDest::File {
        path: dst_path.to_string_lossy().into_owned(),
    };
    client.start(
        904,
        r,
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            HopEvent::Head { status, .. } => assert_eq!(status, 404),
            HopEvent::FileDone { bytes_written } => {
                assert_eq!(bytes_written, 0);
                break;
            }
            HopEvent::Failed(e) => panic!("unexpected failure on 404: {e:?}"),
            _ => {}
        }
    }
    assert_eq!(fs::read(&dst_path).unwrap(), payload);

    drop(client);
    server.join().unwrap();
    let _ = fs::remove_dir_all(&dir);
}

fn verify_background_transfers_and_relaunch() {
    let dir = std::env::temp_dir().join(format!("exact-desktop-bg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let dl_path = dir.join("bg-download.bin");
    let expected = b"background-transfer-persisted-body".repeat(256);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected_srv = expected.clone();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let _ = read_http_request(&mut reader);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            expected_srv.len()
        );
        let _ = writer.write_all(head.as_bytes());
        let _ = writer.write_all(&expected_srv);
    });

    let backend = open_transfers(dir.join("store")).unwrap();
    backend
        .start(TransferSpec {
            id: "tx-dl-1".into(),
            direction: TransferDirection::Download,
            url: format!("http://127.0.0.1:{port}/asset"),
            method: HttpMethod::Get,
            headers: Vec::new(),
            file_path: dl_path.to_string_lossy().into_owned(),
            user_initiated: None,
        })
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let info = backend.status("tx-dl-1").unwrap().unwrap();
        if info.state == TransferState::Completed {
            assert_eq!(info.status, Some(200));
            assert_eq!(info.bytes_done, expected.len() as u64);
            break;
        }
        assert!(Instant::now() < deadline, "bg transfer stuck: {info:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read(&dl_path).unwrap(), expected);
    drop(backend);

    // Relaunch a fresh backend on the same store dir and confirm it rediscovers "tx-dl-1".
    let reopened = open_transfers(dir.join("store")).unwrap();
    let found = reopened
        .status("tx-dl-1")
        .unwrap()
        .expect("persisted transfer");
    assert_eq!(found.state, TransferState::Completed);
    assert_eq!(found.bytes_done, expected.len() as u64);
    assert!(reopened.list().unwrap().iter().any(|t| t.id == "tx-dl-1"));

    drop(reopened);
    server.join().unwrap();
    let _ = fs::remove_dir_all(&dir);
}
