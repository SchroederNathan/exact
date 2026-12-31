//! Local HTTPS (TLS 1.3) and WSS benchmarks comparing Exact's pooled desktop clients (`SoupClient`
//! on Linux, `WinHttpClient` on Windows, `DesktopWsClient` on desktop) against direct `ureq`
//! (LLP 1279 step 5b).
//!
//! Run in release mode:
//!   cargo test --offline --release -p exact-linux --features app-code-http,http-tls --lib \
//!     library_http::bench -- --ignored --nocapture

use super::ws;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use exact_grants::{HttpMethod, Origin};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use exact_service_http::{AsyncHttpClient, HopBody, HopDest, HopEvent, HopRequest, HopTimeout};
use exact_service_sockets::{
    AsyncWebSocketClient, SocketOpenRequest, WsEvent, WsFrame, WsMessageKind,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::sync::Mutex;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const CA_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-ca.der");
const LEAF_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-leaf.der");
const LEAF_KEY_DER: &[u8] = include_bytes!("../../tests/fixtures/tls/local-leaf-key.der");

const ONE_GIB: usize = 1024 * 1024 * 1024;
const CHUNK_BYTES: usize = 256 * 1024;
const WS_COUNT: usize = 10_000;
const OPEN_SOCKETS: usize = 100;

fn peak_rss_mib() -> f64 {
    #[cfg(unix)]
    unsafe {
        #[repr(C)]
        struct Timeval {
            tv_sec: isize,
            tv_usec: isize,
        }
        #[repr(C)]
        struct Rusage {
            ru_utime: Timeval,
            ru_stime: Timeval,
            ru_maxrss: isize,
            rest: [isize; 13],
        }
        unsafe extern "C" {
            fn getrusage(who: i32, usage: *mut Rusage) -> i32;
        }
        let mut ru: Rusage = std::mem::zeroed();
        if getrusage(0, &mut ru) == 0 {
            #[cfg(target_os = "macos")]
            return ru.ru_maxrss as f64 / (1024.0 * 1024.0);
            #[cfg(not(target_os = "macos"))]
            return ru.ru_maxrss as f64 / 1024.0;
        }
    }
    #[cfg(windows)]
    unsafe {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(
                process: *mut std::ffi::c_void,
                ppsmemcounters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        let mut pmc: ProcessMemoryCounters = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            return pmc.peak_working_set_size as f64 / (1024.0 * 1024.0);
        }
    }
    0.0
}

struct TlsBenchServer {
    port: u16,
    accepted: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for TlsBenchServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn start_tls_server() -> TlsBenchServer {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let certs = vec![
        CertificateDer::from(LEAF_DER.to_vec()),
        CertificateDer::from(CA_DER.to_vec()),
    ];
    let key = PrivateKeyDer::try_from(LEAF_KEY_DER.to_vec()).expect("valid leaf key DER");
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .expect("valid leaf cert");
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let tls_cfg = Arc::new(cfg);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind tls bench");
    let port = listener.local_addr().unwrap().port();
    let accepted = Arc::new(AtomicUsize::new(0));
    let s_acc = accepted.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let s_stop = stop.clone();
    let shared_block = Arc::new(vec![b'D'; CHUNK_BYTES]);

    let handle = std::thread::spawn(move || {
        for incoming in listener.incoming() {
            if s_stop.load(Ordering::Relaxed) {
                break;
            }
            let Ok(tcp) = incoming else { continue };
            s_acc.fetch_add(1, Ordering::Relaxed);
            let _ = tcp.set_nodelay(true);
            let cfg = tls_cfg.clone();
            let block = shared_block.clone();
            std::thread::spawn(move || {
                let Ok(conn) = ServerConnection::new(cfg) else {
                    return;
                };
                serve_tls_conn(StreamOwned::new(conn, tcp), &block);
            });
        }
    });

    TlsBenchServer {
        port,
        accepted,
        stop,
        handle: Some(handle),
    }
}

fn serve_tls_conn(stream: StreamOwned<ServerConnection, TcpStream>, block: &[u8]) {
    let mut reader = BufReader::with_capacity(64 * 1024, stream);
    let mut scratch = vec![0u8; CHUNK_BYTES];
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let mut parts = line.split_whitespace();
        let Some(_method) = parts.next() else { break };
        let Some(path) = parts.next() else { break };
        let mut content_len: usize = 0;
        let mut chunked = false;
        let mut ws_key: Option<String> = None;
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h).unwrap_or(0) == 0 {
                return;
            }
            let t = h.trim_end_matches(['\r', '\n']);
            if t.is_empty() {
                break;
            }
            if let Some((k, v)) = t.split_once(':') {
                let v = v.trim();
                if k.eq_ignore_ascii_case("content-length") {
                    content_len = v.parse().unwrap_or(0);
                } else if k.eq_ignore_ascii_case("transfer-encoding")
                    && v.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                } else if k.eq_ignore_ascii_case("sec-websocket-key") {
                    ws_key = Some(v.to_owned());
                }
            }
        }
        if let Some(key) = ws_key {
            let accept = ws_accept(&key);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if reader.get_mut().write_all(resp.as_bytes()).is_err()
                || reader.get_mut().flush().is_err()
            {
                return;
            }
            serve_ws(&mut reader);
            return;
        }

        let mut received = 0usize;
        if chunked {
            loop {
                let mut sz_line = String::new();
                if reader.read_line(&mut sz_line).unwrap_or(0) == 0 {
                    return;
                }
                let Ok(mut sz) = usize::from_str_radix(sz_line.trim(), 16) else {
                    return;
                };
                if sz == 0 {
                    let mut crlf = String::new();
                    let _ = reader.read_line(&mut crlf);
                    break;
                }
                received += sz;
                while sz > 0 {
                    let want = sz.min(scratch.len());
                    if reader.read_exact(&mut scratch[..want]).is_err() {
                        return;
                    }
                    sz -= want;
                }
                let mut crlf = [0u8; 2];
                if reader.read_exact(&mut crlf).is_err() {
                    return;
                }
            }
        } else {
            let mut left = content_len;
            while left > 0 {
                let want = left.min(scratch.len());
                if reader.read_exact(&mut scratch[..want]).is_err() {
                    return;
                }
                received += want;
                left -= want;
            }
        }

        let w = reader.get_mut();
        let res = match path {
            "/1b" => w.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx"),
            "/1gb" => {
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {ONE_GIB}\r\n\r\n");
                let mut ok = w.write_all(head.as_bytes());
                if ok.is_ok() {
                    for _ in 0..(ONE_GIB / block.len()) {
                        ok = w.write_all(block);
                        if ok.is_err() {
                            break;
                        }
                    }
                }
                ok
            }
            "/upload" => {
                let msg = format!("{received}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{msg}",
                    msg.len()
                );
                w.write_all(resp.as_bytes())
            }
            _ => w.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"),
        };
        if res.is_err() || w.flush().is_err() {
            break;
        }
    }
}

fn serve_ws(reader: &mut BufReader<StreamOwned<ServerConnection, TcpStream>>) {
    let mut head = [0u8; 2];
    let mut payload = Vec::new();
    let mut out_frame = Vec::new();
    while reader.read_exact(&mut head).is_ok() {
        let opcode = head[0] & 0x0F;
        let masked = (head[1] & 0x80) != 0;
        let code = head[1] & 0x7F;
        let len: usize = if code < 126 {
            code as usize
        } else if code == 126 {
            let mut ext = [0u8; 2];
            if reader.read_exact(&mut ext).is_err() {
                break;
            }
            u16::from_be_bytes(ext) as usize
        } else {
            let mut ext = [0u8; 8];
            if reader.read_exact(&mut ext).is_err() {
                break;
            }
            u64::from_be_bytes(ext) as usize
        };
        let mut mask = [0u8; 4];
        if masked && reader.read_exact(&mut mask).is_err() {
            break;
        }
        payload.resize(len, 0);
        if len > 0 && reader.read_exact(&mut payload).is_err() {
            break;
        }
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        let reply_op = match opcode {
            0x8 => 0x8,
            0x9 => 0xA,
            other => other,
        };
        out_frame.clear();
        out_frame.push(0x80 | reply_op);
        if payload.len() < 126 {
            out_frame.push(payload.len() as u8);
        } else if payload.len() <= u16::MAX as usize {
            out_frame.push(126);
            out_frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        } else {
            out_frame.push(127);
            out_frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        out_frame.extend_from_slice(&payload);
        let w = reader.get_mut();
        if w.write_all(&out_frame).is_err() || w.flush().is_err() || opcode == 0x8 {
            break;
        }
    }
}

fn ws_accept(key: &str) -> String {
    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    ctx.update(key.as_bytes());
    ctx.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let digest = ctx.finish();
    let bytes = digest.as_ref();
    let mut out = String::with_capacity(28);
    for c in bytes.chunks(3) {
        let b0 = c[0] as u32;
        let b1 = if c.len() > 1 { c[1] as u32 } else { 0 };
        let b2 = if c.len() > 2 { c[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 {
            B64[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            B64[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn open_exact_tls_client() -> Arc<dyn AsyncHttpClient> {
    #[cfg(target_os = "linux")]
    {
        let ca_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tls/local-ca.pem");
        super::soup::open_with_options(Some(&ca_path), 60_000).expect("open soup TLS client")
    }
    #[cfg(target_os = "windows")]
    {
        super::winhttp::open_with_options(Some(CA_DER), 60_000).expect("open winhttp TLS client")
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn bench_exact_http(port: u16, accepted: &AtomicUsize) {
    let client = open_exact_tls_client();
    let origin = Origin::new("https", "127.0.0.1", port);

    // Warmup + single-request latency (median of 30 sequential 1B HTTPS GETs).
    let run_1b = |id: u64| {
        let (tx, rx) = mpsc::channel();
        let c = client.clone();
        client.start(
            id,
            HopRequest {
                url: format!("https://127.0.0.1:{port}/1b"),
                origin: origin.clone(),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| match ev {
                HopEvent::Chunk { done, .. } => {
                    if done {
                        let _ = tx.send(Ok(()));
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e));
                }
                _ => {}
            }),
        );
        rx.recv_timeout(Duration::from_secs(10))
            .expect("1b timeout")
            .expect("1b ok");
    };
    run_1b(1);
    let acc_before = accepted.load(Ordering::Relaxed);
    let mut lats = Vec::with_capacity(30);
    for i in 0..30u64 {
        let t0 = Instant::now();
        run_1b(10 + i);
        lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let acc_delta = accepted.load(Ordering::Relaxed).saturating_sub(acc_before);
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] exact_http 1req_med={:.3}ms new_conns={} rss={:.1}MiB",
        lats[lats.len() / 2],
        acc_delta,
        peak_rss_mib()
    );

    // 200 concurrent 1B HTTPS GETs.
    let t0 = Instant::now();
    let remaining = Arc::new(AtomicUsize::new(200));
    let (done_tx, done_rx) = mpsc::channel();
    for i in 0..200u64 {
        let id = 100 + i;
        let c = client.clone();
        let rem = remaining.clone();
        let tx = done_tx.clone();
        client.start(
            id,
            HopRequest {
                url: format!("https://127.0.0.1:{port}/1b"),
                origin: origin.clone(),
                method: HttpMethod::Get,
                headers: Vec::new(),
                body: HopBody::Empty,
                dest: HopDest::Stream,
                timeout: HopTimeout::Idle,
                writes: false,
                report_progress: false,
                tag: 0,
            },
            Arc::new(move |ev| match ev {
                HopEvent::Chunk { done, .. } => {
                    if done {
                        if rem.fetch_sub(1, Ordering::AcqRel) == 1 {
                            let _ = tx.send(Ok(()));
                        }
                    } else {
                        c.read_next(id);
                    }
                }
                HopEvent::Failed(e) => {
                    let _ = tx.send(Err(e));
                }
                _ => {}
            }),
        );
    }
    done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("200x1b timeout")
        .expect("200x1b ok");
    println!(
        "[BENCH] exact_http 200x1B={:.1}ms rss={:.1}MiB",
        t0.elapsed().as_secs_f64() * 1000.0,
        peak_rss_mib()
    );

    // 1 GB HTTPS streaming download.
    let t0 = Instant::now();
    let bytes_got = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let c = client.clone();
    let got = bytes_got.clone();
    client.start(
        500,
        HopRequest {
            url: format!("https://127.0.0.1:{port}/1gb"),
            origin: origin.clone(),
            method: HttpMethod::Get,
            headers: Vec::new(),
            body: HopBody::Empty,
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: false,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::Chunk { bytes, done } => {
                got.fetch_add(bytes.len(), Ordering::Relaxed);
                if done {
                    let _ = tx.send(Ok(()));
                } else {
                    c.read_next(500);
                }
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(Duration::from_secs(120))
        .expect("1gb dl timeout")
        .expect("1gb dl ok");
    assert_eq!(bytes_got.load(Ordering::Relaxed), ONE_GIB);
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] exact_http dl_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 1 GB HTTPS streaming upload (known length, fed on BodyWant).
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    let c = client.clone();
    let sent = Arc::new(AtomicUsize::new(0));
    let reply_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let reply_buf_cb = reply_buf.clone();
    let chunk_template = vec![b'U'; CHUNK_BYTES];
    client.start(
        501,
        HopRequest {
            url: format!("https://127.0.0.1:{port}/upload"),
            origin: origin.clone(),
            method: HttpMethod::Put,
            headers: Vec::new(),
            body: HopBody::Stream {
                length: Some(ONE_GIB as u64),
            },
            dest: HopDest::Stream,
            timeout: HopTimeout::None,
            writes: true,
            report_progress: false,
            tag: 0,
        },
        Arc::new(move |ev| match ev {
            HopEvent::BodyWant { .. } => {
                let cur = sent.load(Ordering::Relaxed);
                if cur < ONE_GIB {
                    let take = (ONE_GIB - cur).min(chunk_template.len());
                    sent.store(cur + take, Ordering::Relaxed);
                    let eof = cur + take >= ONE_GIB;
                    c.push_body(501, chunk_template[..take].to_vec(), eof);
                } else {
                    c.push_body(501, Vec::new(), true);
                }
            }
            HopEvent::Chunk { bytes, done } => {
                if !bytes.is_empty() {
                    reply_buf_cb
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .extend_from_slice(&bytes);
                }
                if done {
                    let _ = tx.send(Ok(()));
                } else {
                    c.read_next(501);
                }
            }
            HopEvent::Failed(e) => {
                let _ = tx.send(Err(e));
            }
            _ => {}
        }),
    );
    rx.recv_timeout(Duration::from_secs(120))
        .expect("1gb ul timeout")
        .expect("1gb ul ok");
    let echoed = String::from_utf8(reply_buf.lock().unwrap().clone()).unwrap();
    assert_eq!(echoed, format!("{ONE_GIB}"));
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] exact_http ul_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );
}

#[cfg(feature = "http-tls")]
fn bench_direct_ureq(port: u16) {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let root = ureq::tls::Certificate::from_der(CA_DER);
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::new_with_certs(&[root]))
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(None)
        .build()
        .new_agent();

    // Warmup + single-request latency.
    let mut b = agent
        .get(&format!("https://127.0.0.1:{port}/1b"))
        .call()
        .expect("ureq 1b")
        .into_body();
    let _ = b.read_to_vec().unwrap();

    let mut lats = Vec::with_capacity(30);
    for _ in 0..30 {
        let t0 = Instant::now();
        let bytes = agent
            .get(&format!("https://127.0.0.1:{port}/1b"))
            .call()
            .expect("ureq 1b")
            .into_body()
            .read_to_vec()
            .unwrap();
        assert_eq!(bytes.len(), 1);
        lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] direct_ureq 1req_med={:.3}ms rss={:.1}MiB",
        lats[lats.len() / 2],
        peak_rss_mib()
    );

    // 1 GB HTTPS download.
    let t0 = Instant::now();
    let mut reader = agent
        .get(&format!("https://127.0.0.1:{port}/1gb"))
        .call()
        .expect("ureq 1gb")
        .into_body()
        .into_reader();
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut total = 0usize;
    loop {
        let n = reader.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        total += n;
    }
    assert_eq!(total, ONE_GIB);
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] direct_ureq dl_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 1 GB HTTPS upload via streaming Read.
    struct FixedFeed {
        remaining: usize,
    }
    impl Read for FixedFeed {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let take = buf.len().min(self.remaining);
            buf[..take].fill(b'U');
            self.remaining -= take;
            Ok(take)
        }
    }
    let t0 = Instant::now();
    let reply = agent
        .put(&format!("https://127.0.0.1:{port}/upload"))
        .header("Content-Length", &ONE_GIB.to_string())
        .send(ureq::SendBody::from_owned_reader(FixedFeed {
            remaining: ONE_GIB,
        }))
        .expect("ureq 1gb ul")
        .into_body()
        .read_to_string()
        .unwrap();
    assert_eq!(reply, format!("{ONE_GIB}"));
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] direct_ureq ul_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );
}

fn bench_exact_ws(port: u16) {
    let client = ws::open_ws_with_options(Some(CA_DER), None).expect("open ws TLS client");
    let ws_url = format!("wss://127.0.0.1:{port}/ws");

    // 10,000 small WSS messages each way.
    let (open_tx, open_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let got = Arc::new(AtomicUsize::new(0));
    let c = client.clone();
    let g = got.clone();
    client.connect(
        1,
        SocketOpenRequest {
            url: ws_url.clone(),
            origin: exact_grants::Origin::new("wss", "127.0.0.1", port),
            headers: Vec::new(),
            protocols: Vec::new(),
        },
        Arc::new(move |ev| match ev {
            WsEvent::Opened(_) => {
                let _ = open_tx.send(Ok(()));
            }
            WsEvent::Message(_) => {
                let n = g.fetch_add(1, Ordering::AcqRel) + 1;
                if n >= WS_COUNT {
                    let _ = done_tx.send(Ok(()));
                } else {
                    c.read(1, 1);
                }
            }
            WsEvent::Failed(e) => {
                let _ = open_tx.send(Err(e.clone()));
                let _ = done_tx.send(Err(e));
            }
            _ => {}
        }),
    );
    open_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("ws open")
        .expect("ws open ok");
    client.read(1, 64);
    let t0 = Instant::now();
    for i in 0..WS_COUNT {
        client.send(
            1,
            (i + 1) as u64,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("m{i}").into_bytes(),
            },
        );
    }
    done_rx
        .recv_timeout(Duration::from_secs(30))
        .expect("ws 10k timeout")
        .expect("ws 10k ok");
    let secs = t0.elapsed().as_secs_f64();
    client.close(1, 1000, "done".into());
    println!(
        "[BENCH] exact_ws 10k_each_way={:.3}s ({:.0} rt/s) rss={:.1}MiB",
        secs,
        WS_COUNT as f64 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 100 simultaneously open WSS sockets.
    let opened = Arc::new(AtomicUsize::new(0));
    let echoed = Arc::new(AtomicUsize::new(0));
    let (all_open_tx, all_open_rx) = mpsc::channel();
    let (all_echo_tx, all_echo_rx) = mpsc::channel();
    let t0 = Instant::now();
    for i in 0..OPEN_SOCKETS {
        let id = 100 + i as u64;
        let op = opened.clone();
        let ec = echoed.clone();
        let otx = all_open_tx.clone();
        let etx = all_echo_tx.clone();
        client.connect(
            id,
            SocketOpenRequest {
                url: ws_url.clone(),
                origin: exact_grants::Origin::new("wss", "127.0.0.1", port),
                headers: Vec::new(),
                protocols: Vec::new(),
            },
            Arc::new(move |ev| match ev {
                WsEvent::Opened(_) => {
                    if op.fetch_add(1, Ordering::AcqRel) + 1 == OPEN_SOCKETS {
                        let _ = otx.send(Ok(()));
                    }
                }
                WsEvent::Message(_) => {
                    if ec.fetch_add(1, Ordering::AcqRel) + 1 == OPEN_SOCKETS {
                        let _ = etx.send(Ok(()));
                    }
                }
                WsEvent::Failed(e) => {
                    let _ = otx.send(Err(e.clone()));
                    let _ = etx.send(Err(e));
                }
                _ => {}
            }),
        );
    }
    all_open_rx
        .recv_timeout(Duration::from_secs(20))
        .expect("100 ws open timeout")
        .expect("100 ws open ok");
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_open = peak_rss_mib();
    for i in 0..OPEN_SOCKETS {
        let id = 100 + i as u64;
        client.read(id, 1);
        client.send(
            id,
            1,
            WsFrame {
                kind: WsMessageKind::Text,
                payload: format!("s{i}").into_bytes(),
            },
        );
    }
    all_echo_rx
        .recv_timeout(Duration::from_secs(20))
        .expect("100 ws echo timeout")
        .expect("100 ws echo ok");
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    for i in 0..OPEN_SOCKETS {
        client.close(100 + i as u64, 1000, "done".into());
    }
    println!(
        "[BENCH] exact_ws 100_open connect={:.1}ms total_echo={:.1}ms rss={:.1}MiB",
        open_ms, total_ms, rss_open
    );
}

#[cfg(target_os = "linux")]
fn bench_direct_libsoup(port: u16) {
    use super::soup_ffi::{
        GError, SoupApi, SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE, SOUP_MESSAGE_NO_REDIRECT,
    };
    use std::ffi::{c_char, CString};
    use std::os::fd::IntoRawFd;
    use std::os::unix::net::UnixStream;
    use std::ptr;

    let api = SoupApi::load().expect("load libsoup-3.0");
    let ca_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tls/local-ca.pem");
    let ca_c = CString::new(ca_path.as_os_str().as_encoded_bytes()).unwrap();
    let session = unsafe {
        (api.soup_session_new_with_options)(
            c"max-conns".as_ptr(),
            256u32,
            c"max-conns-per-host".as_ptr(),
            256u32,
            c"timeout".as_ptr(),
            0u32,
            ptr::null::<c_char>(),
        )
    };
    assert!(!session.is_null());
    let mut gerr: *mut GError = ptr::null_mut();
    let db = unsafe { (api.g_tls_file_database_new)(ca_c.as_ptr(), &mut gerr) };
    assert!(!db.is_null());
    unsafe {
        (api.soup_session_set_tls_database)(session, db);
        (api.g_object_unref)(db);
    }

    let drain_stream = |stream: *mut std::ffi::c_void, buf: &mut [u8]| -> usize {
        let mut total = 0usize;
        loop {
            let mut err: *mut GError = ptr::null_mut();
            let n = unsafe {
                (api.g_input_stream_read)(
                    stream,
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                    ptr::null_mut(),
                    &mut err,
                )
            };
            assert!(err.is_null() && n >= 0, "direct libsoup read error");
            if n == 0 {
                break;
            }
            total += n as usize;
        }
        total
    };

    let mut read_buf = vec![0u8; CHUNK_BYTES];
    let url_1b = CString::new(format!("https://127.0.0.1:{port}/1b")).unwrap();
    let run_1b = |buf: &mut [u8]| {
        let msg = unsafe { (api.soup_message_new)(c"GET".as_ptr(), url_1b.as_ptr()) };
        unsafe {
            (api.soup_message_add_flags)(
                msg,
                SOUP_MESSAGE_NO_REDIRECT | SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE,
            );
        }
        let mut err: *mut GError = ptr::null_mut();
        let st = unsafe { (api.soup_session_send)(session, msg, ptr::null_mut(), &mut err) };
        assert!(err.is_null() && !st.is_null());
        assert_eq!(drain_stream(st, buf), 1);
        unsafe {
            (api.g_object_unref)(st);
            (api.g_object_unref)(msg);
        }
    };
    run_1b(&mut read_buf);
    let mut lats = Vec::with_capacity(30);
    for _ in 0..30 {
        let t0 = Instant::now();
        run_1b(&mut read_buf);
        lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] direct_libsoup 1req_med={:.3}ms rss={:.1}MiB",
        lats[lats.len() / 2],
        peak_rss_mib()
    );

    let url_1gb = CString::new(format!("https://127.0.0.1:{port}/1gb")).unwrap();
    let t0 = Instant::now();
    let msg = unsafe { (api.soup_message_new)(c"GET".as_ptr(), url_1gb.as_ptr()) };
    let mut err: *mut GError = ptr::null_mut();
    let st = unsafe { (api.soup_session_send)(session, msg, ptr::null_mut(), &mut err) };
    assert!(err.is_null() && !st.is_null());
    assert_eq!(drain_stream(st, &mut read_buf), ONE_GIB);
    unsafe {
        (api.g_object_unref)(st);
        (api.g_object_unref)(msg);
    }
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] direct_libsoup dl_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );

    // 1 GB upload fed straight into GUnixInputStream on a UnixStream pipe (libsoup-3.0 ceiling).
    let url_up = CString::new(format!("https://127.0.0.1:{port}/upload")).unwrap();
    let (reader, mut writer) = UnixStream::pair().unwrap();
    let feeder = std::thread::spawn(move || {
        let block = vec![b'U'; CHUNK_BYTES];
        for _ in 0..(ONE_GIB / block.len()) {
            writer.write_all(&block).unwrap();
        }
    });
    let t0 = Instant::now();
    let msg = unsafe { (api.soup_message_new)(c"PUT".as_ptr(), url_up.as_ptr()) };
    let gstream = unsafe { (api.g_unix_input_stream_new)(reader.into_raw_fd(), 1) };
    unsafe {
        (api.soup_message_set_request_body)(msg, ptr::null(), gstream, ONE_GIB as isize);
        (api.g_object_unref)(gstream);
    }
    let mut err: *mut GError = ptr::null_mut();
    let st = unsafe { (api.soup_session_send)(session, msg, ptr::null_mut(), &mut err) };
    assert!(err.is_null() && !st.is_null());
    let n = drain_stream(st, &mut read_buf);
    assert!(n > 0);
    feeder.join().unwrap();
    unsafe {
        (api.g_object_unref)(st);
        (api.g_object_unref)(msg);
        (api.g_object_unref)(session);
    }
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "[BENCH] direct_libsoup ul_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
        secs,
        1024.0 / secs.max(1e-6),
        peak_rss_mib()
    );
}

#[cfg(target_os = "windows")]
fn bench_direct_winhttp(port: u16, access_type: u32, label: &str) {
    use super::winhttp_ffi::*;
    use std::ptr;

    let agent = to_wide("DirectBench");
    let session = unsafe { WinHttpOpen(agent.as_ptr(), access_type, ptr::null(), ptr::null(), 0) };
    assert!(!session.is_null());
    let host = to_wide("127.0.0.1");
    let conn = unsafe { WinHttpConnect(session, host.as_ptr(), port, 0) };
    assert!(!conn.is_null());

    let verb_get = to_wide("GET");
    let verb_put = to_wide("PUT");
    let obj_1b = to_wide("/1b");
    let obj_1gb = to_wide("/1gb");
    let obj_up = to_wide("/upload");
    let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA;
    let mut buf = vec![0u8; CHUNK_BYTES];

    let run_get = |obj: &[u16], buf: &mut [u8]| -> usize {
        let req = unsafe {
            WinHttpOpenRequest(
                conn,
                verb_get.as_ptr(),
                obj.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        assert!(!req.is_null());
        unsafe {
            WinHttpSetOption(
                req,
                WINHTTP_OPTION_SECURITY_FLAGS,
                (&raw const sec_flags).cast(),
                4,
            );
            assert_ne!(
                WinHttpSendRequest(req, ptr::null(), 0, ptr::null(), 0, 0, 0),
                0
            );
            assert_ne!(WinHttpReceiveResponse(req, ptr::null_mut()), 0);
        }
        let mut total = 0usize;
        loop {
            let mut got: u32 = 0;
            let ok = unsafe {
                WinHttpReadData(req, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got)
            };
            assert_ne!(ok, 0);
            if got == 0 {
                break;
            }
            total += got as usize;
        }
        unsafe { WinHttpCloseHandle(req) };
        total
    };

    assert_eq!(run_get(&obj_1b, &mut buf), 1);
    let mut lats = Vec::with_capacity(30);
    for _ in 0..30 {
        let t0 = Instant::now();
        assert_eq!(run_get(&obj_1b, &mut buf), 1);
        lats.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] {label} 1req_med={:.3}ms rss={:.1}MiB",
        lats[lats.len() / 2],
        peak_rss_mib()
    );

    if access_type == WINHTTP_ACCESS_TYPE_NO_PROXY {
        let t0 = Instant::now();
        assert_eq!(run_get(&obj_1gb, &mut buf), ONE_GIB);
        let secs = t0.elapsed().as_secs_f64();
        println!(
            "[BENCH] {label} dl_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
            secs,
            1024.0 / secs.max(1e-6),
            peak_rss_mib()
        );

        let block = vec![b'U'; CHUNK_BYTES];
        let t0 = Instant::now();
        let req = unsafe {
            WinHttpOpenRequest(
                conn,
                verb_put.as_ptr(),
                obj_up.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        assert!(!req.is_null());
        unsafe {
            WinHttpSetOption(
                req,
                WINHTTP_OPTION_SECURITY_FLAGS,
                (&raw const sec_flags).cast(),
                4,
            );
            assert_ne!(
                WinHttpSendRequest(req, ptr::null(), 0, ptr::null(), 0, ONE_GIB as u32, 0),
                0
            );
            for _ in 0..(ONE_GIB / block.len()) {
                let mut written: u32 = 0;
                assert_ne!(
                    WinHttpWriteData(req, block.as_ptr().cast(), block.len() as u32, &mut written),
                    0
                );
            }
            assert_ne!(WinHttpReceiveResponse(req, ptr::null_mut()), 0);
            loop {
                let mut got: u32 = 0;
                assert_ne!(
                    WinHttpReadData(req, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got),
                    0
                );
                if got == 0 {
                    break;
                }
            }
            WinHttpCloseHandle(req);
        }
        let secs = t0.elapsed().as_secs_f64();
        println!(
            "[BENCH] {label} ul_1gb={:.3}s ({:.1} MiB/s) rss={:.1}MiB",
            secs,
            1024.0 / secs.max(1e-6),
            peak_rss_mib()
        );
    }

    unsafe {
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);
    }
}

#[cfg(target_os = "windows")]
fn bench_direct_winhttp_async_1req(port: u16, proto: u32, label: &str) {
    use super::winhttp_ffi::*;
    use std::ffi::c_void;
    use std::ptr;

    struct AsyncCtx {
        tx: mpsc::Sender<()>,
        buf: [u8; 64],
    }
    unsafe extern "system" fn cb(h: Hinternet, ctx: usize, st: u32, info: *mut c_void, len: u32) {
        if ctx == 0 || st == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
            return;
        }
        let c = unsafe { &mut *(ctx as *mut AsyncCtx) };
        match st {
            WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => unsafe {
                WinHttpReceiveResponse(h, ptr::null_mut());
            },
            WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => unsafe {
                WinHttpQueryDataAvailable(h, ptr::null_mut());
            },
            WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE => {
                let av = unsafe { *(info as *const u32) };
                if av == 0 {
                    let _ = c.tx.send(());
                } else {
                    unsafe {
                        WinHttpReadData(h, c.buf.as_mut_ptr().cast(), av.min(64), ptr::null_mut());
                    }
                }
            }
            WINHTTP_CALLBACK_STATUS_READ_COMPLETE => {
                if len == 0 {
                    let _ = c.tx.send(());
                } else {
                    unsafe { WinHttpQueryDataAvailable(h, ptr::null_mut()) };
                }
            }
            _ => {}
        }
    }

    let ag = to_wide("DirectAsync");
    let hs = to_wide("127.0.0.1");
    let vg = to_wide("GET");
    let ob = to_wide("/1b");
    let s = unsafe {
        WinHttpOpen(
            ag.as_ptr(),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_ASYNC,
        )
    };
    if proto != 0 {
        unsafe {
            WinHttpSetOption(
                s,
                WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
                (&raw const proto).cast(),
                4,
            );
        }
    }
    let cn = unsafe { WinHttpConnect(s, hs.as_ptr(), port, 0) };
    let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA;
    let mut lats = Vec::new();
    for i in 0..31 {
        let t0 = Instant::now();
        let (tx, rx) = mpsc::channel();
        let mut ctx = Box::new(AsyncCtx { tx, buf: [0; 64] });
        let p = (&raw mut *ctx) as usize;
        let rq = unsafe {
            WinHttpOpenRequest(
                cn,
                vg.as_ptr(),
                ob.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        };
        unsafe {
            WinHttpSetOption(
                rq,
                WINHTTP_OPTION_SECURITY_FLAGS,
                (&raw const sec_flags).cast(),
                4,
            );
            WinHttpSetStatusCallback(rq, cb, WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS, 0);
            WinHttpSendRequest(rq, ptr::null(), 0, ptr::null(), 0, 0, p);
        }
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        unsafe { WinHttpCloseHandle(rq) };
        if i > 0 {
            lats.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    lats.sort_by(f64::total_cmp);
    println!(
        "[BENCH] {label} 1req_med={:.3}ms min={:.3}ms",
        lats[lats.len() / 2],
        lats[0]
    );
    unsafe {
        WinHttpCloseHandle(cn);
        WinHttpCloseHandle(s);
    }
}

#[test]
#[ignore = "throughput and memory benchmark; run with --release -- --ignored --nocapture"]
fn bench_desktop_https_and_wss() {
    let srv = start_tls_server();
    println!(
        "[BENCH] host={} arch={} baseline_rss={:.1}MiB",
        std::env::consts::OS,
        std::env::consts::ARCH,
        peak_rss_mib()
    );
    #[cfg(target_os = "linux")]
    {
        // Interleaved head-to-head Exact SoupClient vs direct libsoup-3.0.
        bench_direct_libsoup(srv.port);
        bench_exact_http(srv.port, &srv.accepted);
        bench_direct_libsoup(srv.port);
    }
    #[cfg(target_os = "windows")]
    {
        use super::winhttp_ffi::{
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY,
        };
        // Interleaved head-to-head Exact WinHttpClient vs direct WinHTTP (NO_PROXY & AUTOMATIC_PROXY).
        bench_direct_winhttp(
            srv.port,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            "direct_winhttp_auto_proxy",
        );
        bench_direct_winhttp(
            srv.port,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            "direct_winhttp_no_proxy",
        );
        bench_direct_winhttp_async_1req(srv.port, 0, "direct_winhttp_async_h1");
        bench_direct_winhttp_async_1req(srv.port, 1, "direct_winhttp_async_h2");
        bench_direct_winhttp_async_1req(srv.port, 3, "direct_winhttp_async_h2h3");
        bench_exact_http(srv.port, &srv.accepted);
        bench_direct_winhttp(
            srv.port,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            "direct_winhttp_no_proxy",
        );
    }
    #[cfg(feature = "http-tls")]
    bench_direct_ureq(srv.port);
    bench_exact_ws(srv.port);
}
