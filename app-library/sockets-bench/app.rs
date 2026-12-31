use exact_app::{files, http, life, now_ms, sleep, socket, spawn, Error};
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::rc::Rc;
use std::time::Duration;

const BUILD_SERVER: &str = match option_env!("EXACT_PHONE_CHECK_SERVER") {
    Some(url) if !url.is_empty() => url,
    _ => "http://127.0.0.1:18441",
};

const SLOW_TOTAL: usize = 16 * 1024 * 1024;
const FILE_DL_BYTES: usize = 1024 * 1024;
const FILE_UP_BYTES: usize = 512 * 1024;
const BG_FILE_BYTES: usize = 256 * 1024;
const BG_TRANSFER_ID: &str = "phone-bg-1";
const BG_FILE_NAME: &str = "phone_bg_1.bin";

#[derive(Default)]
struct PhoneCheckApp;

exact_app::export!(PhoneCheckApp: runAll, resetBg, onBackgroundTransfer);

impl PhoneCheckApp {
    async fn run_all(&self, override_url: String) -> Result<String, Error> {
        let base = if override_url.trim().is_empty() {
            BUILD_SERVER.trim_end_matches('/').to_owned()
        } else {
            override_url.trim().trim_end_matches('/').to_owned()
        };
        let ws_base = to_ws_url(&base);

        let mut lines = Vec::with_capacity(8);
        emit_line(&format!("PHONE server INFO: url={base}"));

        let l1 = run_check("reply_parts", check_reply_parts(&base).await);
        emit_line(&l1);
        lines.push(l1);

        let l2 = run_check("body_parts", check_body_parts(&base).await);
        emit_line(&l2);
        lines.push(l2);

        let l3 = run_check("file_progress", check_file_progress(&base).await);
        emit_line(&l3);
        lines.push(l3);

        let l5 = run_check("ws_50_close", check_ws_50_close(&ws_base).await);
        emit_line(&l5);
        lines.push(l5);

        let l6 = run_check("ws_refused", check_ws_refused(&ws_base).await);
        emit_line(&l6);
        lines.push(l6);

        // An HTTPS address is a proxy in front of the server, and has no raw ports.
        let l7 = if base.starts_with("https://") {
            "PHONE tcp_udp SKIPPED: the server is behind HTTPS".to_owned()
        } else {
            run_check("tcp_udp", check_tcp_udp(&base).await)
        };
        emit_line(&l7);
        lines.push(l7);

        let l4 = run_check("bg_transfer", check_bg_transfer(&base).await);
        emit_line(&l4);
        lines.push(l4);

        let report = lines.join("\n");
        let _ = files::private::write("phone_check_report.txt", report.as_bytes()).await;
        Ok(report)
    }

    async fn reset_bg(&self, _unused: String) -> Result<String, Error> {
        let _ = http::cancel_background_transfer(BG_TRANSFER_ID).await;
        let _ = http::forget_background_transfer(BG_TRANSFER_ID).await;
        let _ = files::private::remove(BG_FILE_NAME).await;
        let msg = "PHONE bg_transfer INFO: reset complete; tap Re-run All 7 Checks".to_owned();
        emit_line(&msg);
        Ok(msg)
    }

    async fn on_background_transfer(&self) -> Result<String, Error> {
        let info = http::background_transfer(BG_TRANSFER_ID).await?;
        let state = info
            .map(|i| format!("{:?}", i.state))
            .unwrap_or_else(|| "None".into());
        let line = format!("PHONE bg_wake INFO: id={BG_TRANSFER_ID} state={state}");
        emit_line(&line);
        let _ = files::private::write("phone_bg_wake.txt", line.as_bytes()).await;
        Ok(line)
    }
}

fn run_check(name: &str, outcome: Result<String, String>) -> String {
    match outcome {
        Ok(values) => format!("PHONE {name} OK: {values}"),
        Err(reason) => format!("PHONE {name} WRONG: {reason}"),
    }
}

fn to_ws_url(http_url: &str) -> String {
    if let Some(rest) = http_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = http_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        http_url.to_owned()
    }
}

fn parse_host_port(base: &str) -> Result<(String, u16), String> {
    let rest = base
        .strip_prefix("http://")
        .or_else(|| base.strip_prefix("https://"))
        .unwrap_or(base);
    let authority = rest.split('/').next().unwrap_or(rest);
    if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().map_err(|e| format!("bad port {p}: {e}"))?;
        Ok((h.trim_matches(['[', ']']).to_owned(), port))
    } else {
        Ok((authority.to_owned(), 80))
    }
}

fn emit_line(line: &str) {
    eprintln!("{line}");
    #[cfg(target_os = "android")]
    unsafe {
        use std::ffi::c_char;
        unsafe extern "C" {
            fn dlopen(filename: *const c_char, flag: i32) -> *mut std::ffi::c_void;
            fn dlsym(handle: *mut std::ffi::c_void, symbol: *const c_char)
                -> *mut std::ffi::c_void;
        }
        let lib = dlopen(c"liblog.so".as_ptr(), 1);
        if !lib.is_null() {
            let sym = dlsym(lib, c"__android_log_write".as_ptr());
            if !sym.is_null() {
                let write_log: unsafe extern "C" fn(i32, *const c_char, *const c_char) -> i32 =
                    std::mem::transmute(sym);
                if let Ok(c) = std::ffi::CString::new(line) {
                    write_log(4, c"ExactPhoneCheck".as_ptr(), c.as_ptr());
                }
            }
        }
    }
}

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
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            {
                return ru.ru_maxrss as f64 / (1024.0 * 1024.0);
            }
            #[cfg(not(any(target_os = "macos", target_os = "ios")))]
            {
                return ru.ru_maxrss as f64 / 1024.0;
            }
        }
    }
    0.0
}

async fn query_written(base: &str, run_id: &str) -> Result<usize, String> {
    let reply = http::get(format!("{base}/slow-stream-stats?id={run_id}"))
        .send()
        .await
        .map_err(|e| format!("stats req failed: {e}"))?;
    let text = String::from_utf8_lossy(&reply.body);
    let key = "\"written\":";
    let start = text
        .find(key)
        .ok_or_else(|| format!("stats missing written: {text}"))?
        + key.len();
    let digits: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
        .parse::<usize>()
        .map_err(|e| format!("bad written count in {text}: {e}"))
}

// 1. Reply in parts with a slow reader (1 chunk, then 2 s pause; server counts bytes sent).
async fn check_reply_parts(base: &str) -> Result<String, String> {
    let run_id = format!("r{}", now_ms());
    let mut resp = http::get(format!("{base}/slow-stream?id={run_id}"))
        .no_timeout()
        .open()
        .await
        .map_err(|e| format!("open failed: {e}"))?;
    if resp.status != 200 {
        return Err(format!("status={}", resp.status));
    }
    let first = resp
        .chunk()
        .await
        .map_err(|e| format!("first chunk failed: {e}"))?
        .ok_or_else(|| "empty stream".to_owned())?;
    let mut total = first.len();
    let mut chunks = 1usize;

    // Hold the reader completely idle for 2 full seconds and sample server bytes sent at 1000ms &
    // 2000ms (allowing OS/emulator TCP buffers to fill in the first second, then verifying the
    // server stays stalled over the second full second well below the 16 MiB stream).
    sleep(Duration::from_millis(1000)).await;
    let w1000 = query_written(base, &run_id).await?;
    sleep(Duration::from_millis(1000)).await;
    let w2000 = query_written(base, &run_id).await?;
    let delta = w2000.saturating_sub(w1000);

    while let Some(part) = resp
        .chunk()
        .await
        .map_err(|e| format!("chunk failed at {total}: {e}"))?
    {
        total += part.len();
        chunks += 1;
    }

    if total != SLOW_TOTAL {
        return Err(format!("expected {SLOW_TOTAL}B got {total}B"));
    }
    if w2000 >= 6 * 1024 * 1024 {
        return Err(format!(
            "sender not bounded during 2s pause: w1000={w1000} w2000={w2000} total={total}"
        ));
    }
    if delta > 512 * 1024 {
        return Err(format!(
            "sender kept writing during 2s pause: w1000={w1000} w2000={w2000} delta={delta}"
        ));
    }
    Ok(format!(
        "total={total} chunks={chunks} w1000={w1000} w2000={w2000} delta={delta} rss={:.1}MiB",
        peak_rss_mib()
    ))
}

// 2. Request body in parts (both chunked and known-length streaming uploads).
async fn check_body_parts(base: &str) -> Result<String, String> {
    let (tx1, body1) = http::body_channel();
    spawn(async move {
        for i in 0..8u8 {
            let mut blk = vec![b'a'.wrapping_add(i); 32 * 1024];
            blk[0] = i;
            if tx1.send(blk).await.is_err() {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        tx1.close();
    });
    let r1 = http::post(format!("{base}/body-parts"))
        .body_stream(body1)
        .send()
        .await
        .map_err(|e| format!("chunked upload failed: {e}"))?;
    let t1 = String::from_utf8_lossy(&r1.body).into_owned();
    if r1.status != 200 || !t1.contains("bytes=262144") {
        return Err(format!(
            "chunked reply mismatch: status={} body={t1}",
            r1.status
        ));
    }

    let (tx2, body2) = http::body_channel_len(65_536);
    spawn(async move {
        for i in 0..4u8 {
            if tx2
                .send(vec![b'0'.wrapping_add(i); 16 * 1024])
                .await
                .is_err()
            {
                break;
            }
        }
        tx2.close();
    });
    let r2 = http::put(format!("{base}/body-parts"))
        .body_stream(body2)
        .send()
        .await
        .map_err(|e| format!("fixed upload failed: {e}"))?;
    let t2 = String::from_utf8_lossy(&r2.body).into_owned();
    if r2.status != 200 || !t2.contains("bytes=65536") {
        return Err(format!(
            "fixed reply mismatch: status={} body={t2}",
            r2.status
        ));
    }
    Ok(format!("chunked=[{t1}] fixed=[{t2}]"))
}

// 3. Direct file download and file upload with foreground progress callbacks.
async fn check_file_progress(base: &str) -> Result<String, String> {
    let dl_samples: Rc<RefCell<Vec<(u64, Option<u64>)>>> = Rc::new(RefCell::new(Vec::new()));
    let dl_cb = dl_samples.clone();
    let dl = http::get(format!("{base}/file-dl"))
        .on_progress(move |p| {
            if !p.upload {
                dl_cb.borrow_mut().push((p.bytes_done, p.bytes_total));
            }
        })
        .save_to_file("phone_dl.bin")
        .await
        .map_err(|e| format!("save_to_file failed: {e}"))?;
    if dl.status != 200 || dl.bytes_written != FILE_DL_BYTES as u64 {
        return Err(format!(
            "download mismatch: status={} written={}",
            dl.status, dl.bytes_written
        ));
    }
    let dl_bytes = files::private::read("phone_dl.bin")
        .await
        .map_err(|e| format!("read phone_dl.bin failed: {e}"))?
        .ok_or_else(|| "phone_dl.bin missing on disk".to_owned())?;
    if dl_bytes.len() != FILE_DL_BYTES
        || dl_bytes[0] != 0
        || dl_bytes[FILE_DL_BYTES - 1] != ((FILE_DL_BYTES - 1) % 251) as u8
    {
        return Err(format!("downloaded file corrupt: len={}", dl_bytes.len()));
    }
    let dl_ev = dl_samples.borrow().len();
    let dl_last = dl_samples.borrow().last().copied();
    if dl_ev == 0 || dl_last.map(|(d, _)| d) != Some(FILE_DL_BYTES as u64) {
        return Err(format!(
            "download progress incomplete: ev={dl_ev} last={dl_last:?}"
        ));
    }

    let up_payload: Vec<u8> = (0..FILE_UP_BYTES).map(|i| (i % 199) as u8).collect();
    files::private::write("phone_up.bin", &up_payload)
        .await
        .map_err(|e| format!("write phone_up.bin failed: {e}"))?;
    let up_samples: Rc<RefCell<Vec<(u64, Option<u64>)>>> = Rc::new(RefCell::new(Vec::new()));
    let up_cb = up_samples.clone();
    let up = http::put(format!("{base}/file-up"))
        .body_file("phone_up.bin")
        .on_progress(move |p| {
            if p.upload {
                up_cb.borrow_mut().push((p.bytes_done, p.bytes_total));
            }
        })
        .send()
        .await
        .map_err(|e| format!("body_file upload failed: {e}"))?;
    let up_id = up.header("x-upload-id").unwrap_or("").to_owned();
    let up_body = String::from_utf8_lossy(&up.body).into_owned();
    if up.status != 201 || up_id != "phone-up-1" || !up_body.contains("524288") {
        return Err(format!(
            "upload reply mismatch: status={} id={up_id} body={up_body}",
            up.status
        ));
    }
    let up_ev = up_samples.borrow().len();
    let up_last = up_samples.borrow().last().copied();
    if up_ev == 0 || up_last.map(|(d, _)| d) != Some(FILE_UP_BYTES as u64) {
        return Err(format!(
            "upload progress incomplete: ev={up_ev} last={up_last:?}"
        ));
    }
    Ok(format!(
        "dl={}B(ev={dl_ev}) up={}B(ev={up_ev},status={},id={up_id})",
        dl.bytes_written, FILE_UP_BYTES, up.status
    ))
}

fn verify_bg_file(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() != BG_FILE_BYTES {
        return Err(format!("bg file len {} != {BG_FILE_BYTES}", bytes.len()));
    }
    for (i, &b) in bytes.iter().enumerate() {
        if b != (i % 239) as u8 {
            return Err(format!("bg file mismatch at byte {i}"));
        }
    }
    Ok(())
}

// 4. Background transfer that ends while the app is suspended and is found again.
async fn check_bg_transfer(base: &str) -> Result<String, String> {
    // If a previous launch started this transfer and it finished while suspended/terminated,
    // verify the persisted record and downloaded file immediately.
    if let Ok(Some(existing)) = http::background_transfer(BG_TRANSFER_ID).await {
        match existing.state {
            http::TransferState::Completed => {
                let bytes = files::private::read(BG_FILE_NAME)
                    .await
                    .map_err(|e| format!("read bg file after relaunch failed: {e}"))?
                    .ok_or_else(|| "bg file missing on disk after relaunch".to_owned())?;
                verify_bg_file(&bytes)?;
                return Ok(format!(
                    "state=Completed bytes={} suspended=true relaunched=true",
                    bytes.len()
                ));
            }
            http::TransferState::Failed | http::TransferState::Cancelled => {
                let _ = http::forget_background_transfer(BG_TRANSFER_ID).await;
                let _ = files::private::remove(BG_FILE_NAME).await;
            }
            http::TransferState::Queued | http::TransferState::Running => {}
        }
    }

    let saw_bg = Rc::new(Cell::new(false));
    let returned_fg = Rc::new(Cell::new(false));
    let saw_bg_w = saw_bg.clone();
    let returned_fg_w = returned_fg.clone();
    spawn(async move {
        let mut events = life::life();
        while let Some(ev) = events.next().await {
            match ev {
                life::Event::Background => {
                    saw_bg_w.set(true);
                    emit_line("PHONE bg_transfer INFO: app entered Background");
                }
                life::Event::Foreground => {
                    if saw_bg_w.get() {
                        returned_fg_w.set(true);
                        emit_line("PHONE bg_transfer INFO: app returned to Foreground");
                        break;
                    }
                }
                _ => {}
            }
        }
    });

    if http::background_transfer(BG_TRANSFER_ID)
        .await
        .map_err(|e| format!("status check failed: {e}"))?
        .is_none()
    {
        http::background_download(format!("{base}/bg-file?delay=5000"), BG_FILE_NAME)
            .id(BG_TRANSFER_ID)
            .start()
            .await
            .map_err(|e| format!("background_download start failed: {e}"))?;
    }
    emit_line("PHONE bg_transfer WAITING: suspend app now; transfer finishes in 5s");

    let mut completed_at_ms: Option<u64> = None;
    for _ in 0..180 {
        sleep(Duration::from_millis(250)).await;
        if let Ok(Some(info)) = http::background_transfer(BG_TRANSFER_ID).await {
            match info.state {
                http::TransferState::Completed => {
                    if completed_at_ms.is_none() {
                        completed_at_ms = Some(now_ms());
                    }
                    // Once we have observed suspension AND return to foreground, find the transfer
                    // again via background_transfers() and verify its file on disk.
                    if returned_fg.get() {
                        let list = http::background_transfers()
                            .await
                            .map_err(|e| format!("background_transfers list failed: {e}"))?;
                        let found =
                            list.iter()
                                .find(|t| t.id == BG_TRANSFER_ID)
                                .ok_or_else(|| {
                                    "transfer missing from background_transfers()".to_owned()
                                })?;
                        if found.state != http::TransferState::Completed {
                            return Err(format!("listed state was {:?}", found.state));
                        }
                        let bytes = files::private::read(BG_FILE_NAME)
                            .await
                            .map_err(|e| format!("read bg file failed: {e}"))?
                            .ok_or_else(|| "bg file missing on disk".to_owned())?;
                        verify_bg_file(&bytes)?;
                        return Ok(format!(
                            "state=Completed bytes={} suspended=true found_again=true",
                            bytes.len()
                        ));
                    }
                    // If completed without ever being backgrounded, give 8s in case the user is
                    // still suspending, otherwise fail clearly so foreground-only never fakes OK.
                    if !saw_bg.get() && now_ms().saturating_sub(completed_at_ms.unwrap()) > 8_000 {
                        return Err(
                            "completed while foreground; suspend app during 5s window and resume"
                                .into(),
                        );
                    }
                }
                http::TransferState::Failed => {
                    return Err(format!("transfer failed: {:?}", info.error));
                }
                http::TransferState::Cancelled => {
                    return Err("transfer cancelled".into());
                }
                http::TransferState::Queued | http::TransferState::Running => {}
            }
        }
    }
    Err("timed out waiting for background transfer completion and resume".into())
}

// 5. WebSocket with 50 messages and a clean RFC 6455 close under a 20 ms slow reader.
async fn check_ws_50_close(ws_base: &str) -> Result<String, String> {
    let sock = socket::connect(format!("{ws_base}/ws-50"))
        .protocol("check.v1")
        .await
        .map_err(|e| format!("connect /ws-50 failed: {e}"))?;
    let proto = sock.protocol().to_owned();
    let mut msgs = Vec::with_capacity(50);
    while let Some(msg) = sock.recv().await.map_err(|e| format!("recv failed: {e}"))? {
        match msg {
            socket::Message::Text(t) => msgs.push(t),
            other => return Err(format!("unexpected frame {other:?}")),
        }
        sleep(Duration::from_millis(20)).await;
    }
    if msgs.len() != 50 {
        return Err(format!("expected 50 messages, got {}", msgs.len()));
    }
    for (i, m) in msgs.iter().enumerate() {
        let want = format!("m-{i}");
        if m != &want {
            return Err(format!("msg[{i}] expected {want}, got {m}"));
        }
    }
    let close = sock
        .close_info()
        .ok_or_else(|| "missing close_info after server close".to_owned())?;
    if close.code != 1000 || close.reason != "all-50" || !close.clean {
        return Err(format!(
            "bad close_info: code={} reason={} clean={}",
            close.code, close.reason, close.clean
        ));
    }
    Ok(format!(
        "msgs=50 first={} last={} code={} reason={} clean={} proto={proto}",
        msgs[0], msgs[49], close.code, close.reason, close.clean
    ))
}

// 6. Refused WebSocket handshakes: distinguish 401 vs 503 with status, headers, and ErrorKind.
async fn check_ws_refused(ws_base: &str) -> Result<String, String> {
    let e401 = match socket::connect(format!("{ws_base}/ws-401")).await {
        Ok(_) => return Err("/ws-401 unexpectedly succeeded".into()),
        Err(e) => e,
    };
    let e503 = match socket::connect(format!("{ws_base}/ws-503")).await {
        Ok(_) => return Err("/ws-503 unexpectedly succeeded".into()),
        Err(e) => e,
    };
    let auth = e401.header("www-authenticate").unwrap_or("").to_owned();
    let retry = e503.header("retry-after").unwrap_or("").to_owned();
    if e401.kind() != socket::ErrorKind::HttpStatus
        || e401.status() != Some(401)
        || !auth.contains("Bearer")
    {
        return Err(format!(
            "401 mismatch: kind={:?} status={:?} auth={auth:?} msg={}",
            e401.kind(),
            e401.status(),
            e401.message()
        ));
    }
    if e503.kind() != socket::ErrorKind::HttpStatus || e503.status() != Some(503) || retry != "45" {
        return Err(format!(
            "503 mismatch: kind={:?} status={:?} retry={retry:?} msg={}",
            e503.kind(),
            e503.status(),
            e503.message()
        ));
    }
    Ok(format!(
        "s401=401 auth={auth} s503=503 retry={retry} kind=HttpStatus"
    ))
}

// 7. Raw TCP and UDP round-trip to the test server via std::net + exact_app::blocking.
async fn check_tcp_udp(base: &str) -> Result<String, String> {
    let (host, http_port) = parse_host_port(base)?;
    let tcp_port = http_port + 1;
    let udp_port = http_port + 2;
    exact_app::blocking(move || -> Result<String, String> {
        let mut tcp = TcpStream::connect((host.as_str(), tcp_port))
            .map_err(|e| format!("tcp connect {host}:{tcp_port}: {e}"))?;
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
        let tcp_msg = b"exact-tcp-check";
        tcp.write_all(tcp_msg)
            .map_err(|e| format!("tcp write: {e}"))?;
        let mut tcp_buf = vec![0u8; tcp_msg.len()];
        tcp.read_exact(&mut tcp_buf)
            .map_err(|e| format!("tcp read: {e}"))?;
        if tcp_buf != tcp_msg {
            return Err("tcp echo mismatch".into());
        }

        let udp = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("udp bind: {e}"))?;
        let _ = udp.set_read_timeout(Some(Duration::from_secs(5)));
        let udp_msg = b"exact-udp-check";
        udp.send_to(udp_msg, (host.as_str(), udp_port))
            .map_err(|e| format!("udp send {host}:{udp_port}: {e}"))?;
        let mut udp_buf = [0u8; 64];
        let (n, _) = udp
            .recv_from(&mut udp_buf)
            .map_err(|e| format!("udp recv: {e}"))?;
        if &udp_buf[..n] != udp_msg {
            return Err("udp echo mismatch".into());
        }

        Ok(format!(
            "tcp={}B({}) udp={}B({})",
            tcp_buf.len(),
            String::from_utf8_lossy(&tcp_buf),
            n,
            String::from_utf8_lossy(&udp_buf[..n])
        ))
    })
    .await
    .map_err(|e| format!("blocking join failed: {e}"))?
}
