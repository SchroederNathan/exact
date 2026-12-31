//! Pooled asynchronous streaming WinHTTP client for compiled app code on Windows (LLP 1279,
//! step 2 & step 5b).
//!
//! Each opened library owns one `HINTERNET` session (`WINHTTP_FLAG_ASYNC`, automatic system proxy,
//! Windows system certificate store, HTTP/2 and HTTP/3) closed when that opening ends (P12: zero
//! process-wide mutable state). Redirects are disabled so `services/http` enforces grants and
//! cross-origin credential stripping on every hop. Supports pull-based streaming responses with
//! flow-control backpressure, streaming uploads (known length and chunked), direct whole-file &
//! byte-range uploads, foreground progress reporting, and atomic staged file downloads.

use super::staging::{declared_length, read_upload_exact, write_empty_file, StagingFile};
use super::winhttp_ca::ExclusiveRoot;
use super::winhttp_ffi::*;
use super::winhttp_handles::{
    open_session_handle, prepare_upload, ConnectHandle, RequestHandle, SessionHandles, UploadIo,
};
use exact_service_http::{
    AsyncHttpClient, HopDest, HopError, HopEvent, HopRequest, HopTimeout, NetErrorKind, OnHopEvent,
};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex, Weak,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const DEFAULT_IDLE_MS: u64 = 60_000;
const READ_CHUNK_BYTES: usize = 16 * 1024;
const STREAM_READ_BYTES: usize = 256 * 1024;
const UPLOAD_CHUNK_BYTES: usize = 256 * 1024;
const UPLOAD_WINDOW_BYTES: usize = 512 * 1024;
const FILE_UPLOAD_CHUNK_BYTES: usize = 256 * 1024;
const PROGRESS_INTERVAL_NS: u64 = 50_000_000;

struct DeadlineEntry {
    when_ns: u64,
    id: u64,
    req: Weak<RequestState>,
}

impl Eq for DeadlineEntry {}
impl PartialEq for DeadlineEntry {
    fn eq(&self, other: &Self) -> bool {
        self.when_ns == other.when_ns && self.id == other.id
    }
}
impl Ord for DeadlineEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.when_ns
            .cmp(&other.when_ns)
            .then_with(|| self.id.cmp(&other.id))
    }
}
impl PartialOrd for DeadlineEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct TimerState {
    closed: bool,
    deadlines: BinaryHeap<Reverse<DeadlineEntry>>,
}

struct PoolShared {
    handles: Arc<SessionHandles>,
    started: Instant,
    idle_ms: u64,
    active: Mutex<ActiveRequests>,
    timer_lock: Mutex<TimerState>,
    timer_cv: Condvar,
    timer_thread: Mutex<Option<JoinHandle<()>>>,
}

struct ActiveRequests {
    closed: bool,
    by_id: BTreeMap<u64, Arc<RequestState>>,
}

impl PoolShared {
    fn now_ns(&self) -> u64 {
        (self.started.elapsed().as_nanos() as u64).max(1)
    }

    fn is_closed(&self) -> bool {
        self.active.lock().unwrap_or_else(|e| e.into_inner()).closed
    }

    fn schedule_deadline(self: &Arc<Self>, id: u64, when_ns: u64, req: Weak<RequestState>) {
        let mut ts = self.timer_lock.lock().unwrap_or_else(|e| e.into_inner());
        if ts.closed {
            return;
        }
        if ts.deadlines.len() >= 1024 {
            ts.deadlines.retain(|Reverse(entry)| {
                entry
                    .req
                    .upgrade()
                    .is_some_and(|r| r.deadline_ns.load(Ordering::Acquire) != 0)
            });
        }
        let prev_earliest = ts.deadlines.peek().map(|Reverse(e)| e.when_ns);
        ts.deadlines
            .push(Reverse(DeadlineEntry { when_ns, id, req }));
        if prev_earliest.is_none_or(|prev| when_ns < prev) {
            self.timer_cv.notify_one();
        }
    }
}

fn timer_loop(pool: Arc<PoolShared>) {
    loop {
        let expired: Vec<Arc<RequestState>> = {
            let mut ts = pool.timer_lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if ts.closed {
                    return;
                }
                let now = pool.now_ns();
                let mut due = Vec::new();
                while let Some(Reverse(top)) = ts.deadlines.peek() {
                    if top.when_ns > now {
                        break;
                    }
                    let Reverse(entry) = ts.deadlines.pop().unwrap();
                    if let Some(req) = entry.req.upgrade() {
                        let cur = req.deadline_ns.load(Ordering::Acquire);
                        if cur == 0 {
                            continue;
                        }
                        if cur > now {
                            ts.deadlines.push(Reverse(DeadlineEntry {
                                when_ns: cur,
                                id: entry.id,
                                req: Arc::downgrade(&req),
                            }));
                        } else {
                            due.push(req);
                        }
                    }
                }
                if !due.is_empty() {
                    break due;
                }
                if let Some(Reverse(next)) = ts.deadlines.peek() {
                    let wait = Duration::from_nanos(next.when_ns.saturating_sub(now));
                    let (guard, _) = pool
                        .timer_cv
                        .wait_timeout(ts, wait)
                        .unwrap_or_else(|e| e.into_inner());
                    ts = guard;
                } else {
                    ts = pool.timer_cv.wait(ts).unwrap_or_else(|e| e.into_inner());
                }
            }
        };
        for req in expired {
            req.timed_out.store(true, Ordering::Release);
            req.finish_with(HopEvent::Failed(HopError::new(
                NetErrorKind::Timeout,
                "The request timed out.",
            )));
        }
    }
}

/// One opened library's pooled asynchronous streaming WinHTTP client.
pub struct WinHttpClient {
    pool: Arc<PoolShared>,
}

/// Opens a pooled asynchronous WinHTTP client using Windows' system proxy and certificate store.
pub fn open_client() -> Result<Arc<dyn AsyncHttpClient>, String> {
    open_with_options(None, DEFAULT_IDLE_MS).map(|c| c as Arc<dyn AsyncHttpClient>)
}

/// Opens a pooled asynchronous WinHTTP client with optional exclusive root CA DER and idle timeout.
pub fn open_with_options(
    ca_der: Option<&[u8]>,
    idle_ms: u64,
) -> Result<Arc<WinHttpClient>, String> {
    open_with_proxy_mode(read_system_proxy(), ca_der, idle_ms)
}

/// Opens a pooled asynchronous WinHTTP client with an explicit proxy string.
pub fn open_with_proxy(
    proxy: &str,
    ca_der: Option<&[u8]>,
    idle_ms: u64,
) -> Result<Arc<WinHttpClient>, String> {
    open_with_proxy_mode(
        SystemProxy::Named {
            proxy: to_wide(proxy),
            bypass: None,
        },
        ca_der,
        idle_ms,
    )
}

fn open_with_proxy_mode(
    proxy_mode: SystemProxy,
    ca_der: Option<&[u8]>,
    idle_ms: u64,
) -> Result<Arc<WinHttpClient>, String> {
    let test_root = ca_der.map(ExclusiveRoot::from_der).transpose()?;
    let allow_loopback_direct = matches!(proxy_mode, SystemProxy::Automatic);
    let session = open_session_handle(&proxy_mode)?;
    let handles = Arc::new(SessionHandles::new(
        session,
        allow_loopback_direct,
        test_root,
    ));
    let pool = Arc::new(PoolShared {
        handles,
        started: Instant::now(),
        idle_ms,
        active: Mutex::new(ActiveRequests {
            closed: false,
            by_id: BTreeMap::new(),
        }),
        timer_lock: Mutex::new(TimerState {
            closed: false,
            deadlines: BinaryHeap::new(),
        }),
        timer_cv: Condvar::new(),
        timer_thread: Mutex::new(None),
    });
    let timer_pool = pool.clone();
    let timer_handle = thread::Builder::new()
        .name("exact-winhttp-timer".into())
        .spawn(move || timer_loop(timer_pool))
        .map_err(|e| format!("failed to spawn WinHTTP timer thread: {e}"))?;
    *pool.timer_thread.lock().unwrap_or_else(|e| e.into_inner()) = Some(timer_handle);
    Ok(Arc::new(WinHttpClient { pool }))
}

enum DestIo {
    Stream {
        credits: u32,
        pending_eof_chunk: Option<Vec<u8>>,
    },
    File {
        path: String,
        staging: Option<StagingFile>,
    },
}

/// Async read and write buffers stay owned inside `TransferIo` until `RequestState::drop`
/// (which runs only after `WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING`), so WinHTTP never accesses
/// freed memory after cancellation.
struct TransferIo {
    send_ready: bool,
    receive_started: bool,
    headers_ready: bool,
    read_in_flight: bool,
    expected: Option<u64>,
    received_bytes: u64,
    read_buf: Vec<u8>,
    upload: UploadIo,
    dest: DestIo,
}

struct RequestState {
    pool: Arc<PoolShared>,
    handles: Arc<SessionHandles>,
    _connect: Arc<ConnectHandle>,
    id: u64,
    port: u16,
    writes: bool,
    head: bool,
    secure: bool,
    report_progress: bool,
    upload_total: Option<u64>,
    host_wide: Vec<u16>,
    inline_body: Arc<[u8]>,
    handle: RequestHandle,
    on_event: Mutex<Option<OnHopEvent>>,
    io: Mutex<TransferIo>,
    idle_ns: u64,
    deadline_ns: AtomicU64,
    upload_sent: AtomicU64,
    last_progress_ns: AtomicU64,
    cancelled: AtomicBool,
    timed_out: AtomicBool,
    finished: AtomicBool,
    sent_once: AtomicBool,
    body_done: AtomicBool,
    fresh_connect: AtomicBool,
    retried_write: AtomicBool,
    cert_checked: AtomicBool,
    cert_error: Mutex<Option<String>>,
}

impl RequestState {
    fn touch_idle(&self) {
        if self.idle_ns > 0 && self.deadline_ns.load(Ordering::Acquire) != 0 {
            let next = self.pool.now_ns().saturating_add(self.idle_ns);
            self.deadline_ns.store(next, Ordering::Release);
        }
    }

    fn resume_idle(self: &Arc<Self>) {
        if self.idle_ns > 0 {
            let next = self.pool.now_ns().saturating_add(self.idle_ns);
            let prev = self.deadline_ns.swap(next, Ordering::AcqRel);
            if prev == 0 {
                self.pool
                    .schedule_deadline(self.id, next, Arc::downgrade(self));
            }
        }
    }

    fn pause_idle(&self) {
        if self.idle_ns > 0 {
            self.deadline_ns.store(0, Ordering::Release);
        }
    }

    fn maybe_emit_progress(
        &self,
        upload: bool,
        bytes_done: u64,
        bytes_total: Option<u64>,
        force: bool,
    ) {
        if !self.report_progress {
            return;
        }
        let now = self.pool.now_ns();
        let last = self.last_progress_ns.load(Ordering::Acquire);
        if force
            || last == 0
            || now.saturating_sub(last) >= PROGRESS_INTERVAL_NS
            || bytes_total.is_some_and(|t| bytes_done >= t)
        {
            self.last_progress_ns.store(now, Ordering::Release);
            self.emit(HopEvent::Progress {
                upload,
                bytes_done,
                bytes_total,
            });
        }
    }

    fn emit(&self, event: HopEvent) {
        if self.cancelled.load(Ordering::Acquire) || self.finished.load(Ordering::Acquire) {
            return;
        }
        let cb = self
            .on_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(cb) = cb {
            cb(event);
        }
    }

    fn finish_with(&self, event: HopEvent) {
        if self.finished.swap(true, Ordering::AcqRel) {
            return;
        }
        self.deadline_ns.store(0, Ordering::Release);
        let still_live = {
            let mut active = self.pool.active.lock().unwrap_or_else(|e| e.into_inner());
            let removed = active.by_id.remove(&self.id).is_some();
            !active.closed && removed
        };
        let cb = self
            .on_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        {
            let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
            if let DestIo::File { staging, .. } = &mut io.dest {
                *staging = None;
            }
        }
        self.handle.close();
        if still_live && !self.cancelled.load(Ordering::Acquire) {
            if let Some(cb) = cb {
                cb(event);
            }
        }
    }

    fn cancel_now(&self) {
        self.deadline_ns.store(0, Ordering::Release);
        self.cancelled.store(true, Ordering::Release);
        self.finished.store(true, Ordering::Release);
        let _ = self
            .on_event
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        {
            let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
            if let DestIo::File { staging, .. } = &mut io.dest {
                *staging = None;
            }
        }
        self.handle.close();
    }

    fn pump_write(&self) {
        enum NextOp {
            None,
            Write(*const u8, u32),
            Receive,
            Fail(HopError),
        }

        let mut want_bytes: usize = 0;
        let op = {
            let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
            let op = if !io.send_ready
                || io.receive_started
                || self.finished.load(Ordering::Acquire)
                || self.cancelled.load(Ordering::Acquire)
                || self.timed_out.load(Ordering::Acquire)
            {
                NextOp::None
            } else {
                match &mut io.upload {
                    UploadIo::None => {
                        io.receive_started = true;
                        NextOp::Receive
                    }
                    UploadIo::File {
                        file,
                        remaining,
                        write_buf,
                        write_in_flight,
                    } => {
                        if *write_in_flight {
                            NextOp::None
                        } else if *remaining == 0 {
                            io.receive_started = true;
                            NextOp::Receive
                        } else {
                            let want = (*remaining).min(FILE_UPLOAD_CHUNK_BYTES as u64) as usize;
                            write_buf.resize(want, 0);
                            match read_upload_exact(file, &mut write_buf[..want], *remaining) {
                                Ok(n) => {
                                    *remaining = remaining.saturating_sub(n as u64);
                                    *write_in_flight = true;
                                    NextOp::Write(write_buf.as_ptr(), n as u32)
                                }
                                Err(why) => NextOp::Fail(HopError::new(NetErrorKind::Other, why)),
                            }
                        }
                    }
                    UploadIo::Stream {
                        chunked,
                        pending,
                        queued_bytes,
                        pending_wants,
                        credit_outstanding,
                        eof,
                        sent_zero,
                        write_buf,
                        write_offset,
                        write_in_flight,
                    } => {
                        let op = if *write_in_flight {
                            NextOp::None
                        } else if *write_offset < write_buf.len() {
                            let left = write_buf.len() - *write_offset;
                            let step = left.min(FILE_UPLOAD_CHUNK_BYTES);
                            let ptr = unsafe { write_buf.as_ptr().add(*write_offset) };
                            *write_offset += step;
                            *write_in_flight = true;
                            NextOp::Write(ptr, step as u32)
                        } else {
                            let mut next_chunk = None;
                            while let Some(c) = pending.pop_front() {
                                *queued_bytes = queued_bytes.saturating_sub(c.len());
                                if !c.is_empty() {
                                    next_chunk = Some(c);
                                    break;
                                }
                            }
                            if let Some(chunk) = next_chunk {
                                if *chunked {
                                    let head = format!("{:X}\r\n", chunk.len());
                                    write_buf.clear();
                                    write_buf.reserve(head.len() + chunk.len() + 2);
                                    write_buf.extend_from_slice(head.as_bytes());
                                    write_buf.extend_from_slice(&chunk);
                                    write_buf.extend_from_slice(b"\r\n");
                                } else {
                                    *write_buf = chunk;
                                }
                                let step = write_buf.len().min(FILE_UPLOAD_CHUNK_BYTES);
                                *write_offset = step;
                                *write_in_flight = true;
                                NextOp::Write(write_buf.as_ptr(), step as u32)
                            } else if *eof {
                                if *chunked && !*sent_zero {
                                    *sent_zero = true;
                                    write_buf.clear();
                                    write_buf.extend_from_slice(b"0\r\n\r\n");
                                    *write_offset = write_buf.len();
                                    *write_in_flight = true;
                                    NextOp::Write(write_buf.as_ptr(), write_buf.len() as u32)
                                } else {
                                    NextOp::Receive
                                }
                            } else {
                                NextOp::None
                            }
                        };
                        if !*eof && pending.len() < 4 && pending_wants.len() < 2 {
                            let inflight_total = queued_bytes.saturating_add(*credit_outstanding);
                            if inflight_total <= UPLOAD_CHUNK_BYTES {
                                let grant = UPLOAD_WINDOW_BYTES
                                    .saturating_sub(inflight_total)
                                    .min(UPLOAD_CHUNK_BYTES);
                                if grant > 0 {
                                    *credit_outstanding = credit_outstanding.saturating_add(grant);
                                    pending_wants.push_back(grant);
                                    want_bytes = grant;
                                }
                            }
                        }
                        op
                    }
                }
            };
            if matches!(op, NextOp::Receive) {
                io.receive_started = true;
            }
            op
        };

        match op {
            NextOp::None => {}
            NextOp::Fail(err) => {
                self.finish_with(HopEvent::Failed(err));
                return;
            }
            NextOp::Write(ptr, len) => {
                let Some(lease) = self.handle.acquire() else {
                    return;
                };
                self.touch_idle();
                let ok = unsafe { WinHttpWriteData(lease.raw(), ptr.cast(), len, ptr::null_mut()) };
                let err = if ok == 0 {
                    Some(unsafe { GetLastError() })
                } else {
                    None
                };
                drop(lease);
                if let Some(code) = err {
                    self.finish_with(HopEvent::Failed(map_error(self, code)));
                    return;
                }
            }
            NextOp::Receive => {
                self.body_done.store(true, Ordering::Release);
                let Some(lease) = self.handle.acquire() else {
                    return;
                };
                self.touch_idle();
                let ok = unsafe { WinHttpReceiveResponse(lease.raw(), ptr::null_mut()) };
                let err = if ok == 0 {
                    Some(unsafe { GetLastError() })
                } else {
                    None
                };
                drop(lease);
                if let Some(code) = err {
                    self.finish_with(HopEvent::Failed(map_error(self, code)));
                    return;
                }
            }
        }

        if want_bytes > 0 {
            self.emit(HopEvent::BodyWant {
                max_bytes: want_bytes,
            });
        }
    }

    fn pump_read(&self) {
        let should_query = {
            let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
            if !io.headers_ready
                || io.read_in_flight
                || self.finished.load(Ordering::Acquire)
                || self.cancelled.load(Ordering::Acquire)
                || self.timed_out.load(Ordering::Acquire)
            {
                false
            } else {
                let can_read = match &io.dest {
                    DestIo::File { .. } => true,
                    DestIo::Stream {
                        credits,
                        pending_eof_chunk,
                    } => *credits > 0 || pending_eof_chunk.is_some(),
                };
                if can_read {
                    io.read_in_flight = true;
                    true
                } else {
                    false
                }
            }
        };
        if !should_query {
            return;
        }
        let Some(lease) = self.handle.acquire() else {
            return;
        };
        let ok = unsafe { WinHttpQueryDataAvailable(lease.raw(), ptr::null_mut()) };
        let err = if ok == 0 {
            Some(unsafe { GetLastError() })
        } else {
            None
        };
        drop(lease);
        if let Some(code) = err {
            self.finish_with(HopEvent::Failed(map_error(self, code)));
        }
    }

    fn finish_eof(&self) {
        let (final_event, file_progress) = {
            let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
            io.read_in_flight = false;
            if io.expected.is_some_and(|exp| exp != io.received_bytes) {
                (
                    HopEvent::Failed(HopError::new(
                        NetErrorKind::NoConnection,
                        "Connection terminated unexpectedly",
                    )),
                    None,
                )
            } else {
                match &mut io.dest {
                    DestIo::Stream {
                        pending_eof_chunk, ..
                    } => (
                        HopEvent::Chunk {
                            bytes: pending_eof_chunk.take().unwrap_or_default(),
                            done: true,
                        },
                        None,
                    ),
                    DestIo::File { staging, .. } => match staging.take() {
                        Some(sf) => match sf.commit() {
                            Ok(written) => (
                                HopEvent::FileDone {
                                    bytes_written: written,
                                },
                                Some((written, io.expected)),
                            ),
                            Err(why) => (
                                HopEvent::Failed(HopError::new(NetErrorKind::Other, why)),
                                None,
                            ),
                        },
                        None => (HopEvent::FileDone { bytes_written: 0 }, None),
                    },
                }
            }
        };
        if let Some((done, total)) = file_progress {
            self.maybe_emit_progress(false, done, total, true);
        }
        self.finish_with(final_event);
    }
}

impl AsyncHttpClient for WinHttpClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        if self.pool.is_closed() {
            return;
        }
        let secure = req.origin.scheme.eq_ignore_ascii_case("https");
        let host = req
            .origin
            .host
            .trim_start_matches('[')
            .trim_end_matches(']');
        let target = request_target(&req.url);
        let connect = match self.pool.handles.connect(host, req.origin.port) {
            Ok(h) => h,
            Err(err) => {
                if !self.pool.is_closed() {
                    on_event(HopEvent::Failed(err));
                }
                return;
            }
        };

        let prepared = match prepare_upload(&req) {
            Ok(p) => p,
            Err(err) => {
                if !self.pool.is_closed() {
                    on_event(HopEvent::Failed(err));
                }
                return;
            }
        };
        let inline_body = prepared.inline_body;
        let upload_total = prepared.upload_total;
        let opt_len = prepared.opt_len;
        let total_len = prepared.total_len;
        let upload_io = prepared.upload_io;
        let extra_headers = prepared.extra_headers;
        let force_h1 = prepared.force_h1;

        let verb = to_wide(req.method.as_str());
        let object = to_wide(&target);
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let h_req = unsafe {
            WinHttpOpenRequest(
                connect.0 .0,
                verb.as_ptr(),
                object.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                flags,
            )
        };
        if h_req.is_null() {
            if !self.pool.is_closed() {
                on_event(HopEvent::Failed(winhttp_hop_error(unsafe {
                    GetLastError()
                })));
            }
            return;
        }

        if force_h1 {
            let h1_only: u32 = 0;
            let _ = unsafe {
                WinHttpSetOption(
                    h_req,
                    WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
                    (&raw const h1_only).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
            };
        }
        let disable: u32 =
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
        let _ = unsafe {
            WinHttpSetOption(
                h_req,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&raw const disable).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        if has_header(&req.headers, "accept-encoding") {
            let no_decomp: u32 = 0;
            let _ = unsafe {
                WinHttpSetOption(
                    h_req,
                    WINHTTP_OPTION_DECOMPRESSION,
                    (&raw const no_decomp).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
            };
        }
        if secure && self.pool.handles.test_root.is_some() {
            let sec_flags: u32 = SECURITY_FLAG_IGNORE_UNKNOWN_CA;
            let _ = unsafe {
                WinHttpSetOption(
                    h_req,
                    WINHTTP_OPTION_SECURITY_FLAGS,
                    (&raw const sec_flags).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
            };
        }

        for (name, value) in req.headers.iter().chain(extra_headers.iter()) {
            let line = to_wide(&format!("{name}: {value}\r\n"));
            let Some(len_u32) = u32::try_from(line.len().saturating_sub(1)).ok() else {
                unsafe { WinHttpCloseHandle(h_req) };
                if !self.pool.is_closed() {
                    on_event(HopEvent::Failed(HopError::new(
                        NetErrorKind::InvalidInput,
                        "HTTP header exceeds WinHTTP length limit.",
                    )));
                }
                return;
            };
            let ok = unsafe {
                WinHttpAddRequestHeaders(h_req, line.as_ptr(), len_u32, WINHTTP_ADDREQ_FLAG_ADD)
            };
            if ok == 0 {
                let err = winhttp_hop_error(unsafe { GetLastError() });
                unsafe { WinHttpCloseHandle(h_req) };
                if !self.pool.is_closed() {
                    on_event(HopEvent::Failed(err));
                }
                return;
            }
        }

        let (idle_ns, initial_deadline_ns) = match req.timeout {
            HopTimeout::Idle => {
                let ns = self.pool.idle_ms.max(1).saturating_mul(1_000_000);
                (ns, self.pool.now_ns().saturating_add(ns))
            }
            HopTimeout::None => (0, 0),
            HopTimeout::LimitMs(ms) => {
                let ns = ms.max(1).saturating_mul(1_000_000);
                (0, self.pool.now_ns().saturating_add(ns))
            }
        };
        let dest_io = match req.dest {
            HopDest::Stream => DestIo::Stream {
                credits: 1,
                pending_eof_chunk: None,
            },
            HopDest::File { path } => DestIo::File {
                path,
                staging: None,
            },
        };

        let state = Arc::new(RequestState {
            pool: self.pool.clone(),
            handles: self.pool.handles.clone(),
            _connect: connect,
            id,
            port: req.origin.port,
            writes: req.writes,
            head: req.method.as_str() == "HEAD",
            secure,
            report_progress: req.report_progress,
            upload_total,
            host_wide: to_wide(host),
            inline_body,
            handle: RequestHandle::new(h_req),
            on_event: Mutex::new(Some(on_event)),
            io: Mutex::new(TransferIo {
                send_ready: false,
                receive_started: false,
                headers_ready: false,
                read_in_flight: false,
                expected: None,
                received_bytes: 0,
                read_buf: Vec::new(),
                upload: upload_io,
                dest: dest_io,
            }),
            idle_ns,
            deadline_ns: AtomicU64::new(initial_deadline_ns),
            upload_sent: AtomicU64::new(0),
            last_progress_ns: AtomicU64::new(0),
            cancelled: AtomicBool::new(false),
            timed_out: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            sent_once: AtomicBool::new(false),
            body_done: AtomicBool::new(false),
            fresh_connect: AtomicBool::new(false),
            retried_write: AtomicBool::new(false),
            cert_checked: AtomicBool::new(false),
            cert_error: Mutex::new(None),
        });

        let prev = unsafe {
            WinHttpSetStatusCallback(
                h_req,
                status_callback,
                WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS,
                0,
            )
        };
        if prev == usize::MAX {
            let err = winhttp_hop_error(unsafe { GetLastError() });
            state.handle.close();
            if !self.pool.is_closed() {
                if let Some(cb) = state
                    .on_event
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    cb(HopEvent::Failed(err));
                }
            }
            return;
        }

        let ctx_ptr = Arc::into_raw(state.clone()) as usize;
        let opt_ok = unsafe {
            WinHttpSetOption(
                h_req,
                WINHTTP_OPTION_CONTEXT_VALUE,
                (&raw const ctx_ptr).cast(),
                std::mem::size_of::<usize>() as u32,
            )
        };
        if opt_ok == 0 {
            let err = winhttp_hop_error(unsafe { GetLastError() });
            unsafe { drop(Arc::from_raw(ctx_ptr as *const RequestState)) };
            state.handle.close();
            if !self.pool.is_closed() {
                if let Some(cb) = state
                    .on_event
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    cb(HopEvent::Failed(err));
                }
            }
            return;
        }

        // Hold a handle lease before publishing into `active.by_id` so concurrent `cancel(id)`
        // defers `WinHttpCloseHandle` until `WinHttpSendRequest` returns.
        let Some(send_lease) = state.handle.acquire() else {
            return;
        };
        let replaced = {
            let mut active = self.pool.active.lock().unwrap_or_else(|e| e.into_inner());
            if active.closed {
                drop(active);
                drop(send_lease);
                state.handle.close();
                return;
            }
            active.by_id.insert(id, state.clone())
        };
        if let Some(old) = replaced {
            old.cancel_now();
        }

        if initial_deadline_ns > 0 {
            self.pool
                .schedule_deadline(id, initial_deadline_ns, Arc::downgrade(&state));
        }

        let opt_ptr = if opt_len == 0 {
            ptr::null()
        } else {
            state.inline_body.as_ptr().cast()
        };
        let sent = unsafe {
            WinHttpSendRequest(
                send_lease.raw(),
                ptr::null(),
                0,
                opt_ptr,
                opt_len,
                total_len,
                ctx_ptr,
            )
        };
        let send_err = if sent == 0 {
            Some(unsafe { GetLastError() })
        } else {
            None
        };
        drop(send_lease);
        if let Some(code) = send_err {
            state.finish_with(HopEvent::Failed(winhttp_hop_error(code)));
        }
    }

    fn read_next(&self, id: u64) {
        let req = self
            .pool
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .get(&id)
            .cloned();
        let Some(req) = req else {
            return;
        };
        {
            let mut io = req.io.lock().unwrap_or_else(|e| e.into_inner());
            if let DestIo::Stream { credits, .. } = &mut io.dest {
                *credits = credits.saturating_add(1);
            }
        }
        req.resume_idle();
        req.pump_read();
    }

    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        let req = self
            .pool
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .get(&id)
            .cloned();
        let Some(req) = req else {
            return;
        };
        {
            let mut io = req.io.lock().unwrap_or_else(|e| e.into_inner());
            if let UploadIo::Stream {
                pending,
                queued_bytes,
                pending_wants,
                credit_outstanding,
                eof: stream_eof,
                ..
            } = &mut io.upload
            {
                let consumed = pending_wants.pop_front().unwrap_or(bytes.len());
                *credit_outstanding = credit_outstanding.saturating_sub(consumed);
                if !bytes.is_empty() {
                    *queued_bytes = queued_bytes.saturating_add(bytes.len());
                    pending.push_back(bytes);
                }
                if eof {
                    *stream_eof = true;
                }
            }
        }
        req.pump_write();
    }

    fn cancel(&self, id: u64) {
        let req = self
            .pool
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .by_id
            .remove(&id);
        if let Some(req) = req {
            req.cancel_now();
        }
    }
}

impl Drop for WinHttpClient {
    fn drop(&mut self) {
        let pending = {
            let mut active = self.pool.active.lock().unwrap_or_else(|e| e.into_inner());
            active.closed = true;
            std::mem::take(&mut active.by_id)
        };
        for (_, req) in pending {
            req.cancel_now();
        }
        {
            let mut ts = self
                .pool
                .timer_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ts.closed = true;
            self.pool.timer_cv.notify_all();
        }
        if let Some(handle) = self
            .pool
            .timer_thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if handle.thread().id() != thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

unsafe extern "system" fn status_callback(
    h_internet: Hinternet,
    dw_context: usize,
    status: u32,
    status_info: *mut c_void,
    status_info_len: u32,
) {
    if dw_context == 0 {
        return;
    }
    if status == WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING {
        let state = unsafe { Arc::from_raw(dw_context as *const RequestState) };
        if !state.cancelled.load(Ordering::Acquire) && !state.finished.load(Ordering::Acquire) {
            state.finish_with(HopEvent::Failed(map_error(&state, 0)));
        }
        drop(state);
        return;
    }
    // Hold our own strong reference across the callback so a concurrent or re-entrant
    // `finish_with -> WinHttpCloseHandle -> HANDLE_CLOSING` cannot free `RequestState`.
    let state: Arc<RequestState> = unsafe {
        Arc::increment_strong_count(dw_context as *const RequestState);
        Arc::from_raw(dw_context as *const RequestState)
    };

    match status {
        WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER
        | WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER => {
            state.fresh_connect.store(true, Ordering::Release);
            if state.writes && state.sent_once.load(Ordering::Acquire) {
                state.retried_write.store(true, Ordering::Release);
                state.finish_with(HopEvent::Failed(HopError::new(
                    NetErrorKind::NoConnection,
                    "Connection terminated unexpectedly",
                )));
            }
        }
        WINHTTP_CALLBACK_STATUS_SENDING_REQUEST => {
            state.touch_idle();
            if state.writes && state.body_done.load(Ordering::Acquire) {
                state.retried_write.store(true, Ordering::Release);
                state.finish_with(HopEvent::Failed(HopError::new(
                    NetErrorKind::NoConnection,
                    "Connection terminated unexpectedly",
                )));
                return;
            }
            if state.writes {
                state.sent_once.store(true, Ordering::Release);
            }
            if state.secure && !state.cert_checked.swap(true, Ordering::AcqRel) {
                if let Some(root) = &state.handles.test_root {
                    let needs_verify = state.fresh_connect.load(Ordering::Acquire)
                        || !root.host_verified(&state.host_wide, state.port);
                    if needs_verify {
                        if let Err(why) =
                            root.verify_request_cert(h_internet, &state.host_wide, state.port)
                        {
                            *state.cert_error.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(why.clone());
                            state.finish_with(HopEvent::Failed(HopError::new(
                                NetErrorKind::Tls,
                                why,
                            )));
                        }
                    }
                }
            }
        }
        WINHTTP_CALLBACK_STATUS_REQUEST_SENT => {
            state.touch_idle();
            if state.writes {
                state.sent_once.store(true, Ordering::Release);
            }
        }
        WINHTTP_CALLBACK_STATUS_RESPONSE_RECEIVED => {
            state.touch_idle();
        }
        WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => {
            state.touch_idle();
            if !state.inline_body.is_empty() {
                let n = state.inline_body.len() as u64;
                state.upload_sent.store(n, Ordering::Release);
                state.maybe_emit_progress(true, n, state.upload_total, true);
            }
            {
                let mut io = state.io.lock().unwrap_or_else(|e| e.into_inner());
                io.send_ready = true;
            }
            state.pump_write();
        }
        WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE => {
            state.touch_idle();
            let written = if !status_info.is_null() && status_info_len >= 4 {
                unsafe { *(status_info.cast::<u32>()) as u64 }
            } else {
                0
            };
            {
                let mut io = state.io.lock().unwrap_or_else(|e| e.into_inner());
                match &mut io.upload {
                    UploadIo::File {
                        write_in_flight, ..
                    }
                    | UploadIo::Stream {
                        write_in_flight, ..
                    } => *write_in_flight = false,
                    UploadIo::None => {}
                }
            }
            if written > 0 {
                let total_sent = state.upload_sent.fetch_add(written, Ordering::AcqRel) + written;
                state.maybe_emit_progress(true, total_sent, state.upload_total, false);
            }
            state.pump_write();
        }
        WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => {
            state.touch_idle();
            if state.cancelled.load(Ordering::Acquire) || state.timed_out.load(Ordering::Acquire) {
                return;
            }
            let status_code = match query_status_code(h_internet) {
                Ok(code) => code,
                Err(err) => {
                    state.finish_with(HopEvent::Failed(err));
                    return;
                }
            };
            let headers = match query_raw_headers(h_internet) {
                Ok(h) => h,
                Err(err) => {
                    state.finish_with(HopEvent::Failed(err));
                    return;
                }
            };
            let expected = (!state.head)
                .then(|| declared_length(status_code, &headers))
                .flatten();

            // Emit `Head` before enabling reads or creating files on disk so a rejected or
            // redirected response never races a `Chunk` ahead of `Head` or clobbers `path`.
            state.emit(HopEvent::Head {
                status: status_code,
                headers,
            });
            if state.cancelled.load(Ordering::Acquire) || state.finished.load(Ordering::Acquire) {
                return;
            }

            let mut skip_file = false;
            let mut file_err: Option<String> = None;
            {
                let mut io = state.io.lock().unwrap_or_else(|e| e.into_inner());
                io.expected = expected;
                io.headers_ready = true;
                if let DestIo::File { path, staging } = &mut io.dest {
                    if !(200..300).contains(&status_code) {
                        skip_file = true;
                    } else if state.head || expected == Some(0) {
                        match write_empty_file(path, state.id) {
                            Ok(_) => skip_file = true,
                            Err(why) => file_err = Some(why),
                        }
                    } else {
                        match StagingFile::create(path, state.id) {
                            Ok(sf) => *staging = Some(sf),
                            Err(why) => file_err = Some(why),
                        }
                    }
                }
            }
            if let Some(why) = file_err {
                state.finish_with(HopEvent::Failed(HopError::new(NetErrorKind::Other, why)));
                return;
            }
            if skip_file {
                state.finish_with(HopEvent::FileDone { bytes_written: 0 });
                return;
            }
            state.pump_read();
        }
        WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE => {
            state.touch_idle();
            if state.cancelled.load(Ordering::Acquire) || state.timed_out.load(Ordering::Acquire) {
                return;
            }
            let avail = if !status_info.is_null() {
                unsafe { *(status_info.cast::<u32>()) }
            } else {
                0
            };
            if avail == 0 {
                state.finish_eof();
                return;
            }
            let want = (avail as usize).min(STREAM_READ_BYTES);
            let buf_ptr = {
                let mut io = state.io.lock().unwrap_or_else(|e| e.into_inner());
                if io.read_buf.len() < want {
                    io.read_buf.resize(want.max(READ_CHUNK_BYTES), 0);
                }
                io.read_buf.as_mut_ptr()
            };
            let Some(lease) = state.handle.acquire() else {
                return;
            };
            let ok = unsafe {
                WinHttpReadData(lease.raw(), buf_ptr.cast(), want as u32, ptr::null_mut())
            };
            let err = if ok == 0 {
                Some(unsafe { GetLastError() })
            } else {
                None
            };
            drop(lease);
            if let Some(code) = err {
                state.finish_with(HopEvent::Failed(map_error(&state, code)));
            }
        }
        WINHTTP_CALLBACK_STATUS_READ_COMPLETE => {
            state.touch_idle();
            if state.cancelled.load(Ordering::Acquire) || state.timed_out.load(Ordering::Acquire) {
                return;
            }
            let read = status_info_len as usize;
            if read == 0 {
                state.finish_eof();
                return;
            }

            let mut chunk_to_emit: Option<Vec<u8>> = None;
            let mut file_progress: Option<(u64, Option<u64>)> = None;
            let mut pause_idle = false;
            let mut write_err: Option<String> = None;
            let mut keep_reading = false;
            {
                let mut io_guard = state.io.lock().unwrap_or_else(|e| e.into_inner());
                let io = &mut *io_guard;
                // Keep `io.read_in_flight = true` across `emit(Chunk)` so concurrent `read_next`
                // cannot overlap a read and deliver Chunk N+1 ahead of Chunk N.
                io.received_bytes = io.received_bytes.saturating_add(read as u64);
                let grow = read == io.read_buf.len() && io.read_buf.len() < STREAM_READ_BYTES;
                let expected = io.expected;
                let received = io.received_bytes;
                let read_slice = &io.read_buf[..read];
                let slice_copy = match &mut io.dest {
                    DestIo::File { staging, .. } => {
                        if let Some(sf) = staging.as_mut() {
                            if let Err(why) = sf.write_chunk(read_slice) {
                                write_err = Some(why);
                            } else {
                                file_progress = Some((received, expected));
                                keep_reading = true;
                            }
                        }
                        None
                    }
                    DestIo::Stream { .. } => Some(read_slice.to_vec()),
                };
                if let Some(mut bytes) = slice_copy {
                    if let DestIo::Stream {
                        credits,
                        pending_eof_chunk,
                    } = &mut io.dest
                    {
                        if let Some(mut prev) = pending_eof_chunk.take() {
                            prev.extend_from_slice(&bytes);
                            bytes = prev;
                        }
                        if expected == Some(received) {
                            *pending_eof_chunk = Some(bytes);
                            keep_reading = true;
                        } else {
                            *credits = credits.saturating_sub(1);
                            pause_idle = *credits == 0;
                            chunk_to_emit = Some(bytes);
                        }
                    }
                }
                if grow {
                    let next = (io.read_buf.len() * 4).min(STREAM_READ_BYTES);
                    io.read_buf.resize(next, 0);
                }
            }

            if let Some(why) = write_err {
                state.finish_with(HopEvent::Failed(HopError::new(NetErrorKind::Other, why)));
                return;
            }
            if let Some((done, total)) = file_progress {
                state.maybe_emit_progress(false, done, total, false);
            }
            if let Some(bytes) = chunk_to_emit {
                if pause_idle {
                    state.pause_idle();
                }
                state.emit(HopEvent::Chunk { bytes, done: false });
            }
            if state.cancelled.load(Ordering::Acquire) || state.finished.load(Ordering::Acquire) {
                return;
            }
            {
                let mut io = state.io.lock().unwrap_or_else(|e| e.into_inner());
                io.read_in_flight = false;
                if matches!(io.dest, DestIo::Stream { credits, .. } if credits > 0) {
                    keep_reading = true;
                }
            }
            if keep_reading {
                state.pump_read();
            }
        }
        WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => {
            let err = if !status_info.is_null() {
                unsafe { (*status_info.cast::<WinHttpAsyncResult>()).error }
            } else {
                0
            };
            state.finish_with(HopEvent::Failed(map_error(&state, err)));
        }
        _ => {}
    }
}

fn map_error(state: &RequestState, code: u32) -> HopError {
    if state.timed_out.load(Ordering::Acquire) || code == ERROR_WINHTTP_TIMEOUT {
        return HopError::new(NetErrorKind::Timeout, "The request timed out.");
    }
    if let Some(why) = state
        .cert_error
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return HopError::new(NetErrorKind::Tls, why);
    }
    if state.retried_write.load(Ordering::Acquire) {
        return HopError::new(
            NetErrorKind::NoConnection,
            "Connection terminated unexpectedly",
        );
    }
    winhttp_hop_error(code)
}
