//! Hostless `exact test` Step 5b transports for compiled app code (LLP 1279 step 5b, P12):
//! - Streaming [`TestClient`] (`AsyncHttpClient`) supporting pull-based chunked replies
//!   (`answer fetch ... parts [...]`), slow-reader backpressure, streaming request bodies,
//!   foreground progress events, and direct file uploads/downloads.
//! - Persisted [`TestTransferBackend`] (`BackgroundTransferBackend`) surviving `reload` inside
//!   the test's isolated directory while running over `TestClient` / `answer fetch`.
//! - Credit-gated [`TestWsClient`] (`AsyncWebSocketClient`) reusing `faults.lock().servers`
//!   (`answer socket` / `expect sent`) with slow-reader backpressure.

#[path = "libraries_ws.rs"]
mod ws;

pub(crate) use ws::{TestWsClient, TestWsHub};

use contract_syntax::StreamEvent;
use exact_engine_api::Reply;
use exact_library_session::abi;
use exact_library_session::network::MakeClient;
use exact_service_http::{
    b64_decode, b64_encode, now_epoch_ms, AsyncHttpClient, BackgroundTransferBackend, HopBody,
    HopDest, HopError, HopEvent, HopRequest, HopTimeout, HttpMethod, NetErrorKind, OnHopEvent,
    OnTransferUpdate, Origin, TransferDirection, TransferEventKind, TransferInfo, TransferOpError,
    TransferSpec, TransferState, TransferUpdate, TRANSFER_MAX_FINISHED, TRANSFER_MAX_REPLY_BODY,
    TRANSFER_TTL_MS,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

/// Composite key `(client_id, local_id)` preventing ID collisions across compiled libraries and
/// openings sharing one hostless test session.
pub(crate) type HopKey = (u64, u64);

pub(crate) struct PendingHop {
    pub owner: usize,
    pub hop_key: HopKey,
    pub req: HopRequest,
    pub body_bytes: Vec<u8>,
}

struct LiveHop {
    owner: usize,
    on_event: OnHopEvent,
    dest: HopDest,
    tag: u64,
    report_progress: bool,
    stream_body: Option<StreamBodyCollector>,
}

struct StreamBodyCollector {
    req: HopRequest,
    bytes: Vec<u8>,
    expected_len: Option<u64>,
}

struct ActiveStream {
    owner: usize,
    on_event: OnHopEvent,
    tag: u64,
    start_ms: f64,
    events: Vec<(u32, StreamEvent)>,
    next: usize,
    credits: u32,
}

#[derive(Default)]
pub(crate) struct HttpInbox {
    next_client: u64,
    pub incoming: VecDeque<PendingHop>,
    live: BTreeMap<HopKey, LiveHop>,
    streams: BTreeMap<HopKey, ActiveStream>,
    early_credits: BTreeMap<HopKey, u32>,
}

impl HttpInbox {
    pub fn alloc_client_id(&mut self) -> u64 {
        self.next_client += 1;
        self.next_client
    }

    pub fn is_live(&self, key: HopKey) -> bool {
        self.live.contains_key(&key)
    }

    pub fn take_live(&mut self, key: HopKey) -> Option<OnHopEvent> {
        self.streams.remove(&key);
        self.early_credits.remove(&key);
        self.live.remove(&key).map(|h| h.on_event)
    }

    pub fn has_pending(&self, now_ms: f64) -> bool {
        if !self.incoming.is_empty() {
            return true;
        }
        self.streams.values().any(|s| {
            let Some((at, ev)) = s.events.get(s.next) else {
                return false;
            };
            let due = s.start_ms + f64::from(*at) <= now_ms;
            due && (s.credits > 0 || matches!(ev, StreamEvent::Error))
        })
    }

    pub fn parked_call_ids(&self, now_ms: f64) -> Vec<(usize, u64)> {
        let mut out = Vec::new();
        for s in self.streams.values() {
            if s.tag == abi::SESSION {
                continue;
            }
            if let Some((at, _)) = s.events.get(s.next) {
                if s.start_ms + f64::from(*at) > now_ms && s.credits > 0 {
                    out.push((s.owner, s.tag));
                }
            }
        }
        out
    }

    pub fn next_deadline_ms(&self) -> Option<f64> {
        self.streams
            .values()
            .filter_map(|s| {
                let (at, ev) = s.events.get(s.next)?;
                if s.credits == 0 && !matches!(ev, StreamEvent::Error) {
                    return None;
                }
                Some(s.start_ms + f64::from(*at))
            })
            .reduce(f64::min)
    }

    pub fn deliver_reply(
        &mut self,
        key: HopKey,
        reply: Reply,
        parts: Option<Vec<(u32, StreamEvent)>>,
        now_ms: f64,
    ) -> Vec<(OnHopEvent, HopEvent)> {
        let Some(live) = self.live.remove(&key) else {
            return Vec::new();
        };
        let extra_credits = self.early_credits.remove(&key).unwrap_or(0);
        match reply {
            Reply::Failed { message, .. } => vec![(
                live.on_event,
                HopEvent::Failed(HopError::new(classify_test_error(&message), message)),
            )],
            Reply::Response {
                status,
                headers,
                body,
            } => match live.dest {
                HopDest::File { path } => {
                    let mut out = vec![(live.on_event.clone(), HopEvent::Head { status, headers })];
                    if !(200..300).contains(&status) {
                        out.push((live.on_event, HopEvent::FileDone { bytes_written: 0 }));
                        return out;
                    }
                    let has_err = parts.as_ref().is_some_and(|evs| {
                        evs.iter().any(|(_, e)| matches!(e, StreamEvent::Error))
                    });
                    if has_err {
                        out.push((
                            live.on_event,
                            HopEvent::Failed(HopError::new(
                                NetErrorKind::Protocol,
                                "Stream interrupted",
                            )),
                        ));
                        return out;
                    }
                    match write_file_atomic(&path, &body) {
                        Ok(n) => {
                            if live.report_progress {
                                out.push((
                                    live.on_event.clone(),
                                    HopEvent::Progress {
                                        upload: false,
                                        bytes_done: n,
                                        bytes_total: Some(n),
                                    },
                                ));
                            }
                            out.push((live.on_event, HopEvent::FileDone { bytes_written: n }));
                        }
                        Err(why) => {
                            out.push((
                                live.on_event,
                                HopEvent::Failed(HopError::new(NetErrorKind::Other, why)),
                            ));
                        }
                    }
                    out
                }
                HopDest::Stream => {
                    let mut out = vec![(live.on_event.clone(), HopEvent::Head { status, headers })];
                    match parts {
                        None => {
                            out.push((
                                live.on_event,
                                HopEvent::Chunk {
                                    bytes: body,
                                    done: true,
                                },
                            ));
                        }
                        Some(events) if events.is_empty() => {
                            out.push((
                                live.on_event,
                                HopEvent::Chunk {
                                    bytes: Vec::new(),
                                    done: true,
                                },
                            ));
                        }
                        Some(events) => {
                            self.streams.insert(
                                key,
                                ActiveStream {
                                    owner: live.owner,
                                    on_event: live.on_event,
                                    tag: live.tag,
                                    start_ms: now_ms,
                                    events,
                                    next: 0,
                                    credits: 1u32.saturating_add(extra_credits),
                                },
                            );
                            out.extend(self.pump_streams(now_ms));
                        }
                    }
                    out
                }
            },
            _ => unreachable!("an HTTP request gets a response or a failure"),
        }
    }

    pub fn pump_streams(&mut self, now_ms: f64) -> Vec<(OnHopEvent, HopEvent)> {
        let mut emitted = Vec::new();
        let mut finished = Vec::new();
        for (&key, stream) in &mut self.streams {
            while let Some((at, ev)) = stream.events.get(stream.next) {
                if stream.start_ms + f64::from(*at) > now_ms {
                    break;
                }
                match ev {
                    StreamEvent::Value(text) => {
                        if stream.credits == 0 {
                            break;
                        }
                        stream.credits -= 1;
                        stream.next += 1;
                        let done = stream.next >= stream.events.len();
                        emitted.push((
                            stream.on_event.clone(),
                            HopEvent::Chunk {
                                bytes: text.as_bytes().to_vec(),
                                done,
                            },
                        ));
                        if done {
                            finished.push(key);
                            break;
                        }
                    }
                    StreamEvent::Close => {
                        if stream.credits == 0 {
                            break;
                        }
                        stream.credits -= 1;
                        stream.next = stream.events.len();
                        emitted.push((
                            stream.on_event.clone(),
                            HopEvent::Chunk {
                                bytes: Vec::new(),
                                done: true,
                            },
                        ));
                        finished.push(key);
                        break;
                    }
                    StreamEvent::Error => {
                        stream.next = stream.events.len();
                        emitted.push((
                            stream.on_event.clone(),
                            HopEvent::Failed(HopError::new(
                                NetErrorKind::Protocol,
                                "Stream interrupted",
                            )),
                        ));
                        finished.push(key);
                        break;
                    }
                }
            }
        }
        for key in finished {
            self.streams.remove(&key);
        }
        emitted
    }

    pub fn clear(&mut self) {
        self.incoming.clear();
        self.live.clear();
        self.streams.clear();
        self.early_credits.clear();
    }
}

fn classify_test_error(msg: &str) -> NetErrorKind {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        NetErrorKind::Timeout
    } else if lower.contains("tls") || lower.contains("certificate") {
        NetErrorKind::Tls
    } else if lower.contains("dns") || lower.contains("name not found") {
        NetErrorKind::NameNotFound
    } else if lower.contains("offline")
        || lower.contains("refused")
        || lower.contains("connection")
        || lower.contains("unreachable")
    {
        NetErrorKind::NoConnection
    } else {
        NetErrorKind::Other
    }
}

/// Asynchronous test streaming HTTP client used by hostless `exact test`.
pub(crate) struct TestClient {
    pub owner: usize,
    pub client_id: u64,
    pub inbox: Arc<Mutex<HttpInbox>>,
    pub owned: Mutex<BTreeSet<u64>>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl AsyncHttpClient for TestClient {
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent) {
        let key = (self.client_id, id);
        let report_progress = req.report_progress;
        match &req.body {
            HopBody::Stream { length } => {
                let expected_len = *length;
                let dest = req.dest.clone();
                let tag = req.tag;
                {
                    let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
                    inbox.live.insert(
                        key,
                        LiveHop {
                            owner: self.owner,
                            on_event: on_event.clone(),
                            dest,
                            tag,
                            report_progress,
                            stream_body: Some(StreamBodyCollector {
                                req,
                                bytes: Vec::new(),
                                expected_len,
                            }),
                        },
                    );
                }
                self.owned
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id);
                on_event(HopEvent::BodyWant { max_bytes: 65_536 });
                (self.wake)();
            }
            HopBody::File {
                path,
                start,
                length,
            } => match read_file_slice(path, *start, *length) {
                Ok(body_bytes) => {
                    let len = body_bytes.len() as u64;
                    let dest = req.dest.clone();
                    let tag = req.tag;
                    let progress_cb = report_progress.then(|| on_event.clone());
                    {
                        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
                        inbox.live.insert(
                            key,
                            LiveHop {
                                owner: self.owner,
                                on_event,
                                dest,
                                tag,
                                report_progress,
                                stream_body: None,
                            },
                        );
                        inbox.incoming.push_back(PendingHop {
                            owner: self.owner,
                            hop_key: key,
                            req,
                            body_bytes,
                        });
                    }
                    self.owned
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(id);
                    if let Some(cb) = progress_cb {
                        cb(HopEvent::Progress {
                            upload: true,
                            bytes_done: len,
                            bytes_total: Some(len),
                        });
                    }
                    (self.wake)();
                }
                Err((kind, why)) => {
                    on_event(HopEvent::Failed(HopError::new(kind, why)));
                }
            },
            HopBody::Empty | HopBody::Bytes(_) => {
                let body_bytes = req.body.as_bytes().to_vec();
                let len = body_bytes.len() as u64;
                let dest = req.dest.clone();
                let tag = req.tag;
                let progress_cb = (report_progress && len > 0).then(|| on_event.clone());
                {
                    let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
                    inbox.live.insert(
                        key,
                        LiveHop {
                            owner: self.owner,
                            on_event,
                            dest,
                            tag,
                            report_progress,
                            stream_body: None,
                        },
                    );
                    inbox.incoming.push_back(PendingHop {
                        owner: self.owner,
                        hop_key: key,
                        req,
                        body_bytes,
                    });
                }
                self.owned
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id);
                if let Some(cb) = progress_cb {
                    cb(HopEvent::Progress {
                        upload: true,
                        bytes_done: len,
                        bytes_total: Some(len),
                    });
                }
                (self.wake)();
            }
        }
    }

    fn read_next(&self, id: u64) {
        let key = (self.client_id, id);
        {
            let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(stream) = inbox.streams.get_mut(&key) {
                stream.credits = stream.credits.saturating_add(1);
            } else if inbox.live.contains_key(&key) {
                *inbox.early_credits.entry(key).or_default() += 1;
            }
        }
        (self.wake)();
    }

    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool) {
        let key = (self.client_id, id);
        let (progress, ask_more) = {
            let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            let mut finish_pending = None;
            let mut want = None;
            let mut prog = None;
            if let Some(live) = inbox.live.get_mut(&key) {
                let report = live.report_progress;
                if let Some(collector) = live.stream_body.as_mut() {
                    let added = bytes.len();
                    collector.bytes.extend_from_slice(&bytes);
                    if report && (added > 0 || eof) {
                        let done_len = collector.bytes.len() as u64;
                        let total = collector.expected_len.or_else(|| eof.then_some(done_len));
                        prog = Some((live.on_event.clone(), done_len, total));
                    }
                    if eof {
                        let done = live.stream_body.take().unwrap();
                        finish_pending = Some(PendingHop {
                            owner: live.owner,
                            hop_key: key,
                            req: done.req,
                            body_bytes: done.bytes,
                        });
                    } else {
                        want = Some(live.on_event.clone());
                    }
                }
            }
            if let Some(pending) = finish_pending {
                inbox.incoming.push_back(pending);
            }
            (prog, want)
        };
        if let Some((cb, bytes_done, bytes_total)) = progress {
            cb(HopEvent::Progress {
                upload: true,
                bytes_done,
                bytes_total,
            });
        }
        if let Some(cb) = ask_more {
            cb(HopEvent::BodyWant { max_bytes: 65_536 });
        }
        (self.wake)();
    }

    fn cancel(&self, id: u64) {
        let key = (self.client_id, id);
        let removed = {
            let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
            inbox.streams.remove(&key);
            inbox.early_credits.remove(&key);
            inbox.live.remove(&key)
        };
        self.owned
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        if removed.is_some() {
            drop(removed);
            (self.wake)();
        }
    }
}

impl Drop for TestClient {
    fn drop(&mut self) {
        let ids = std::mem::take(&mut *self.owned.lock().unwrap_or_else(|e| e.into_inner()));
        if ids.is_empty() {
            return;
        }
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        for id in ids {
            let key = (self.client_id, id);
            inbox.live.remove(&key);
            inbox.streams.remove(&key);
            inbox.early_credits.remove(&key);
        }
    }
}

fn read_file_slice(
    path: &str,
    start: u64,
    length: Option<u64>,
) -> Result<Vec<u8>, (NetErrorKind, String)> {
    let mut f = File::open(Path::new(path)).map_err(|e| {
        (
            NetErrorKind::InvalidInput,
            format!("open upload file {path}: {e}"),
        )
    })?;
    let meta = f
        .metadata()
        .map_err(|e| (NetErrorKind::Other, format!("stat upload file {path}: {e}")))?;
    let total = meta.len();
    if start > total {
        return Err((
            NetErrorKind::InvalidInput,
            format!("upload start {start} exceeds file length {total}"),
        ));
    }
    let avail = total - start;
    let len = match length {
        Some(n) if n > avail => {
            return Err((
                NetErrorKind::InvalidInput,
                format!("upload length {n} exceeds remaining bytes {avail}"),
            ));
        }
        Some(n) => n,
        None => avail,
    };
    let len_usize = usize::try_from(len).map_err(|_| {
        (
            NetErrorKind::InvalidInput,
            format!("upload slice length {len} exceeds addressable memory"),
        )
    })?;
    if start > 0 {
        f.seek(SeekFrom::Start(start))
            .map_err(|e| (NetErrorKind::Other, format!("seek upload file {path}: {e}")))?;
    }
    let mut buf = vec![0u8; len_usize];
    if len_usize > 0 {
        f.read_exact(&mut buf)
            .map_err(|e| (NetErrorKind::Other, format!("read upload file {path}: {e}")))?;
    }
    Ok(buf)
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn write_file_atomic(path: &str, bytes: &[u8]) -> Result<u64, String> {
    let dest = Path::new(path);
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = PathBuf::from(format!("{path}.exact-tmp-{}-{seq}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("create {}: {e}", tmp.display()))?;
    if let Err(e) = file.write_all(bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write {}: {e}", tmp.display()));
    }
    drop(file);
    #[cfg(unix)]
    let rename_res = fs::rename(&tmp, dest);
    #[cfg(not(unix))]
    let rename_res = fs::rename(&tmp, dest).or_else(|_| {
        let _ = fs::remove_file(dest);
        fs::rename(&tmp, dest)
    });
    if let Err(e) = rename_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("publish {}: {e}", dest.display()));
    }
    Ok(bytes.len() as u64)
}

// ---------------------------------------------------------------------------
// Persisted hostless test background transfers (survive `reload`)
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize, Deserialize)]
struct PersistedTransfer {
    id: String,
    direction: String,
    url: String,
    file_path: String,
    state: String,
    bytes_done: u64,
    bytes_total: Option<u64>,
    status: Option<u16>,
    error: Option<String>,
    #[serde(default)]
    response_headers: Vec<(String, String)>,
    #[serde(default)]
    response_body_b64: Option<String>,
    #[serde(default)]
    finished_at_ms: Option<u64>,
}

struct StoredRecord {
    info: TransferInfo,
    finished_at_ms: Option<u64>,
}

struct TransferStore {
    file: PathBuf,
    records: BTreeMap<String, StoredRecord>,
    active: BTreeMap<String, (u64, Arc<dyn AsyncHttpClient>)>,
    listener: Option<OnTransferUpdate>,
}

pub(crate) struct TestTransferBackend {
    store: Arc<Mutex<TransferStore>>,
    make_client: Arc<MakeClient>,
    next_hop: AtomicU64,
}

impl TestTransferBackend {
    pub fn open(store_dir: PathBuf, make_client: Arc<MakeClient>) -> Arc<Self> {
        let _ = fs::create_dir_all(&store_dir);
        let file = store_dir.join("bg-transfers.json");
        let mut records = load_transfers(&file);
        let now = now_epoch_ms();
        let mut dirty = false;
        // Any record persisted as queued/running without a live task on reopen becomes failed.
        for rec in records.values_mut() {
            if matches!(
                rec.info.state,
                TransferState::Queued | TransferState::Running
            ) {
                rec.info.state = TransferState::Failed;
                rec.info.error = Some("transfer interrupted before completion".into());
                rec.finished_at_ms = Some(now);
                dirty = true;
            }
        }
        if prune_finished(&mut records, now) {
            dirty = true;
        }
        if dirty {
            save_transfers(&file, &records);
        }
        Arc::new(Self {
            store: Arc::new(Mutex::new(TransferStore {
                file,
                records,
                active: BTreeMap::new(),
                listener: None,
            })),
            make_client,
            next_hop: AtomicU64::new(1 << 40),
        })
    }
}

impl BackgroundTransferBackend for TestTransferBackend {
    fn set_listener(&self, on_update: OnTransferUpdate) {
        self.store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .listener = Some(on_update);
    }

    fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError> {
        let origin = parse_origin(&spec.url).map_err(TransferOpError::invalid)?;
        let total = if spec.direction == TransferDirection::Upload {
            let meta = fs::metadata(&spec.file_path).map_err(|e| {
                TransferOpError::invalid(format!("upload file {}: {e}", spec.file_path))
            })?;
            Some(meta.len())
        } else {
            None
        };
        let client = (self.make_client)().map_err(TransferOpError::transfer)?;
        let info = TransferInfo {
            id: spec.id.clone(),
            direction: spec.direction,
            url: spec.url.clone(),
            file_path: spec.file_path.clone(),
            state: TransferState::Running,
            bytes_done: 0,
            bytes_total: total,
            status: None,
            error: None,
            response_headers: Vec::new(),
            response_body: None,
        };
        let hop_id = self.next_hop.fetch_add(1, Ordering::Relaxed);
        {
            let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = st.records.get(&spec.id) {
                if matches!(
                    existing.info.state,
                    TransferState::Queued | TransferState::Running
                ) {
                    return Err(TransferOpError::already_running(&spec.id));
                }
            }
            st.records.insert(
                spec.id.clone(),
                StoredRecord {
                    info: info.clone(),
                    finished_at_ms: None,
                },
            );
            st.active.insert(spec.id.clone(), (hop_id, client.clone()));
            save_transfers(&st.file, &st.records);
        }

        let (body, dest, writes) = match spec.direction {
            TransferDirection::Upload => (
                HopBody::File {
                    path: spec.file_path.clone(),
                    start: 0,
                    length: None,
                },
                HopDest::Stream,
                true,
            ),
            TransferDirection::Download => (
                HopBody::Empty,
                HopDest::File {
                    path: spec.file_path.clone(),
                },
                !matches!(spec.method, HttpMethod::Get | HttpMethod::Head),
            ),
        };
        let req = HopRequest {
            url: spec.url,
            origin,
            method: spec.method,
            headers: spec.headers,
            body,
            dest,
            timeout: HopTimeout::Idle,
            writes,
            report_progress: true,
            tag: abi::SESSION,
        };
        let store = self.store.clone();
        let id = spec.id;
        let client_ref = client.clone();
        struct ReplyAcc {
            status: Option<u16>,
            headers: Vec<(String, String)>,
            body: Vec<u8>,
        }
        let reply_acc = Arc::new(Mutex::new(ReplyAcc {
            status: None,
            headers: Vec::new(),
            body: Vec::new(),
        }));
        client.start(
            hop_id,
            req,
            Arc::new(move |ev| match ev {
                HopEvent::Head { status, headers } => {
                    let mut acc = reply_acc.lock().unwrap_or_else(|e| e.into_inner());
                    acc.status = Some(status);
                    acc.headers = headers;
                }
                HopEvent::Progress {
                    bytes_done,
                    bytes_total,
                    ..
                } => {
                    emit_bg_progress(&store, &id, bytes_done, bytes_total);
                }
                HopEvent::Chunk { bytes, done } => {
                    {
                        let mut acc = reply_acc.lock().unwrap_or_else(|e| e.into_inner());
                        if !bytes.is_empty() && acc.body.len() < TRANSFER_MAX_REPLY_BODY {
                            let take = (TRANSFER_MAX_REPLY_BODY - acc.body.len()).min(bytes.len());
                            acc.body.extend_from_slice(&bytes[..take]);
                        }
                    }
                    if !done {
                        client_ref.read_next(hop_id);
                        return;
                    }
                    if spec.direction == TransferDirection::Upload {
                        let (status, headers, body) = {
                            let mut acc = reply_acc.lock().unwrap_or_else(|e| e.into_inner());
                            (
                                acc.status,
                                std::mem::take(&mut acc.headers),
                                Some(std::mem::take(&mut acc.body)),
                            )
                        };
                        let ok_status = status.is_none_or(|s| (200..300).contains(&s));
                        finish_bg(
                            &store,
                            &id,
                            if ok_status {
                                TransferState::Completed
                            } else {
                                TransferState::Failed
                            },
                            total.unwrap_or(0),
                            total,
                            status,
                            if ok_status {
                                None
                            } else {
                                Some(format!("HTTP {}", status.unwrap_or(0)))
                            },
                            headers,
                            body,
                        );
                    }
                }
                HopEvent::FileDone { bytes_written } => {
                    let (status, headers) = {
                        let mut acc = reply_acc.lock().unwrap_or_else(|e| e.into_inner());
                        (acc.status, std::mem::take(&mut acc.headers))
                    };
                    let ok_status = status.is_none_or(|s| (200..300).contains(&s));
                    if ok_status {
                        finish_bg(
                            &store,
                            &id,
                            TransferState::Completed,
                            bytes_written,
                            Some(bytes_written),
                            status,
                            None,
                            headers,
                            None,
                        );
                    } else {
                        finish_bg(
                            &store,
                            &id,
                            TransferState::Failed,
                            0,
                            None,
                            status,
                            Some(format!("HTTP {}", status.unwrap_or(0))),
                            headers,
                            None,
                        );
                    }
                }
                HopEvent::Failed(err) => {
                    let (status, headers) = {
                        let mut acc = reply_acc.lock().unwrap_or_else(|e| e.into_inner());
                        (acc.status, std::mem::take(&mut acc.headers))
                    };
                    finish_bg(
                        &store,
                        &id,
                        TransferState::Failed,
                        0,
                        total,
                        status,
                        Some(err.message),
                        headers,
                        None,
                    );
                }
                HopEvent::BodyWant { .. } => {}
            }),
        );
        Ok(info)
    }

    fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError> {
        let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if prune_finished(&mut st.records, now_epoch_ms()) {
            save_transfers(&st.file, &st.records);
        }
        Ok(st.records.values().map(|r| r.info.clone()).collect())
    }

    fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError> {
        let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if prune_finished(&mut st.records, now_epoch_ms()) {
            save_transfers(&st.file, &st.records);
        }
        Ok(st.records.get(id).map(|r| r.info.clone()))
    }

    fn cancel(&self, id: &str) -> Result<bool, TransferOpError> {
        let (hop, cb, update) = {
            let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let Some(rec) = st.records.get_mut(id) else {
                return Ok(false);
            };
            if !matches!(
                rec.info.state,
                TransferState::Queued | TransferState::Running
            ) {
                return Ok(false);
            }
            rec.info.state = TransferState::Cancelled;
            rec.finished_at_ms = Some(now_epoch_ms());
            let done = rec.info.bytes_done;
            let total = rec.info.bytes_total;
            let status = rec.info.status;
            prune_finished(&mut st.records, now_epoch_ms());
            save_transfers(&st.file, &st.records);
            let hop = st.active.remove(id);
            (
                hop,
                st.listener.clone(),
                TransferUpdate {
                    id: id.to_owned(),
                    kind: TransferEventKind::Cancelled,
                    bytes_done: done,
                    bytes_total: total,
                    status,
                    error: None,
                    response_headers: Vec::new(),
                    response_body: None,
                },
            )
        };
        if let Some((hop_id, client)) = hop {
            client.cancel(hop_id);
        }
        if let Some(cb) = cb {
            cb(update);
        }
        Ok(true)
    }

    fn forget(&self, id: &str) -> Result<bool, TransferOpError> {
        let mut st = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let removable = st.records.get(id).is_some_and(|r| {
            !matches!(r.info.state, TransferState::Queued | TransferState::Running)
        });
        if !removable {
            return Ok(false);
        }
        st.records.remove(id);
        save_transfers(&st.file, &st.records);
        Ok(true)
    }
}

fn emit_bg_progress(
    store: &Mutex<TransferStore>,
    id: &str,
    bytes_done: u64,
    bytes_total: Option<u64>,
) {
    let (cb, update) = {
        let mut st = store.lock().unwrap_or_else(|e| e.into_inner());
        let Some(rec) = st.records.get_mut(id) else {
            return;
        };
        if rec.info.state != TransferState::Running {
            return;
        }
        rec.info.bytes_done = bytes_done;
        if bytes_total.is_some() {
            rec.info.bytes_total = bytes_total;
        }
        let total = rec.info.bytes_total;
        (
            st.listener.clone(),
            TransferUpdate {
                id: id.to_owned(),
                kind: TransferEventKind::Progress,
                bytes_done,
                bytes_total: total,
                status: None,
                error: None,
                response_headers: Vec::new(),
                response_body: None,
            },
        )
    };
    if let Some(cb) = cb {
        cb(update);
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_bg(
    store: &Mutex<TransferStore>,
    id: &str,
    state: TransferState,
    bytes_done: u64,
    bytes_total: Option<u64>,
    status: Option<u16>,
    error: Option<String>,
    response_headers: Vec<(String, String)>,
    response_body: Option<Vec<u8>>,
) {
    let (cb, update) = {
        let mut st = store.lock().unwrap_or_else(|e| e.into_inner());
        st.active.remove(id);
        let Some(rec) = st.records.get_mut(id) else {
            return;
        };
        if rec.info.state == TransferState::Cancelled {
            return;
        }
        rec.info.state = state;
        rec.info.bytes_done = bytes_done;
        if bytes_total.is_some() {
            rec.info.bytes_total = bytes_total;
        }
        if status.is_some() {
            rec.info.status = status;
        }
        rec.info.error = error.clone();
        rec.info.response_headers = response_headers.clone();
        rec.info.response_body = response_body.clone();
        rec.finished_at_ms = Some(now_epoch_ms());
        let done = rec.info.bytes_done;
        let total = rec.info.bytes_total;
        let st_code = rec.info.status;
        prune_finished(&mut st.records, now_epoch_ms());
        save_transfers(&st.file, &st.records);
        let kind = match state {
            TransferState::Completed => TransferEventKind::Completed,
            TransferState::Failed => TransferEventKind::Failed,
            TransferState::Cancelled => TransferEventKind::Cancelled,
            _ => TransferEventKind::Progress,
        };
        (
            st.listener.clone(),
            TransferUpdate {
                id: id.to_owned(),
                kind,
                bytes_done: done,
                bytes_total: total,
                status: st_code,
                error,
                response_headers,
                response_body,
            },
        )
    };
    if let Some(cb) = cb {
        cb(update);
    }
}

fn prune_finished(records: &mut BTreeMap<String, StoredRecord>, now_ms: u64) -> bool {
    let mut removed = false;
    let cutoff = now_ms.saturating_sub(TRANSFER_TTL_MS);
    let mut finished: Vec<(u64, String)> = Vec::new();
    for (id, rec) in records.iter() {
        if !matches!(
            rec.info.state,
            TransferState::Queued | TransferState::Running
        ) {
            let ts = rec.finished_at_ms.unwrap_or(now_ms);
            if ts < cutoff {
                finished.push((0, id.clone()));
            } else {
                finished.push((ts, id.clone()));
            }
        }
    }
    for (ts, id) in &finished {
        if *ts == 0 {
            records.remove(id);
            removed = true;
        }
    }
    let mut remaining: Vec<(u64, String)> =
        finished.into_iter().filter(|(ts, _)| *ts != 0).collect();
    if remaining.len() > TRANSFER_MAX_FINISHED {
        remaining.sort_by_key(|(ts, _)| *ts);
        let excess = remaining.len() - TRANSFER_MAX_FINISHED;
        for (_, id) in remaining.into_iter().take(excess) {
            records.remove(&id);
            removed = true;
        }
    }
    removed
}

fn parse_origin(url: &str) -> Result<Origin, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| format!("invalid transfer URL: {url}"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            (h, port)
        } else {
            (authority, if scheme == "https" { 443 } else { 80 })
        }
    } else {
        (authority, if scheme == "https" { 443 } else { 80 })
    };
    Ok(Origin::new(scheme, host, port))
}

fn save_transfers(path: &Path, map: &BTreeMap<String, StoredRecord>) {
    let rows: Vec<PersistedTransfer> = map
        .values()
        .map(|r| PersistedTransfer {
            id: r.info.id.clone(),
            direction: r.info.direction.as_str().to_owned(),
            url: r.info.url.clone(),
            file_path: r.info.file_path.clone(),
            state: r.info.state.as_str().to_owned(),
            bytes_done: r.info.bytes_done,
            bytes_total: r.info.bytes_total,
            status: r.info.status,
            error: r.info.error.clone(),
            response_headers: r.info.response_headers.clone(),
            response_body_b64: r.info.response_body.as_deref().map(b64_encode),
            finished_at_ms: r.finished_at_ms,
        })
        .collect();
    if let Ok(bytes) = serde_json::to_vec(&rows) {
        let _ = write_file_atomic(&path.to_string_lossy(), &bytes);
    }
}

fn load_transfers(path: &Path) -> BTreeMap<String, StoredRecord> {
    let mut map = BTreeMap::new();
    let Ok(bytes) = fs::read(path) else {
        return map;
    };
    let Ok(rows) = serde_json::from_slice::<Vec<PersistedTransfer>>(&bytes) else {
        return map;
    };
    for row in rows {
        let (Some(dir), Some(state)) = (
            TransferDirection::parse(&row.direction),
            TransferState::parse(&row.state),
        ) else {
            continue;
        };
        let response_body = row.response_body_b64.as_deref().and_then(b64_decode);
        map.insert(
            row.id.clone(),
            StoredRecord {
                info: TransferInfo {
                    id: row.id,
                    direction: dir,
                    url: row.url,
                    file_path: row.file_path,
                    state,
                    bytes_done: row.bytes_done,
                    bytes_total: row.bytes_total,
                    status: row.status,
                    error: row.error,
                    response_headers: row.response_headers,
                    response_body,
                },
                finished_at_ms: row.finished_at_ms,
            },
        );
    }
    map
}
