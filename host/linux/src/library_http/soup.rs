//! Pooled streaming `libsoup-3.0` HTTP client for compiled app code on Linux (LLP 1279, step 2
//! & step 5b).
//!
//! Each opened library owns one dedicated `GMainContext` + `GMainLoop` + `SoupSession` on a single
//! thread, aborted and joined when that opening closes (P12: no process-wide mutable state).
//! Loaded once via `dlopen` (`OnceLock`) so builds need no `libsoup-3.0-dev` headers and apps that
//! send nothing link none of it (P9). All external commands queue through a `Mutex<VecDeque>` +
//! deferred `g_idle_source_new` (never synchronous GLib re-entrancy), and `WorkerState` is
//! `RefCell`-checked and dropped before every `on_event` invocation so re-entrant callers cannot
//! alias or use-after-free live hops.

use super::soup_ffi::*;
use super::soup_upload::{
    attach_request_body, DestMode, UploadFeeder, PROGRESS_MIN_BYTES, PROGRESS_MIN_INTERVAL,
    UPLOAD_CHUNK_BYTES,
};
use super::staging::{declared_length, write_empty_file, StagingFile};
use exact_service_http::{
    AsyncHttpClient, HopDest, HopError, HopEvent, HopRequest, HopTimeout, NetErrorKind, OnHopEvent,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    ffi::{c_char, c_int, c_ulong, c_void, CString},
    path::Path,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Instant,
};

const DEFAULT_IDLE_MS: u64 = 60_000;
const INITIAL_READ_BUF: usize = 8 * 1024;
const STREAM_READ_BUF: usize = 256 * 1024;
const MAX_CONNS: u32 = 4096;

/// Owned `GCancellable*` safe to cancel and unref from any thread.
struct Cancellable {
    raw: *mut c_void,
    api: SoupApi,
}

unsafe impl Send for Cancellable {}
unsafe impl Sync for Cancellable {}

impl Cancellable {
    fn cancel(&self) {
        unsafe { (self.api.g_cancellable_cancel)(self.raw) };
    }
}

impl Drop for Cancellable {
    fn drop(&mut self) {
        unsafe { (self.api.g_object_unref)(self.raw) };
    }
}

struct SendPtr(*mut c_void);
unsafe impl Send for SendPtr {}
unsafe impl Sync for SendPtr {}

struct ActiveMap {
    closed: bool,
    handles: BTreeMap<u64, Cancellable>,
}

enum SoupCmd {
    Start {
        id: u64,
        req: HopRequest,
        on_event: OnHopEvent,
        cancellable: SendPtr,
    },
    ReadNext(u64),
    PushBody {
        id: u64,
        bytes: Vec<u8>,
        eof: bool,
    },
    Cancel(u64),
    Quit,
}

struct Shared {
    api: SoupApi,
    ctx: SendPtr,
    session: SendPtr,
    main_loop: SendPtr,
    worker: SendPtr,
    idle_ms: u64,
    active: Mutex<ActiveMap>,
    cmds: Mutex<VecDeque<SoupCmd>>,
    drain_scheduled: AtomicBool,
    loop_alive: AtomicBool,
}

impl Shared {
    fn enqueue_cmd(self: &Arc<Self>, cmd: SoupCmd) {
        self.cmds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back(cmd);
        // Attach a GLib idle source to defer command draining to the next GMainLoop turn (never
        // running synchronously on the calling stack even when called inside `on_event`).
        if self
            .drain_scheduled
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let api = self.api;
            let src = unsafe { (api.g_idle_source_new)() };
            let ptr = Box::into_raw(Box::new(self.clone())).cast();
            unsafe {
                (api.g_source_set_callback)(
                    src,
                    Some(run_drain_cmds),
                    ptr,
                    Some(destroy_box::<Arc<Shared>>),
                );
                (api.g_source_attach)(src, self.ctx.0);
                (api.g_source_unref)(src);
            }
        }
    }

    fn is_live(&self, id: u64) -> bool {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        !active.closed && active.handles.contains_key(&id)
    }

    fn finish_remove(&self, id: u64) -> bool {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        !active.closed && active.handles.remove(&id).is_some()
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // Free any unconsumed StartCmd cancellables if the loop already exited.
        let leftover = std::mem::take(&mut *self.cmds.lock().unwrap_or_else(|e| e.into_inner()));
        for cmd in leftover {
            if let SoupCmd::Start { cancellable, .. } = cmd {
                if !cancellable.0.is_null() {
                    unsafe { (self.api.g_object_unref)(cancellable.0) };
                }
            }
        }
        unsafe { (self.api.g_main_context_unref)(self.ctx.0) };
    }
}

/// Worker-thread-exclusive table of live hops (borrow-checked via `RefCell`).
struct WorkerState {
    inflight: BTreeMap<u64, InFlight>,
    draining: bool,
}

impl WorkerState {
    fn clear_all(&mut self, api: SoupApi) {
        let entries = std::mem::take(&mut self.inflight);
        for (_, mut item) in entries {
            item.cleanup(api);
        }
    }
}

/// One opened library's pooled streaming `libsoup-3.0` client.
pub struct SoupClient {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Opens a pooled `libsoup-3.0` client with system proxy and system certificate settings.
pub fn open_client() -> Result<Arc<dyn AsyncHttpClient>, String> {
    open_with_options(None, DEFAULT_IDLE_MS).map(|c| c as Arc<dyn AsyncHttpClient>)
}

/// Opens a pooled `libsoup-3.0` client with optional custom anchor PEM (tests/benchmarks only)
/// and configurable idle silence timeout.
pub fn open_with_options(ca_pem: Option<&Path>, idle_ms: u64) -> Result<Arc<SoupClient>, String> {
    let api = SoupApi::load()?;
    let ca_cstr = ca_pem
        .map(|p| CString::new(p.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string()))
        .transpose()?;

    let (ready_tx, ready_rx) = mpsc::channel::<Result<Arc<Shared>, String>>();
    let worker = thread::Builder::new()
        .name("exact-soup-http".into())
        .spawn(move || {
            block_sigpipe_on_current_thread();
            let ctx = unsafe { (api.g_main_context_new)() };
            unsafe { (api.g_main_context_push_thread_default)(ctx) };
            let main_loop = unsafe { (api.g_main_loop_new)(ctx, 0) };
            let session = unsafe {
                (api.soup_session_new_with_options)(
                    c"max-conns".as_ptr(),
                    MAX_CONNS,
                    c"max-conns-per-host".as_ptr(),
                    MAX_CONNS,
                    c"timeout".as_ptr(),
                    0u32,
                    c"idle-timeout".as_ptr(),
                    60u32,
                    ptr::null::<c_char>(),
                )
            };
            if session.is_null() {
                unsafe {
                    (api.g_main_loop_unref)(main_loop);
                    (api.g_main_context_pop_thread_default)(ctx);
                    (api.g_main_context_unref)(ctx);
                }
                let _ = ready_tx.send(Err("soup_session_new_with_options returned null".into()));
                return;
            }
            unsafe {
                let auth_type = (api.soup_auth_manager_get_type)();
                (api.soup_session_remove_feature_by_type)(session, auth_type);
            }
            if let Some(ca) = &ca_cstr {
                let mut err: *mut GError = ptr::null_mut();
                let db = unsafe { (api.g_tls_file_database_new)(ca.as_ptr(), &mut err) };
                if db.is_null() {
                    let (_, msg) = take_gerror(api, err);
                    unsafe {
                        (api.g_object_unref)(session);
                        (api.g_main_loop_unref)(main_loop);
                        (api.g_main_context_pop_thread_default)(ctx);
                        (api.g_main_context_unref)(ctx);
                    }
                    let _ = ready_tx.send(Err(format!("TLS CA database failed: {msg}")));
                    return;
                }
                unsafe {
                    (api.soup_session_set_tls_database)(session, db);
                    (api.g_object_unref)(db);
                }
            }

            let worker_state = Box::new(RefCell::new(WorkerState {
                inflight: BTreeMap::new(),
                draining: false,
            }));
            let worker_ptr: *const RefCell<WorkerState> = &*worker_state;

            let shared_ctx = unsafe { (api.g_main_context_ref)(ctx) };
            let shared = Arc::new(Shared {
                api,
                ctx: SendPtr(shared_ctx),
                session: SendPtr(session),
                main_loop: SendPtr(main_loop),
                worker: SendPtr(worker_ptr.cast_mut().cast()),
                idle_ms,
                active: Mutex::new(ActiveMap {
                    closed: false,
                    handles: BTreeMap::new(),
                }),
                cmds: Mutex::new(VecDeque::new()),
                drain_scheduled: AtomicBool::new(false),
                loop_alive: AtomicBool::new(true),
            });
            if ready_tx.send(Ok(shared)).is_err() {
                unsafe {
                    (api.soup_session_abort)(session);
                    (api.g_object_unref)(session);
                    (api.g_main_loop_unref)(main_loop);
                    (api.g_main_context_pop_thread_default)(ctx);
                    (api.g_main_context_unref)(ctx);
                }
                return;
            }
            unsafe {
                (api.g_main_loop_run)(main_loop);
                (api.soup_session_abort)(session);
                while (api.g_main_context_iteration)(ctx, 0) != 0 {}
                worker_state.borrow_mut().clear_all(api);
                (api.g_object_unref)(session);
                while (api.g_main_context_iteration)(ctx, 0) != 0 {}
                worker_state.borrow_mut().clear_all(api);
                (api.g_main_loop_unref)(main_loop);
                (api.g_main_context_pop_thread_default)(ctx);
                (api.g_main_context_unref)(ctx);
            }
            drop(worker_state);
        })
        .map_err(|e| format!("cannot start libsoup HTTP thread: {e}"))?;

    let shared = ready_rx
        .recv()
        .map_err(|_| "libsoup HTTP thread exited before ready".to_owned())??;
    Ok(Arc::new(SoupClient {
        shared,
        worker: Mutex::new(Some(worker)),
    }))
}

impl AsyncHttpClient for SoupClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        let api = self.shared.api;
        let cancellable = unsafe { (api.g_cancellable_new)() };
        if cancellable.is_null() {
            let closed = self
                .shared
                .active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .closed;
            if !closed {
                on_event(HopEvent::Failed(HopError::new(
                    NetErrorKind::Other,
                    "g_cancellable_new failed",
                )));
            }
            return;
        }
        let prev = {
            let mut active = self.shared.active.lock().unwrap_or_else(|e| e.into_inner());
            if active.closed {
                drop(active);
                unsafe { (api.g_object_unref)(cancellable) };
                return;
            }
            let map_ref = unsafe { (api.g_object_ref)(cancellable) };
            active.handles.insert(id, Cancellable { raw: map_ref, api })
        };
        if let Some(old) = prev {
            old.cancel();
        }
        self.shared.enqueue_cmd(SoupCmd::Start {
            id,
            req,
            on_event,
            cancellable: SendPtr(cancellable),
        });
    }

    fn read_next(&self, id: u64) {
        if self.shared.is_live(id) {
            self.shared.enqueue_cmd(SoupCmd::ReadNext(id));
        }
    }

    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        if self.shared.is_live(id) {
            self.shared
                .enqueue_cmd(SoupCmd::PushBody { id, bytes, eof });
        }
    }

    fn cancel(&self, id: u64) {
        let removed = self
            .shared
            .active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handles
            .remove(&id);
        if let Some(cancel) = removed {
            cancel.cancel();
            self.shared.enqueue_cmd(SoupCmd::Cancel(id));
        }
    }
}

impl Drop for SoupClient {
    fn drop(&mut self) {
        let pending = {
            let mut active = self.shared.active.lock().unwrap_or_else(|e| e.into_inner());
            active.closed = true;
            std::mem::take(&mut active.handles)
        };
        for (_, cancel) in pending {
            cancel.cancel();
        }
        self.shared.enqueue_cmd(SoupCmd::Quit);
        if let Some(handle) = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if handle.thread().id() != thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

unsafe extern "C" fn destroy_box<T>(data: *mut c_void) {
    if !data.is_null() {
        drop(unsafe { Box::from_raw(data.cast::<T>()) });
    }
}

/// Exact two-argument `GClosureNotify` destructor for `g_signal_connect_data`.
unsafe extern "C" fn destroy_closure<T>(data: *mut c_void, _closure: *mut c_void) {
    if !data.is_null() {
        drop(unsafe { Box::from_raw(data.cast::<T>()) });
    }
}

struct CbCtx {
    shared: Arc<Shared>,
    id: u64,
}

impl CbCtx {
    fn into_raw(shared: &Arc<Shared>, id: u64) -> *mut c_void {
        Box::into_raw(Box::new(Self {
            shared: shared.clone(),
            id,
        }))
        .cast()
    }
}

fn worker_cell(shared: &Shared) -> &RefCell<WorkerState> {
    unsafe { &*shared.worker.0.cast::<RefCell<WorkerState>>() }
}

fn drain_cmds_on_worker(shared: &Arc<Shared>) {
    if !shared.loop_alive.load(Ordering::Acquire) {
        return;
    }
    {
        let mut w = worker_cell(shared).borrow_mut();
        if w.draining {
            return;
        }
        w.draining = true;
    }
    loop {
        let batch: Vec<SoupCmd> = {
            let mut q = shared.cmds.lock().unwrap_or_else(|e| e.into_inner());
            q.drain(..).collect()
        };
        if batch.is_empty() {
            shared.drain_scheduled.store(false, Ordering::Release);
            if !shared.loop_alive.load(Ordering::Acquire) {
                break;
            }
            let more = !shared
                .cmds
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
            if more
                && shared
                    .drain_scheduled
                    .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                continue;
            }
            break;
        }
        for cmd in batch {
            match cmd {
                SoupCmd::Quit => {
                    shared.loop_alive.store(false, Ordering::Release);
                    unsafe {
                        (shared.api.soup_session_abort)(shared.session.0);
                        (shared.api.g_main_loop_quit)(shared.main_loop.0);
                    }
                    shared.drain_scheduled.store(false, Ordering::Release);
                    worker_cell(shared).borrow_mut().draining = false;
                    return;
                }
                SoupCmd::Start {
                    id,
                    req,
                    on_event,
                    cancellable,
                } => handle_start(shared, id, req, on_event, cancellable.0),
                SoupCmd::ReadNext(id) => handle_read_next(shared, id),
                SoupCmd::PushBody { id, bytes, eof } => handle_push_body(shared, id, bytes, eof),
                SoupCmd::Cancel(id) => handle_cancel(shared, id),
            }
        }
    }
    worker_cell(shared).borrow_mut().draining = false;
}

unsafe extern "C" fn run_drain_cmds(data: *mut c_void) -> c_int {
    let shared = unsafe { &*data.cast::<Arc<Shared>>() };
    drain_cmds_on_worker(shared);
    0
}

struct InFlight {
    shared: Arc<Shared>,
    id: u64,
    on_event: OnHopEvent,
    head: bool,
    report_progress: bool,
    msg: *mut c_void,
    cancellable: *mut c_void,
    stream: *mut c_void,
    timer: *mut c_void,
    signals: Vec<c_ulong>,
    idle_ms: Option<u64>,
    timed_out: bool,
    restarted_write: bool,
    expected_len: Option<u64>,
    received_bytes: u64,
    direct_upload_total: Option<u64>,
    direct_upload_sent: u64,
    direct_upload_prog_bytes: u64,
    direct_upload_prog_at: Instant,
    read_in_flight: bool,
    read_buf: Vec<u8>,
    dest: DestMode,
    upload: Option<UploadFeeder>,
}

impl InFlight {
    fn disarm_timer(&mut self, api: SoupApi) {
        if !self.timer.is_null() {
            unsafe {
                (api.g_source_destroy)(self.timer);
                (api.g_source_unref)(self.timer);
            }
            self.timer = ptr::null_mut();
        }
    }

    fn disconnect_signals(&mut self, api: SoupApi) {
        if !self.msg.is_null() {
            for sig in self.signals.drain(..) {
                unsafe { (api.g_signal_handler_disconnect)(self.msg, sig) };
            }
        }
    }

    fn close_upload(&mut self, api: SoupApi) {
        if let Some(mut up) = self.upload.take() {
            up.destroy_source(api);
        }
    }

    fn cleanup(&mut self, api: SoupApi) {
        self.disarm_timer(api);
        self.disconnect_signals(api);
        self.close_upload(api);
        if let DestMode::File { staging, .. } = &mut self.dest {
            *staging = None;
        }
        if !self.stream.is_null() {
            unsafe { (api.g_object_unref)(self.stream) };
            self.stream = ptr::null_mut();
        }
        if !self.msg.is_null() {
            unsafe { (api.g_object_unref)(self.msg) };
            self.msg = ptr::null_mut();
        }
        if !self.cancellable.is_null() {
            unsafe { (api.g_object_unref)(self.cancellable) };
            self.cancellable = ptr::null_mut();
        }
    }

    fn arm_timer(&mut self, ms: u64) {
        let api = self.shared.api;
        self.disarm_timer(api);
        let clamped = ms.clamp(1, u64::from(u32::MAX)) as u32;
        let source = unsafe { (api.g_timeout_source_new)(clamped) };
        let ctx_ptr = CbCtx::into_raw(&self.shared, self.id);
        unsafe {
            (api.g_source_set_callback)(
                source,
                Some(on_timeout),
                ctx_ptr,
                Some(destroy_box::<CbCtx>),
            );
            (api.g_source_attach)(source, self.shared.ctx.0);
        }
        self.timer = source;
    }

    fn reset_idle(&mut self) {
        if let Some(ms) = self.idle_ms {
            if !self.timer.is_null() {
                let api = self.shared.api;
                let us = ms.min((i64::MAX / 2000) as u64) as i64 * 1_000;
                let ready = unsafe { (api.g_get_monotonic_time)() }.saturating_add(us);
                unsafe { (api.g_source_set_ready_time)(self.timer, ready) };
            } else {
                self.arm_timer(ms);
            }
        }
    }

    fn pause_idle(&mut self) {
        if self.idle_ms.is_some() {
            self.disarm_timer(self.shared.api);
        }
    }

    fn start_read(&mut self) {
        if self.read_in_flight || self.stream.is_null() {
            return;
        }
        if self.read_buf.is_empty() {
            self.read_buf = vec![0u8; INITIAL_READ_BUF];
        }
        self.read_in_flight = true;
        self.reset_idle();
        let api = self.shared.api;
        let buf_ptr = self.read_buf.as_mut_ptr().cast();
        let buf_len = self.read_buf.len();
        let ctx_ptr = CbCtx::into_raw(&self.shared, self.id);
        unsafe {
            (api.g_input_stream_read_async)(
                self.stream,
                buf_ptr,
                buf_len,
                G_PRIORITY_DEFAULT,
                self.cancellable,
                Some(on_read_done),
                ctx_ptr,
            );
        }
    }

    fn ensure_upload_watch(&mut self) {
        let api = self.shared.api;
        let Some(up) = self.upload.as_mut() else {
            return;
        };
        let (fd, source_slot) = up.fd_and_source();
        if !source_slot.is_null() {
            return;
        }
        let src = unsafe { (api.g_unix_fd_source_new)(fd, G_IO_OUT | G_IO_ERR | G_IO_HUP) };
        let cb: GSourceFunc =
            unsafe { std::mem::transmute::<GUnixFdSourceFunc, GSourceFunc>(on_upload_writable) };
        let ctx_ptr = CbCtx::into_raw(&self.shared, self.id);
        unsafe {
            (api.g_source_set_callback)(src, Some(cb), ctx_ptr, Some(destroy_box::<CbCtx>));
            (api.g_source_attach)(src, self.shared.ctx.0);
        }
        *source_slot = src;
    }

    /// Pumps outbound upload bytes and returns events to emit AFTER dropping `RefMut<WorkerState>`.
    fn pump_upload_step(&mut self) -> (Vec<HopEvent>, Option<HopError>, bool) {
        let api = self.shared.api;
        let Some(up) = self.upload.as_mut() else {
            return (Vec::new(), None, false);
        };
        let (events, fail_err, need_watch, close_now) = up.pump_step(self.report_progress);
        if fail_err.is_some() {
            self.close_upload(api);
            unsafe { (api.g_cancellable_cancel)(self.cancellable) };
            return (events, fail_err, false);
        }
        if close_now {
            self.close_upload(api);
        } else if need_watch {
            self.ensure_upload_watch();
        } else if let Some(up) = self.upload.as_mut() {
            up.destroy_source(api);
        }
        let keep_watch = self.upload.as_ref().is_some_and(UploadFeeder::has_source);
        (events, None, keep_watch)
    }
}

fn deliver_early(shared: &Shared, id: u64, on_event: &OnHopEvent, err: HopError) {
    if shared.finish_remove(id) {
        on_event(HopEvent::Failed(err));
    }
}

fn finish_entry_outside_borrow(shared: &Shared, mut entry: InFlight, event: Option<HopEvent>) {
    entry.cleanup(shared.api);
    let cb = entry.on_event.clone();
    let id = entry.id;
    drop(entry);
    if shared.finish_remove(id) {
        if let Some(ev) = event {
            cb(ev);
        }
    }
}

fn handle_start(
    shared: &Arc<Shared>,
    id: u64,
    req: HopRequest,
    on_event: OnHopEvent,
    mut cancellable: *mut c_void,
) {
    let api = shared.api;
    if unsafe { (api.g_cancellable_is_cancelled)(cancellable) } != 0 || !shared.is_live(id) {
        unsafe { (api.g_object_unref)(cancellable) };
        return;
    }
    let method_c = match CString::new(req.method.as_str()) {
        Ok(c) => c,
        Err(_) => {
            unsafe { (api.g_object_unref)(cancellable) };
            deliver_early(
                shared,
                id,
                &on_event,
                HopError::new(NetErrorKind::InvalidInput, "invalid HTTP method"),
            );
            return;
        }
    };
    let url_c = match CString::new(req.url.as_str()) {
        Ok(c) => c,
        Err(_) => {
            unsafe { (api.g_object_unref)(cancellable) };
            deliver_early(
                shared,
                id,
                &on_event,
                HopError::new(NetErrorKind::InvalidInput, "invalid HTTP URL"),
            );
            return;
        }
    };
    let msg = unsafe { (api.soup_message_new)(method_c.as_ptr(), url_c.as_ptr()) };
    if msg.is_null() {
        unsafe { (api.g_object_unref)(cancellable) };
        deliver_early(
            shared,
            id,
            &on_event,
            HopError::new(NetErrorKind::InvalidInput, "malformed HTTP URL"),
        );
        return;
    }
    let mut flags = SOUP_MESSAGE_NO_REDIRECT | SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE;
    if req.writes
        && matches!(
            req.method.as_str(),
            "GET" | "HEAD" | "PUT" | "DELETE" | "OPTIONS"
        )
    {
        flags |= SOUP_MESSAGE_NEW_CONNECTION;
    }
    unsafe { (api.soup_message_add_flags)(msg, flags) };

    let req_headers = unsafe { (api.soup_message_get_request_headers)(msg) };
    for (name, value) in &req.headers {
        let (Ok(k), Ok(v)) = (CString::new(name.as_str()), CString::new(value.as_str())) else {
            unsafe {
                (api.g_object_unref)(msg);
                (api.g_object_unref)(cancellable);
            }
            deliver_early(
                shared,
                id,
                &on_event,
                HopError::new(
                    NetErrorKind::InvalidInput,
                    "invalid NUL byte in HTTP header",
                ),
            );
            return;
        };
        unsafe { (api.soup_message_headers_append)(req_headers, k.as_ptr(), v.as_ptr()) };
    }

    let prepared = match attach_request_body(api, msg, &req) {
        Ok(p) => p,
        Err(err) => {
            unsafe {
                (api.g_object_unref)(msg);
                (api.g_object_unref)(cancellable);
            }
            deliver_early(shared, id, &on_event, err);
            return;
        }
    };
    let upload_feeder = prepared.upload_feeder;
    let initial_body_want = prepared.initial_body_want;
    let direct_upload_total = prepared.direct_upload_total;

    let (idle_ms, initial_timer_ms) = match req.timeout {
        HopTimeout::Idle => (Some(shared.idle_ms), Some(shared.idle_ms)),
        HopTimeout::None => (None, None),
        HopTimeout::LimitMs(ms) => (None, Some(ms)),
    };
    let dest = match &req.dest {
        HopDest::Stream => DestMode::Stream {
            credits: 1,
            pending_eof_chunk: None,
        },
        HopDest::File { path } => DestMode::File {
            path: path.clone(),
            staging: None,
            last_prog_bytes: 0,
            last_prog_at: Instant::now(),
        },
    };

    let mut inflight = InFlight {
        shared: shared.clone(),
        id,
        on_event: on_event.clone(),
        head: req.method.as_str() == "HEAD",
        report_progress: req.report_progress,
        msg,
        cancellable,
        stream: ptr::null_mut(),
        timer: ptr::null_mut(),
        signals: Vec::with_capacity(4),
        idle_ms,
        timed_out: false,
        restarted_write: false,
        expected_len: None,
        received_bytes: 0,
        direct_upload_total,
        direct_upload_sent: 0,
        direct_upload_prog_bytes: 0,
        direct_upload_prog_at: Instant::now(),
        read_in_flight: false,
        read_buf: Vec::new(),
        dest,
        upload: upload_feeder,
    };
    cancellable = ptr::null_mut();
    let _ = cancellable;

    unsafe {
        if req.writes {
            let sig = (api.g_signal_connect_data)(
                msg,
                c"restarted".as_ptr(),
                on_restarted as *const c_void,
                CbCtx::into_raw(shared, id),
                Some(destroy_closure::<CbCtx>),
                0,
            );
            inflight.signals.push(sig);
        }
        if idle_ms.is_some() || (req.report_progress && direct_upload_total.is_some()) {
            for (name, handler) in [
                (c"wrote-headers", on_progress as *const c_void),
                (c"got-headers", on_progress as *const c_void),
                (c"wrote-body-data", on_wrote_body_data as *const c_void),
            ] {
                let sig = (api.g_signal_connect_data)(
                    msg,
                    name.as_ptr(),
                    handler,
                    CbCtx::into_raw(shared, id),
                    Some(destroy_closure::<CbCtx>),
                    0,
                );
                inflight.signals.push(sig);
            }
        }
        if let Some(ms) = initial_timer_ms {
            inflight.arm_timer(ms);
        }
    }

    let send_cancellable = inflight.cancellable;
    let is_file_range = matches!(inflight.upload, Some(UploadFeeder::FileRange { .. }));
    {
        let mut w = worker_cell(shared).borrow_mut();
        if let Some(mut old) = w.inflight.insert(id, inflight) {
            old.cleanup(api);
        }
    }

    let send_ctx = CbCtx::into_raw(shared, id);
    unsafe {
        (api.soup_session_send_async)(
            shared.session.0,
            msg,
            G_PRIORITY_DEFAULT,
            send_cancellable,
            Some(on_send_done),
            send_ctx,
        );
    }

    if is_file_range {
        run_pump_upload(shared, id);
    } else if initial_body_want && shared.is_live(id) {
        on_event(HopEvent::BodyWant {
            max_bytes: UPLOAD_CHUNK_BYTES,
        });
    }
}

fn handle_read_next(shared: &Shared, id: u64) {
    let mut w = worker_cell(shared).borrow_mut();
    if let Some(entry) = w.inflight.get_mut(&id) {
        if let DestMode::Stream { credits, .. } = &mut entry.dest {
            *credits = credits.saturating_add(1);
            if !entry.read_in_flight && !entry.stream.is_null() {
                entry.start_read();
            }
        }
    }
}

fn handle_push_body(shared: &Arc<Shared>, id: u64, bytes: Vec<u8>, eof: bool) {
    {
        let mut w = worker_cell(shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&id) else {
            return;
        };
        if let Some(UploadFeeder::Stream {
            pending,
            queued_bytes,
            pending_wants,
            credit_outstanding,
            eof: stream_eof,
            ..
        }) = entry.upload.as_mut()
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
    run_pump_upload(shared, id);
}

fn handle_cancel(shared: &Shared, id: u64) {
    let removed = worker_cell(shared).borrow_mut().inflight.remove(&id);
    if let Some(mut entry) = removed {
        entry.cleanup(shared.api);
    }
}

fn run_pump_upload(shared: &Arc<Shared>, id: u64) -> bool {
    let (cb, events, fail_entry, keep_watch) = {
        let mut w = worker_cell(shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&id) else {
            return false;
        };
        let cb = entry.on_event.clone();
        let (events, fail_err, keep_watch) = entry.pump_upload_step();
        let fail_entry = if let Some(err) = fail_err {
            w.inflight.remove(&id).map(|e| (e, err))
        } else {
            None
        };
        (cb, events, fail_entry, keep_watch)
    };
    for ev in events {
        if shared.is_live(id) {
            cb(ev);
        }
    }
    if let Some((entry, err)) = fail_entry {
        finish_entry_outside_borrow(shared, entry, Some(HopEvent::Failed(err)));
        return false;
    }
    drain_cmds_on_worker(shared);
    worker_cell(shared)
        .borrow()
        .inflight
        .get(&id)
        .and_then(|e| e.upload.as_ref())
        .is_some_and(UploadFeeder::has_source)
        && keep_watch
}

unsafe extern "C" fn on_upload_writable(_fd: c_int, _cond: u32, user_data: *mut c_void) -> c_int {
    let cb = unsafe { &*user_data.cast::<CbCtx>() };
    c_int::from(run_pump_upload(&cb.shared, cb.id))
}

unsafe extern "C" fn on_restarted(_msg: *mut c_void, user_data: *mut c_void) {
    let cb = unsafe { &*user_data.cast::<CbCtx>() };
    let mut w = worker_cell(&cb.shared).borrow_mut();
    if let Some(entry) = w.inflight.get_mut(&cb.id) {
        entry.restarted_write = true;
        unsafe { (entry.shared.api.g_cancellable_cancel)(entry.cancellable) };
    }
}

unsafe extern "C" fn on_progress(_msg: *mut c_void, user_data: *mut c_void) {
    let cb = unsafe { &*user_data.cast::<CbCtx>() };
    let mut w = worker_cell(&cb.shared).borrow_mut();
    if let Some(entry) = w.inflight.get_mut(&cb.id) {
        entry.reset_idle();
    }
}

unsafe extern "C" fn on_wrote_body_data(
    _msg: *mut c_void,
    chunk_size: u32,
    user_data: *mut c_void,
) {
    let cb = unsafe { &*user_data.cast::<CbCtx>() };
    let prog = {
        let mut w = worker_cell(&cb.shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&cb.id) else {
            return;
        };
        entry.reset_idle();
        if entry.report_progress {
            if let Some(total) = entry.direct_upload_total {
                entry.direct_upload_sent = entry
                    .direct_upload_sent
                    .saturating_add(u64::from(chunk_size))
                    .min(total);
                if entry.direct_upload_sent == total
                    || entry
                        .direct_upload_sent
                        .saturating_sub(entry.direct_upload_prog_bytes)
                        >= PROGRESS_MIN_BYTES
                    || entry.direct_upload_prog_at.elapsed() >= PROGRESS_MIN_INTERVAL
                {
                    entry.direct_upload_prog_bytes = entry.direct_upload_sent;
                    entry.direct_upload_prog_at = Instant::now();
                    Some((entry.on_event.clone(), entry.direct_upload_sent, total))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((on_event, done, total)) = prog {
        if cb.shared.is_live(cb.id) {
            on_event(HopEvent::Progress {
                upload: true,
                bytes_done: done,
                bytes_total: Some(total),
            });
        }
    }
}

unsafe extern "C" fn on_timeout(user_data: *mut c_void) -> c_int {
    let cb = unsafe { &*user_data.cast::<CbCtx>() };
    let paused_finished = {
        let mut w = worker_cell(&cb.shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&cb.id) else {
            return 0;
        };
        entry.timed_out = true;
        if !entry.timer.is_null() {
            unsafe { (entry.shared.api.g_source_unref)(entry.timer) };
            entry.timer = ptr::null_mut();
        }
        unsafe { (entry.shared.api.g_cancellable_cancel)(entry.cancellable) };
        // If paused at credits == 0 (no GIO async read in flight), cancelling GCancellable will
        // not trigger `on_read_done`; complete the timeout immediately so LimitMs never hangs!
        if !entry.read_in_flight && !entry.stream.is_null() {
            w.inflight.remove(&cb.id)
        } else {
            None
        }
    };
    if let Some(entry) = paused_finished {
        finish_entry_outside_borrow(
            &cb.shared,
            entry,
            Some(HopEvent::Failed(HopError::new(
                NetErrorKind::Timeout,
                "The request timed out.",
            ))),
        );
    }
    0
}

unsafe extern "C" fn on_send_done(
    session: *mut c_void,
    result: *mut c_void,
    user_data: *mut c_void,
) {
    let cb = unsafe { Box::from_raw(user_data.cast::<CbCtx>()) };
    let api = cb.shared.api;
    let mut err: *mut GError = ptr::null_mut();
    let stream = unsafe { (api.soup_session_send_finish)(session, result, &mut err) };

    if !err.is_null() {
        let (kind, detail) = take_gerror(api, err);
        if !stream.is_null() {
            unsafe { (api.g_object_unref)(stream) };
        }
        let finished = worker_cell(&cb.shared).borrow_mut().inflight.remove(&cb.id);
        if let Some(entry) = finished {
            let err_val = if entry.timed_out {
                HopError::new(NetErrorKind::Timeout, "The request timed out.")
            } else if entry.restarted_write {
                HopError::new(
                    NetErrorKind::NoConnection,
                    "Connection terminated unexpectedly",
                )
            } else {
                HopError::new(kind, detail)
            };
            finish_entry_outside_borrow(&cb.shared, entry, Some(HopEvent::Failed(err_val)));
        }
        return;
    }

    let head_info = {
        let mut w = worker_cell(&cb.shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&cb.id) else {
            if !stream.is_null() {
                unsafe { (api.g_object_unref)(stream) };
            }
            return;
        };
        // Keep signals active if a full-duplex streaming upload is still feeding.
        if entry.upload.is_none() {
            entry.disconnect_signals(api);
        }
        let status = unsafe { (api.soup_message_get_status)(entry.msg) } as u16;
        let mut headers = Vec::new();
        let resp_headers = unsafe { (api.soup_message_get_response_headers)(entry.msg) };
        if !resp_headers.is_null() {
            unsafe {
                (api.soup_message_headers_foreach)(
                    resp_headers,
                    collect_header,
                    (&raw mut headers).cast(),
                );
            }
        }
        entry.expected_len = (!entry.head)
            .then(|| declared_length(status, &headers))
            .flatten();
        let final_up_prog = if entry.report_progress {
            entry.direct_upload_total.and_then(|total| {
                if entry.direct_upload_prog_bytes < total {
                    entry.direct_upload_prog_bytes = total;
                    Some(total)
                } else {
                    None
                }
            })
        } else {
            None
        };
        (entry.on_event.clone(), status, headers, final_up_prog)
    };

    let (on_event, status, headers, final_up_prog) = head_info;
    if let Some(total) = final_up_prog {
        if cb.shared.is_live(cb.id) {
            on_event(HopEvent::Progress {
                upload: true,
                bytes_done: total,
                bytes_total: Some(total),
            });
        }
    }
    if cb.shared.is_live(cb.id) {
        on_event(HopEvent::Head { status, headers });
    }

    if !cb.shared.is_live(cb.id) {
        if !stream.is_null() {
            unsafe { (api.g_object_unref)(stream) };
        }
        if let Some(mut finished) = worker_cell(&cb.shared).borrow_mut().inflight.remove(&cb.id) {
            finished.cleanup(api);
        }
        return;
    }

    let post_head = {
        let mut w = worker_cell(&cb.shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&cb.id) else {
            if !stream.is_null() {
                unsafe { (api.g_object_unref)(stream) };
            }
            return;
        };
        if let DestMode::File { path, staging, .. } = &mut entry.dest {
            if !(200..300).contains(&status) {
                if !stream.is_null() {
                    unsafe { (api.g_object_unref)(stream) };
                }
                w.inflight
                    .remove(&cb.id)
                    .map(|e| (e, HopEvent::FileDone { bytes_written: 0 }))
            } else if stream.is_null() {
                let outcome = match write_empty_file(path, cb.id) {
                    Ok(n) => HopEvent::FileDone { bytes_written: n },
                    Err(why) => HopEvent::Failed(HopError::new(NetErrorKind::Other, why)),
                };
                w.inflight.remove(&cb.id).map(|e| (e, outcome))
            } else {
                match StagingFile::create(path, cb.id) {
                    Ok(sf) => {
                        *staging = Some(sf);
                        entry.stream = stream;
                        entry.start_read();
                        None
                    }
                    Err(why) => {
                        unsafe { (api.g_object_unref)(stream) };
                        w.inflight
                            .remove(&cb.id)
                            .map(|e| (e, HopEvent::Failed(HopError::new(NetErrorKind::Other, why))))
                    }
                }
            }
        } else if stream.is_null() {
            w.inflight.remove(&cb.id).map(|e| {
                (
                    e,
                    HopEvent::Chunk {
                        bytes: Vec::new(),
                        done: true,
                    },
                )
            })
        } else {
            entry.stream = stream;
            entry.start_read();
            None
        }
    };

    if let Some((entry, ev)) = post_head {
        finish_entry_outside_borrow(&cb.shared, entry, Some(ev));
    }
}

unsafe extern "C" fn on_read_done(
    stream: *mut c_void,
    result: *mut c_void,
    user_data: *mut c_void,
) {
    let cb = unsafe { Box::from_raw(user_data.cast::<CbCtx>()) };
    let api = cb.shared.api;
    let mut err: *mut GError = ptr::null_mut();
    let n = unsafe { (api.g_input_stream_read_finish)(stream, result, &mut err) };

    if n < 0 || !err.is_null() {
        let (kind, detail) = take_gerror(api, err);
        let finished = worker_cell(&cb.shared).borrow_mut().inflight.remove(&cb.id);
        if let Some(entry) = finished {
            let err_val = if entry.timed_out {
                HopError::new(NetErrorKind::Timeout, "The request timed out.")
            } else if entry.restarted_write {
                HopError::new(
                    NetErrorKind::NoConnection,
                    "Connection terminated unexpectedly",
                )
            } else {
                HopError::new(kind, detail)
            };
            finish_entry_outside_borrow(&cb.shared, entry, Some(HopEvent::Failed(err_val)));
        }
        return;
    }

    if n == 0 {
        let finished = worker_cell(&cb.shared).borrow_mut().inflight.remove(&cb.id);
        if let Some(mut entry) = finished {
            if entry
                .expected_len
                .is_some_and(|exp| exp != entry.received_bytes)
            {
                finish_entry_outside_borrow(
                    &cb.shared,
                    entry,
                    Some(HopEvent::Failed(HopError::new(
                        NetErrorKind::NoConnection,
                        "Connection terminated unexpectedly",
                    ))),
                );
                return;
            }
            let (dl_prog, final_event) = match &mut entry.dest {
                DestMode::Stream {
                    pending_eof_chunk, ..
                } => (
                    None,
                    HopEvent::Chunk {
                        bytes: pending_eof_chunk.take().unwrap_or_default(),
                        done: true,
                    },
                ),
                DestMode::File { staging, .. } => match staging.take() {
                    Some(sf) => match sf.commit() {
                        Ok(written) => {
                            let p = entry
                                .report_progress
                                .then_some((written, entry.expected_len.or(Some(written))));
                            (
                                p,
                                HopEvent::FileDone {
                                    bytes_written: written,
                                },
                            )
                        }
                        Err(why) => (
                            None,
                            HopEvent::Failed(HopError::new(NetErrorKind::Other, why)),
                        ),
                    },
                    None => (None, HopEvent::FileDone { bytes_written: 0 }),
                },
            };
            if let Some((done, total)) = dl_prog {
                if cb.shared.is_live(cb.id) {
                    (entry.on_event)(HopEvent::Progress {
                        upload: false,
                        bytes_done: done,
                        bytes_total: total,
                    });
                }
            }
            finish_entry_outside_borrow(&cb.shared, entry, Some(final_event));
        }
        return;
    }

    enum ReadStep {
        Done,
        Fail(InFlight, HopError),
        EmitProgress(OnHopEvent, u64, Option<u64>, bool),
        EmitChunk(OnHopEvent, Vec<u8>),
    }

    let step = {
        let mut w = worker_cell(&cb.shared).borrow_mut();
        let Some(entry) = w.inflight.get_mut(&cb.id) else {
            return;
        };
        entry.read_in_flight = false;
        let count = n as usize;
        entry.received_bytes = entry.received_bytes.saturating_add(count as u64);
        entry.reset_idle();
        let grow = count == entry.read_buf.len() && entry.read_buf.len() < STREAM_READ_BUF;
        let expected_len = entry.expected_len;
        let received_bytes = entry.received_bytes;
        let report_progress = entry.report_progress;

        let mut next_step = ReadStep::Done;
        let mut should_read_now = false;
        let mut write_err = None;

        match &mut entry.dest {
            DestMode::File {
                staging,
                last_prog_bytes,
                last_prog_at,
                ..
            } => {
                if let Some(sf) = staging.as_mut() {
                    if let Err(why) = sf.write_chunk(&entry.read_buf[..count]) {
                        write_err = Some(why);
                    } else {
                        should_read_now = true;
                        let written = sf.written();
                        if report_progress
                            && (written.saturating_sub(*last_prog_bytes) >= PROGRESS_MIN_BYTES
                                || last_prog_at.elapsed() >= PROGRESS_MIN_INTERVAL)
                        {
                            *last_prog_bytes = written;
                            *last_prog_at = Instant::now();
                            next_step = ReadStep::EmitProgress(
                                entry.on_event.clone(),
                                written,
                                expected_len,
                                true,
                            );
                        }
                    }
                }
            }
            DestMode::Stream {
                credits,
                pending_eof_chunk,
            } => {
                let mut bytes = entry.read_buf[..count].to_vec();
                if let Some(mut prev) = pending_eof_chunk.take() {
                    prev.extend_from_slice(&bytes);
                    bytes = prev;
                }
                if expected_len == Some(received_bytes) {
                    *pending_eof_chunk = Some(bytes);
                    should_read_now = true;
                } else {
                    *credits = credits.saturating_sub(1);
                    if *credits == 0 {
                        entry.pause_idle();
                    }
                    next_step = ReadStep::EmitChunk(entry.on_event.clone(), bytes);
                }
            }
        }

        if grow {
            let next = (entry.read_buf.len() * 4).min(STREAM_READ_BUF);
            entry.read_buf.resize(next, 0);
        }

        if let Some(why) = write_err {
            if let Some(e) = w.inflight.remove(&cb.id) {
                ReadStep::Fail(e, HopError::new(NetErrorKind::Other, why))
            } else {
                ReadStep::Done
            }
        } else {
            if should_read_now && matches!(next_step, ReadStep::Done) {
                entry.start_read();
            }
            next_step
        }
    };

    match step {
        ReadStep::Done => {}
        ReadStep::Fail(entry, err) => {
            finish_entry_outside_borrow(&cb.shared, entry, Some(HopEvent::Failed(err)));
        }
        ReadStep::EmitProgress(on_event, done, total, continue_read) => {
            if cb.shared.is_live(cb.id) {
                on_event(HopEvent::Progress {
                    upload: false,
                    bytes_done: done,
                    bytes_total: total,
                });
            }
            if continue_read && cb.shared.is_live(cb.id) {
                let mut w = worker_cell(&cb.shared).borrow_mut();
                if let Some(entry) = w.inflight.get_mut(&cb.id) {
                    entry.start_read();
                }
            }
        }
        ReadStep::EmitChunk(on_event, bytes) => {
            if cb.shared.is_live(cb.id) {
                on_event(HopEvent::Chunk { bytes, done: false });
            }
            drain_cmds_on_worker(&cb.shared);
            if !cb.shared.is_live(cb.id) {
                if let Some(mut finished) =
                    worker_cell(&cb.shared).borrow_mut().inflight.remove(&cb.id)
                {
                    finished.cleanup(api);
                }
                return;
            }
            let mut w = worker_cell(&cb.shared).borrow_mut();
            if let Some(entry) = w.inflight.get_mut(&cb.id) {
                if matches!(entry.dest, DestMode::Stream { credits, .. } if credits > 0) {
                    entry.start_read();
                }
            }
        }
    }
}
