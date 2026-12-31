//! Pooled streaming `URLSession` HTTP transport and background transfer manager for compiled app
//! code on Apple hosts (LLP 1279, step 2 & step 5b).
//!
//! Each opened library owns one `LibraryHttpPool` (`URLSession`) closed when that opening or the
//! session ends (P12). Redirects are refused in Swift and handled by `services/http`.

use crate::http_cookies::split_cookies;
use exact_service_http::{
    b64_decode, AsyncHttpClient, BackgroundTransferBackend, HopBody, HopDest, HopError, HopEvent,
    HopRequest, HopTimeout, NetErrorKind, OnHopEvent, OnTransferUpdate, TransferDirection,
    TransferEventKind, TransferInfo, TransferOpError, TransferSpec, TransferState, TransferUpdate,
};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    sync::{Arc, Mutex},
};

const EV_HEAD: u8 = 1;
const EV_CHUNK: u8 = 2;
const EV_BODY_WANT: u8 = 3;
const EV_FILE_DONE: u8 = 4;
const EV_FAILED: u8 = 5;
const EV_PROGRESS: u8 = 6;

const FLAG_REPORT_PROGRESS: u8 = 0x80;

const BODY_NONE: u8 = 0;
const BODY_BYTES: u8 = 1;
const BODY_STREAM: u8 = 2;
const BODY_FILE: u8 = 3;

const DEST_STREAM: u8 = 0;
const DEST_FILE: u8 = 1;

pub type OnHttpEvent = unsafe extern "C" fn(*mut c_void, u64, u8, u16, *const u8, usize, u64);
pub type Release = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactLibraryHttpHooks {
    pub open: unsafe extern "C" fn(*mut c_void, OnHttpEvent, Release) -> *mut c_void,
    pub start: unsafe extern "C" fn(
        *mut c_void,
        u64,
        *const u8,
        usize,
        u8,
        *const u8,
        usize,
        u64,
        i64,
        u8,
        *const u8,
        usize,
        u8,
        u64,
    ),
    pub read_next: unsafe extern "C" fn(*mut c_void, u64),
    pub push_body: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize, bool),
    pub cancel: unsafe extern "C" fn(*mut c_void, u64),
    pub close: unsafe extern "C" fn(*mut c_void),
}

pub type TransferOutCb = unsafe extern "C" fn(*mut c_void, bool, *const u8, usize);
pub type TransferUpdateCb = unsafe extern "C" fn(*mut c_void, *const u8, usize);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ExactLibraryTransferHooks {
    pub open: unsafe extern "C" fn(
        *const u8,
        usize,
        *const u8,
        usize,
        *mut c_void,
        TransferUpdateCb,
        Release,
    ) -> *mut c_void,
    pub start: unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void, TransferOutCb),
    pub list: unsafe extern "C" fn(*mut c_void, *mut c_void, TransferOutCb),
    pub status: unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void, TransferOutCb),
    pub cancel: unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool,
    pub forget: unsafe extern "C" fn(*mut c_void, *const u8, usize) -> bool,
    pub close: unsafe extern "C" fn(*mut c_void),
}

#[derive(Clone, Copy)]
pub(crate) struct Hooks {
    pub(crate) http: ExactLibraryHttpHooks,
    pub(crate) transfers: Option<ExactLibraryTransferHooks>,
}

struct PoolState {
    pending: Mutex<BTreeMap<u64, OnHopEvent>>,
}

struct ApplePooledClient {
    pool: *mut c_void,
    hooks: ExactLibraryHttpHooks,
    state: Arc<PoolState>,
}

// SAFETY: `LibraryHttpPool` is thread-safe (`@unchecked Sendable` with internal `NSLock`).
unsafe impl Send for ApplePooledClient {}
unsafe impl Sync for ApplePooledClient {}

impl Hooks {
    pub(crate) fn open_client(&self) -> Result<Arc<dyn AsyncHttpClient>, String> {
        open_client_from_hooks(self.http)
    }
}

pub(crate) fn open_client_from_hooks(
    hooks: ExactLibraryHttpHooks,
) -> Result<Arc<dyn AsyncHttpClient>, String> {
    let state = Arc::new(PoolState {
        pending: Mutex::default(),
    });
    let ctx = Arc::into_raw(state.clone()).cast_mut().cast::<c_void>();
    // SAFETY: `ctx` is released once inside `release_pool` when `URLSession` finishes
    // invalidating (after its final delegate callback).
    let pool = unsafe { (hooks.open)(ctx, on_http_event, release_pool) };
    if pool.is_null() {
        // SAFETY: Swift did not retain `ctx`.
        unsafe { drop(Arc::from_raw(ctx.cast::<PoolState>())) };
        return Err("the Apple HTTP pool could not open".into());
    }
    Ok(Arc::new(ApplePooledClient { pool, hooks, state }))
}

impl AsyncHttpClient for ApplePooledClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        self.state
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, on_event);
        let head = encode_head(&req.url, req.method.as_str(), &req.headers);
        let (body_kind, body_slice, body_start, body_len_opt): (u8, &[u8], u64, i64) =
            match &req.body {
                HopBody::Empty => (BODY_NONE, &[], 0, -1),
                HopBody::Bytes(b) => (BODY_BYTES, b, 0, -1),
                HopBody::Stream { length } => (
                    BODY_STREAM,
                    &[],
                    0,
                    length.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX)),
                ),
                HopBody::File {
                    path,
                    start,
                    length,
                } => (
                    BODY_FILE,
                    path.as_bytes(),
                    *start,
                    length.map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX)),
                ),
            };
        let (dest_kind, dest_slice): (u8, &[u8]) = match &req.dest {
            HopDest::Stream => (DEST_STREAM, &[]),
            HopDest::File { path } => (DEST_FILE, path.as_bytes()),
        };
        let (mut timeout_kind, timeout_ms) = match req.timeout {
            HopTimeout::Idle => (0u8, 0u64),
            HopTimeout::None => (1u8, 0u64),
            HopTimeout::LimitMs(ms) => (2u8, ms),
        };
        if req.report_progress {
            timeout_kind |= FLAG_REPORT_PROGRESS;
        }
        // SAFETY: `self.pool` stays valid until `Drop::drop` calls `close`; slices are borrowed
        // only during `start`.
        unsafe {
            (self.hooks.start)(
                self.pool,
                id,
                head.as_ptr(),
                head.len(),
                body_kind,
                body_slice.as_ptr(),
                body_slice.len(),
                body_start,
                body_len_opt,
                dest_kind,
                dest_slice.as_ptr(),
                dest_slice.len(),
                timeout_kind,
                timeout_ms,
            );
        }
    }

    fn read_next(&self, id: u64) {
        // SAFETY: `self.pool` stays valid until `Drop::drop`.
        unsafe { (self.hooks.read_next)(self.pool, id) };
    }

    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        // SAFETY: `self.pool` stays valid until `Drop::drop`; `bytes` is copied by Swift.
        unsafe { (self.hooks.push_body)(self.pool, id, bytes.as_ptr(), bytes.len(), eof) };
    }

    fn cancel(&self, id: u64) {
        self.state
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        // SAFETY: `self.pool` stays valid until `Drop::drop`.
        unsafe { (self.hooks.cancel)(self.pool, id) };
    }
}

impl Drop for ApplePooledClient {
    fn drop(&mut self) {
        self.state
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        // SAFETY: Transfers ownership of `self.pool` back to Swift, which invalidates the session
        // and calls `release_pool` once no delegate callbacks can still run.
        unsafe { (self.hooks.close)(self.pool) };
    }
}

unsafe extern "C" fn on_http_event(
    ctx: *mut c_void,
    id: u64,
    kind: u8,
    status: u16,
    data_ptr: *const u8,
    data_len: usize,
    extra: u64,
) {
    if ctx.is_null() {
        return;
    }
    let state = unsafe { &*ctx.cast::<PoolState>() };
    let data = if data_ptr.is_null() || data_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len) }
    };
    let terminal = matches!(kind, EV_FILE_DONE | EV_FAILED) || (kind == EV_CHUNK && extra != 0);
    let sink = {
        let mut pending = state.pending.lock().unwrap_or_else(|e| e.into_inner());
        if terminal {
            pending.remove(&id)
        } else {
            pending.get(&id).cloned()
        }
    };
    let Some(sink) = sink else { return };
    match kind {
        EV_HEAD => match decode_headers(data) {
            Ok(headers) => sink(HopEvent::Head { status, headers }),
            Err(why) => {
                state
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                sink(HopEvent::Failed(HopError::new(NetErrorKind::Protocol, why)));
            }
        },
        EV_CHUNK => sink(HopEvent::Chunk {
            bytes: data.to_vec(),
            done: extra != 0,
        }),
        EV_BODY_WANT => sink(HopEvent::BodyWant {
            max_bytes: extra as usize,
        }),
        EV_PROGRESS => {
            let bytes_total = if data.len() == 8 {
                Some(u64::from_le_bytes(data.try_into().unwrap()))
            } else {
                None
            };
            sink(HopEvent::Progress {
                upload: status == 0,
                bytes_done: extra,
                bytes_total,
            });
        }
        EV_FILE_DONE => sink(HopEvent::FileDone {
            bytes_written: extra,
        }),
        EV_FAILED => sink(HopEvent::Failed(HopError::new(
            NetErrorKind::from_u8(status as u8),
            String::from_utf8_lossy(data).into_owned(),
        ))),
        _ => {}
    }
}

unsafe extern "C" fn release_pool(ctx: *mut c_void) {
    if !ctx.is_null() {
        unsafe { drop(Arc::from_raw(ctx.cast::<PoolState>())) };
    }
}

// MARK: - Background transfer backend backed by `LibraryBackgroundTransferManager`

struct TransferListenerState {
    listener: Mutex<Option<OnTransferUpdate>>,
}

pub(crate) struct AppleTransferBackend {
    mgr: *mut c_void,
    hooks: ExactLibraryTransferHooks,
    state: Arc<TransferListenerState>,
}

// SAFETY: `LibraryBackgroundTransferManager` synchronizes all state internally behind `NSLock`.
unsafe impl Send for AppleTransferBackend {}
unsafe impl Sync for AppleTransferBackend {}

impl AppleTransferBackend {
    pub(crate) fn open(
        hooks: ExactLibraryTransferHooks,
        identifier: &str,
        store_dir: &str,
    ) -> Result<Arc<Self>, String> {
        let state = Arc::new(TransferListenerState {
            listener: Mutex::new(None),
        });
        let ctx = Arc::into_raw(state.clone()).cast_mut().cast::<c_void>();
        let mgr = unsafe {
            (hooks.open)(
                identifier.as_ptr(),
                identifier.len(),
                store_dir.as_ptr(),
                store_dir.len(),
                ctx,
                on_transfer_update,
                release_transfer_state,
            )
        };
        if mgr.is_null() {
            unsafe { drop(Arc::from_raw(ctx.cast::<TransferListenerState>())) };
            return Err("Apple background transfer manager could not open".into());
        }
        Ok(Arc::new(Self { mgr, hooks, state }))
    }
}

impl Drop for AppleTransferBackend {
    fn drop(&mut self) {
        *self
            .state
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        unsafe { (self.hooks.close)(self.mgr) };
    }
}

struct SyncOut(Result<Vec<u8>, String>);

unsafe extern "C" fn capture_sync_out(ctx: *mut c_void, ok: bool, ptr: *const u8, len: usize) {
    let slot = unsafe { &mut *ctx.cast::<Option<SyncOut>>() };
    let bytes = if ptr.is_null() || len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec()
    };
    *slot = Some(SyncOut(if ok {
        Ok(bytes)
    } else {
        Err(String::from_utf8_lossy(&bytes).into_owned())
    }));
}

impl BackgroundTransferBackend for AppleTransferBackend {
    fn set_listener(&self, on_update: OnTransferUpdate) {
        *self
            .state
            .listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(on_update);
    }

    fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
        let mut buf = Vec::new();
        push_str(&mut buf, &spec.id);
        push_str(&mut buf, spec.direction.as_str());
        push_str(&mut buf, spec.method.as_str());
        push_str(&mut buf, &spec.url);
        push_str(&mut buf, &spec.file_path);
        buf.extend_from_slice(&(spec.headers.len() as u32).to_le_bytes());
        for (k, v) in &spec.headers {
            push_str(&mut buf, k);
            push_str(&mut buf, v);
        }
        let mut out: Option<SyncOut> = None;
        unsafe {
            (self.hooks.start)(
                self.mgr,
                buf.as_ptr(),
                buf.len(),
                (&mut out as *mut Option<SyncOut>).cast(),
                capture_sync_out,
            );
        }
        let bytes = out
            .ok_or_else(|| TransferOpError::transfer("no response from Apple background transfer"))?
            .0
            .map_err(decode_transfer_op_error)?;
        parse_transfer_info_json(&bytes).map_err(TransferOpError::transfer)
    }

    fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
        let mut out: Option<SyncOut> = None;
        unsafe {
            (self.hooks.list)(
                self.mgr,
                (&mut out as *mut Option<SyncOut>).cast(),
                capture_sync_out,
            );
        }
        let bytes = out
            .ok_or_else(|| TransferOpError::transfer("no response from Apple transfer list"))?
            .0
            .map_err(decode_transfer_op_error)?;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
            .map_err(|e| TransferOpError::transfer(format!("bad transfer list json: {e}")))?;
        rows.iter()
            .map(parse_transfer_value)
            .collect::<Result<_, _>>()
            .map_err(TransferOpError::transfer)
    }

    fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
        let mut out: Option<SyncOut> = None;
        unsafe {
            (self.hooks.status)(
                self.mgr,
                id.as_ptr(),
                id.len(),
                (&mut out as *mut Option<SyncOut>).cast(),
                capture_sync_out,
            );
        }
        let bytes = out
            .ok_or_else(|| TransferOpError::transfer("no response from Apple transfer status"))?
            .0
            .map_err(decode_transfer_op_error)?;
        if bytes.is_empty() {
            Ok(None)
        } else {
            Ok(Some(
                parse_transfer_info_json(&bytes).map_err(TransferOpError::transfer)?,
            ))
        }
    }

    fn cancel(&self, id: &str) -> Result<bool, TransferOpError> {
        Ok(unsafe { (self.hooks.cancel)(self.mgr, id.as_ptr(), id.len()) })
    }

    fn forget(&self, id: &str) -> Result<bool, TransferOpError> {
        Ok(unsafe { (self.hooks.forget)(self.mgr, id.as_ptr(), id.len()) })
    }
}

fn decode_transfer_op_error(msg: String) -> TransferOpError {
    if let Some(rest) = msg.strip_prefix("E_ALREADY_RUNNING:") {
        TransferOpError::new(exact_service_http::ERR_ALREADY_RUNNING, rest)
    } else if let Some(rest) = msg.strip_prefix("E_INVALID:") {
        TransferOpError::invalid(rest)
    } else {
        TransferOpError::transfer(msg)
    }
}

unsafe extern "C" fn on_transfer_update(ctx: *mut c_void, ptr: *const u8, len: usize) {
    if ctx.is_null() || ptr.is_null() || len == 0 {
        return;
    }
    let state = unsafe { &*ctx.cast::<TransferListenerState>() };
    let listener = state
        .listener
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(listener) = listener else { return };
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(slice) else {
        return;
    };
    let Some(id) = v["id"].as_str().map(str::to_owned) else {
        return;
    };
    let kind = match v["kind"].as_str() {
        Some("progress") => TransferEventKind::Progress,
        Some("completed") => TransferEventKind::Completed,
        Some("failed") => TransferEventKind::Failed,
        Some("cancelled") => TransferEventKind::Cancelled,
        _ => return,
    };
    let update = TransferUpdate {
        id,
        kind,
        bytes_done: v["bytesDone"].as_u64().unwrap_or(0),
        bytes_total: v["bytesTotal"].as_u64(),
        status: v["status"].as_u64().and_then(|n| u16::try_from(n).ok()),
        error: v["error"].as_str().map(str::to_owned),
        response_headers: parse_response_headers(&v["responseHeaders"]),
        response_body: v["responseBodyBase64"].as_str().and_then(b64_decode),
    };
    listener(update);
}

unsafe extern "C" fn release_transfer_state(ctx: *mut c_void) {
    if !ctx.is_null() {
        unsafe { drop(Arc::from_raw(ctx.cast::<TransferListenerState>())) };
    }
}

fn parse_response_headers(v: &serde_json::Value) -> Vec<(String, String)> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|row| {
            let pair = row.as_array()?;
            Some((
                pair.first()?.as_str()?.to_owned(),
                pair.get(1)?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

fn parse_transfer_info_json(bytes: &[u8]) -> Result<TransferInfo, String> {
    let val: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("bad transfer json: {e}"))?;
    parse_transfer_value(&val)
}

fn parse_transfer_value(v: &serde_json::Value) -> Result<TransferInfo, String> {
    Ok(TransferInfo {
        id: v["id"].as_str().ok_or("missing transfer id")?.to_owned(),
        direction: TransferDirection::parse(v["direction"].as_str().unwrap_or("download"))
            .unwrap_or(TransferDirection::Download),
        url: v["url"].as_str().unwrap_or("").to_owned(),
        file_path: v["filePath"].as_str().unwrap_or("").to_owned(),
        state: TransferState::parse(v["state"].as_str().unwrap_or("running"))
            .unwrap_or(TransferState::Running),
        bytes_done: v["bytesDone"].as_u64().unwrap_or(0),
        bytes_total: v["bytesTotal"].as_u64(),
        status: v["status"].as_u64().and_then(|n| u16::try_from(n).ok()),
        error: v["error"].as_str().map(str::to_owned),
        response_headers: parse_response_headers(&v["responseHeaders"]),
        response_body: v["responseBodyBase64"].as_str().and_then(b64_decode),
    })
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn encode_head(url: &str, method: &str, headers: &[(String, String)]) -> Vec<u8> {
    let mut cap = 12 + url.len() + method.len();
    for (k, v) in headers {
        cap += 8 + k.len() + v.len();
    }
    let mut out = Vec::with_capacity(cap);
    push_str(&mut out, url);
    push_str(&mut out, method);
    out.extend_from_slice(&(headers.len() as u32).to_le_bytes());
    for (k, v) in headers {
        push_str(&mut out, k);
        push_str(&mut out, v);
    }
    out
}

pub(crate) fn decode_headers(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Result<usize, String> {
        let slice = bytes
            .get(*at..*at + 4)
            .ok_or_else(|| "truncated response headers".to_owned())?;
        *at += 4;
        Ok(u32::from_le_bytes(slice.try_into().unwrap()) as usize)
    };
    let read_str = |at: &mut usize| -> Result<&str, String> {
        let len = read_u32(at)?;
        let slice = bytes
            .get(*at..*at + len)
            .ok_or_else(|| "truncated response header field".to_owned())?;
        *at += len;
        std::str::from_utf8(slice).map_err(|_| "invalid UTF-8 in response header".to_owned())
    };
    let count = read_u32(&mut at)?;
    let mut pairs = Vec::with_capacity(count);
    for _ in 0..count {
        let name = read_str(&mut at)?;
        let value = read_str(&mut at)?;
        if name.eq_ignore_ascii_case("set-cookie") {
            for cookie in split_cookies(value) {
                pairs.push((name.to_owned(), cookie.to_owned()));
            }
        } else {
            pairs.push((name.to_owned(), value.to_owned()));
        }
    }
    if at != bytes.len() {
        return Err("trailing bytes in response headers".into());
    }
    Ok(pairs)
}

/// Headless background wake entry point invoked from iOS
/// `AppDelegate.application(_:handleEventsForBackgroundURLSession:completionHandler:)` when the
/// system cold-launches the app in the background for a finished transfer (LLP 1279 step 5b, P9).
///
/// Opens every compiled library against the active `AppleTransferBackend` for `identifier` so
/// listeners receive delivered transfer events, invokes any exported `onBackgroundTransfer` /
/// `on_background_transfer` source within `timeout_ms`, and closes cleanly. Returns `0` on
/// success, `1` on failure or timeout, `2` on invalid input.
///
/// # Safety
/// `libraries`, `http_hooks`, and `transfer_hooks` must point to valid ABI tables for the call.
#[cfg(all(exact_app_library, exact_app_http))]
#[no_mangle]
pub unsafe extern "C" fn exact_library_transfer_wake(
    libraries: *const exact_library_session::AppLibraries,
    http_hooks: *const ExactLibraryHttpHooks,
    transfer_hooks: *const ExactLibraryTransferHooks,
    identifier: *const u8,
    identifier_len: usize,
    data_dir: *const u8,
    data_dir_len: usize,
    timeout_ms: u64,
) -> i32 {
    let (Some(app), Some(http), Some(transfers_hooks)) = (
        libraries.as_ref(),
        http_hooks.as_ref(),
        transfer_hooks.as_ref(),
    ) else {
        return 2;
    };
    let read_str = |ptr: *const u8, len: usize| -> String {
        if ptr.is_null() || len == 0 {
            String::new()
        } else {
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf8_lossy(slice).into_owned()
        }
    };
    let id_str = read_str(identifier, identifier_len);
    let data_str = read_str(data_dir, data_dir_len);
    let store_dir = if data_str.is_empty() {
        String::new()
    } else {
        std::path::Path::new(&data_str)
            .join("exact-transfers")
            .to_string_lossy()
            .into_owned()
    };
    let file_root = if data_str.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(&data_str).join("private"))
    };
    let Ok(backend) = AppleTransferBackend::open(*transfers_hooks, &id_str, &store_dir) else {
        return 1;
    };
    let backend: Arc<dyn BackgroundTransferBackend> = backend;
    let http = *http;
    let Ok(grants) = app.grants_str() else {
        return 2;
    };
    let budget = std::time::Duration::from_millis(timeout_ms.clamp(100, 25_000));
    let mut ran_handler = false;
    for candidate in ["onBackgroundTransfer", "on_background_transfer"] {
        let Ok((lib, _)) = app.open_source(&exact_library_session::abi::Platform::NONE, candidate)
        else {
            continue;
        };
        ran_handler = true;
        let Ok((make_net, _closes)) = exact_library_session::network::Network::new_with_options(
            grants,
            Arc::new(move || open_client_from_hooks(http)),
            file_root.clone(),
            Some(backend.clone()),
        ) else {
            return 1;
        };
        let carrier = exact_library_session::Carrier::start(lib, make_net);
        let (tx, rx) = std::sync::mpsc::channel();
        let args = exact_plan::Value::list(Vec::new()).to_bytes();
        let call_id = carrier.ask(candidate, args, Vec::new(), move |answer| {
            let _ = tx.send(answer);
        });
        match rx.recv_timeout(budget) {
            Ok(Ok(_)) => carrier.close(),
            Ok(Err(_)) | Err(_) => {
                carrier.drop_call(call_id);
                drop(carrier);
                return 1;
            }
        }
        break;
    }
    if !ran_handler {
        // Reconcile the store and wait briefly for queued URLSession delegate updates to land.
        let _ = backend.list();
    }
    0
}

#[cfg(all(test, target_os = "macos", exact_app_sockets))]
#[path = "library_http_bench.rs"]
mod bench;
#[cfg(all(test, target_os = "macos"))]
#[path = "library_http_repair_tests.rs"]
mod repair_tests;
#[cfg(all(test, target_os = "macos"))]
#[path = "library_http_tests.rs"]
mod tests;
