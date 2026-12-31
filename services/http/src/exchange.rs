//! Event-driven streaming HTTP exchange state machine and pooled asynchronous client trait for
//! compiled app code (LLP 1279, LLP 1279.000 D4). Shares header validation, grant admission,
//! literal private-IP blocking, cross-origin credential stripping, method-override write rules,
//! and manual redirect rules with [`crate::ExactHttpCarrier`] (P11).

use crate::{
    address::check_host_without_dns, apply_redirect, check_request_headers, header_bytes,
    is_write_request, prepare_hop_admission, reply_too_large, CarrierError,
};
use exact_grants::{HttpMethod, Origin};
use exact_service_authority::{BudgetLease, CapSecSession};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long one HTTP hop may wait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HopTimeout {
    /// End only silence (no bytes moving for the platform idle default), not a long transfer.
    #[default]
    Idle,
    /// No time limit.
    None,
    /// End the hop after at most this many milliseconds in all.
    LimitMs(u64),
}

/// How the request body of one HTTP hop is supplied to an [`AsyncHttpClient`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HopBody {
    Empty,
    /// Complete in-memory body shared across hops without cloning bytes.
    Bytes(Arc<[u8]>),
    /// Incremental request body pushed via [`AsyncHttpClient::push_body`].
    /// `length` is `Some(n)` for a known-length stream, or `None` for chunked / HTTP/2 streaming.
    Stream {
        length: Option<u64>,
    },
    /// Direct upload from a local file path (`[start, start + length)` or to EOF when `None`).
    File {
        path: String,
        start: u64,
        length: Option<u64>,
    },
}

impl HopBody {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            Self::Empty
        } else {
            Self::Bytes(Arc::from(bytes))
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Bytes(b) => b.is_empty(),
            Self::Stream { length: Some(0) } => true,
            Self::Stream { .. } => false,
            Self::File {
                length: Some(0), ..
            } => true,
            Self::File { .. } => false,
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Bytes(b) => b,
            _ => &[],
        }
    }

    pub fn in_memory_len(&self) -> usize {
        match self {
            Self::Bytes(b) => b.len(),
            _ => 0,
        }
    }

    pub fn file_len(&self) -> u64 {
        match self {
            Self::File {
                length: Some(n), ..
            } => *n,
            _ => 0,
        }
    }
}

/// Where the response body of one HTTP hop goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HopDest {
    /// Pull-based chunks via [`HopEvent::Chunk`]. The hop starts with credit for one response
    /// chunk so small replies finish without an extra round trip; further chunks wait for
    /// [`AsyncHttpClient::read_next`].
    Stream,
    /// Write a 2xx response body straight to a staged file published at `path` on EOF.
    /// Non-2xx responses deliver `Head` followed by `FileDone { bytes_written: 0 }` without
    /// modifying `path`.
    File { path: String },
}

/// Structured network error classification shared across every host (matches `EXACT_NET_ERR_*`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetErrorKind {
    #[default]
    Other = 0,
    Timeout = 1,
    NoConnection = 2,
    NameNotFound = 3,
    Tls = 4,
    RefusedByGrant = 5,
    Cancelled = 6,
    HttpStatus = 7,
    InvalidInput = 8,
    Protocol = 9,
}

impl NetErrorKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Timeout,
            2 => Self::NoConnection,
            3 => Self::NameNotFound,
            4 => Self::Tls,
            5 => Self::RefusedByGrant,
            6 => Self::Cancelled,
            7 => Self::HttpStatus,
            8 => Self::InvalidInput,
            9 => Self::Protocol,
            _ => Self::Other,
        }
    }

    /// Best-effort fallback classification for error strings when a platform code was not mapped.
    pub fn classify_message(msg: &str) -> Self {
        let lower = msg.to_ascii_lowercase();
        if lower.contains("timed out") || lower.contains("timeout") {
            Self::Timeout
        } else if lower.contains("cancelled")
            || lower.contains("canceled")
            || lower.contains("dropped")
        {
            Self::Cancelled
        } else if lower.contains("outside grants")
            || lower.contains("denied")
            || lower.contains("local network")
            || lower.contains("use https for")
            || lower.contains("use wss for")
        {
            Self::RefusedByGrant
        } else if lower.contains("dns")
            || lower.contains("name not resolved")
            || lower.contains("unknownhost")
            || lower.contains("could not resolve")
            || lower.contains("cannot find host")
            || lower.contains("no such host")
            || lower.contains("nodename nor servname")
            || lower.contains("name or service not known")
        {
            Self::NameNotFound
        } else if lower.contains("tls")
            || lower.contains("ssl")
            || lower.contains("certificate")
            || lower.contains("handshake")
            || lower.contains("x509")
        {
            Self::Tls
        } else if lower.contains("connection refused")
            || lower.contains("cannot connect")
            || lower.contains("connection reset")
            || lower.contains("network is unreachable")
            || lower.contains("offline")
            || lower.contains("broken pipe")
            || lower.contains("connection closed")
            || lower.contains("connection lost")
            || lower.contains("socket closed")
        {
            Self::NoConnection
        } else if lower.contains("too many http redirects")
            || lower.contains("malformed")
            || lower.contains("truncated")
            || lower.contains("streaming request body")
        {
            Self::Protocol
        } else {
            Self::Other
        }
    }
}

/// Classifies a Rust `std::io::Error` into a [`NetErrorKind`].
pub fn classify_io_error(err: &std::io::Error) -> NetErrorKind {
    use std::io::ErrorKind;
    match err.kind() {
        ErrorKind::TimedOut => NetErrorKind::Timeout,
        ErrorKind::ConnectionRefused
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected
        | ErrorKind::BrokenPipe
        | ErrorKind::HostUnreachable
        | ErrorKind::NetworkUnreachable
        | ErrorKind::NetworkDown
        | ErrorKind::UnexpectedEof => NetErrorKind::NoConnection,
        ErrorKind::InvalidInput => NetErrorKind::InvalidInput,
        ErrorKind::InvalidData => NetErrorKind::Protocol,
        _ => NetErrorKind::classify_message(&err.to_string()),
    }
}

/// Classifies a [`CarrierError`] into a [`NetErrorKind`].
pub fn classify_carrier_error(err: &CarrierError) -> NetErrorKind {
    match err {
        CarrierError::Denied(_) => NetErrorKind::RefusedByGrant,
        CarrierError::InvalidInput(_) => NetErrorKind::InvalidInput,
        CarrierError::HeapBudgetExceeded(_) => NetErrorKind::Protocol,
        CarrierError::Transport(msg) => NetErrorKind::classify_message(msg),
    }
}

/// Structured transport failure emitted by an [`AsyncHttpClient`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HopError {
    pub kind: NetErrorKind,
    pub message: String,
}

impl HopError {
    pub fn new(kind: NetErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn classified(message: impl Into<String>) -> Self {
        let message = message.into();
        let kind = NetErrorKind::classify_message(&message);
        Self { kind, message }
    }
}

impl From<String> for HopError {
    fn from(message: String) -> Self {
        Self::classified(message)
    }
}

impl From<&str> for HopError {
    fn from(message: &str) -> Self {
        Self::classified(message)
    }
}

/// One non-redirecting HTTP hop handed to an [`AsyncHttpClient`].
#[derive(Clone, Debug)]
pub struct HopRequest {
    pub url: String,
    pub origin: Origin,
    pub method: HttpMethod,
    pub headers: Vec<(String, String)>,
    pub body: HopBody,
    pub dest: HopDest,
    pub timeout: HopTimeout,
    /// True when the request is a write (any method other than GET/HEAD, or a method-override
    /// header asking for a write); the client must send it at most once and must not retry after
    /// a dropped connection.
    pub writes: bool,
    /// True when the caller attached a progress callback and wants `HopEvent::Progress` updates.
    pub report_progress: bool,
    /// Caller-chosen tag passed through untouched across every hop, including redirects.
    pub tag: u64,
}

/// Incremental events delivered by an [`AsyncHttpClient`] for one hop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HopEvent {
    /// Response status and headers arrived (delivered at most once before any `Chunk`/`FileDone`).
    Head {
        status: u16,
        headers: Vec<(String, String)>,
    },
    /// Next response chunk for [`HopDest::Stream`]. `done == true` ends the hop.
    Chunk { bytes: Vec<u8>, done: bool },
    /// Transport is ready for up to `max_bytes` of request body for [`HopBody::Stream`].
    BodyWant { max_bytes: usize },
    /// Foreground upload (`upload == true`) or download (`upload == false`) byte progress.
    Progress {
        upload: bool,
        bytes_done: u64,
        bytes_total: Option<u64>,
    },
    /// Final completion of [`HopDest::File`].
    FileDone { bytes_written: u64 },
    /// Terminal failure of the hop (no further events arrive after this).
    Failed(HopError),
}

/// Event callback invoked from any transport thread for one hop.
pub type OnHopEvent = Arc<dyn Fn(HopEvent) + Send + Sync>;

/// One library opening's pooled asynchronous streaming HTTP client (P12: no process-wide state).
///
/// Dropping the client cancels all in-flight hops and closes its connection pool. Implementations
/// must not follow HTTP redirects internally and must not retry a write (`req.writes`) after a
/// dropped connection.
pub trait AsyncHttpClient: Send + Sync {
    /// Start one non-redirecting hop identified by `id` (unique within this client) without
    /// blocking on network I/O. Calls `on_event` from any thread until `Chunk { done: true }`,
    /// `FileDone`, `Failed`, or [`Self::cancel`].
    fn start(&self, id: u64, req: HopRequest, on_event: OnHopEvent);

    /// Pull the next response chunk for an in-flight [`HopDest::Stream`] hop.
    fn read_next(&self, id: u64);

    /// Push the next request body chunk (and/or `eof`) for an in-flight [`HopBody::Stream`] hop.
    fn push_body(&self, id: u64, bytes: Vec<u8>, eof: bool);

    /// Cancel an in-flight hop previously started with `id`. Safe if `id` already finished.
    fn cancel(&self, id: u64);
}

/// One admitted hop awaiting its transport events while holding its budget lease.
pub struct AdmittedHop {
    pub request: HopRequest,
    lease: BudgetLease,
    response_bytes: u64,
}

/// Decision after inspecting a hop's response head (`status` and `headers`).
#[derive(Debug, PartialEq, Eq)]
pub enum HeadOutcome {
    Final {
        status: u16,
        headers: Vec<(String, String)>,
    },
    Redirect,
}

/// Non-blocking state machine for one logical HTTP request across manual redirects.
pub struct HttpExchange {
    session: CapSecSession,
    principal: String,
    epoch: u64,
    url: String,
    method: HttpMethod,
    headers: Vec<(String, String)>,
    body: HopBody,
    dest: HopDest,
    max_bytes: Option<usize>,
    timeout: HopTimeout,
    deadline: Option<Instant>,
    prev_origin: Option<Origin>,
    hop: usize,
    report_progress: bool,
    tag: u64,
}

impl HttpExchange {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        session: CapSecSession,
        principal: impl Into<String>,
        url: impl Into<String>,
        method_str: &str,
        headers: Vec<(String, String)>,
        body: HopBody,
        dest: HopDest,
        max_bytes: Option<usize>,
        timeout: HopTimeout,
    ) -> Result<Self, CarrierError> {
        check_request_headers(&headers)?;
        let method = HttpMethod::parse(method_str).ok_or_else(|| {
            CarrierError::InvalidInput(format!("unsupported HTTP method `{method_str}`"))
        })?;
        let deadline = match timeout {
            HopTimeout::LimitMs(ms) => Some(Instant::now() + Duration::from_millis(ms)),
            HopTimeout::Idle | HopTimeout::None => None,
        };
        let epoch = session.session_epoch();
        Ok(Self {
            session,
            principal: principal.into(),
            epoch,
            url: url.into(),
            method,
            headers,
            body,
            dest,
            max_bytes,
            timeout,
            deadline,
            prev_origin: None,
            hop: 0,
            report_progress: false,
            tag: 0,
        })
    }

    /// Enables foreground upload/download progress events on every hop of this exchange.
    pub fn with_progress(mut self, report_progress: bool) -> Self {
        self.report_progress = report_progress;
        self
    }

    /// Attaches a caller-chosen tag carried through every [`HopRequest`], including redirects.
    pub fn with_tag(mut self, tag: u64) -> Self {
        self.tag = tag;
        self
    }

    /// Admit the next hop against grants, cross-origin credential stripping, local-network
    /// redirect boundaries, method-override checks, and zero-relay private/metadata IP checks.
    pub fn next_hop(&mut self) -> Result<AdmittedHop, CarrierError> {
        let timeout = match self.deadline {
            Some(_) if self.hop == 0 => self.timeout,
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(CarrierError::Transport("The request timed out.".into()));
                }
                let ms = remaining.as_millis().clamp(1, u128::from(u64::MAX)) as u64;
                HopTimeout::LimitMs(ms)
            }
            None => self.timeout,
        };
        let (origin, normalized_url, lease) = prepare_hop_admission(
            &self.session,
            &self.principal,
            self.epoch,
            &self.url,
            self.method,
            &mut self.headers,
            self.body.in_memory_len(),
            self.body.file_len(),
            self.max_bytes,
            self.prev_origin.as_ref(),
        )?;
        check_host_without_dns(&self.session, &self.principal, &origin, self.method)?;
        let writes = is_write_request(self.method.as_str(), &self.headers);
        let request = HopRequest {
            url: normalized_url,
            origin,
            method: self.method,
            headers: self.headers.clone(),
            body: self.body.clone(),
            dest: self.dest.clone(),
            timeout,
            writes,
            report_progress: self.report_progress,
            tag: self.tag,
        };
        Ok(AdmittedHop {
            request,
            lease,
            response_bytes: 0,
        })
    }

    /// Account for a hop's response head and decide whether it is final or a redirect.
    pub fn accept_head(
        &mut self,
        admitted: &mut AdmittedHop,
        status: u16,
        headers: Vec<(String, String)>,
    ) -> Result<HeadOutcome, CarrierError> {
        let head_size = header_bytes(&headers).saturating_add(3) as u64;
        self.debit_response(admitted, head_size)?;
        let mut dummy_body = Vec::new();
        if let Some((next_url, body_cleared)) = apply_redirect(
            self.hop,
            status,
            &headers,
            &admitted.request.url,
            &mut self.method,
            &mut self.headers,
            &mut dummy_body,
        )? {
            if body_cleared {
                self.body = HopBody::Empty;
            } else if matches!(self.body, HopBody::Stream { .. }) {
                return Err(CarrierError::Transport(
                    "cannot follow redirect for a streaming request body".into(),
                ));
            }
            self.hop += 1;
            self.prev_origin = Some(admitted.request.origin.clone());
            self.url = next_url;
            return Ok(HeadOutcome::Redirect);
        }
        Ok(HeadOutcome::Final { status, headers })
    }

    /// Debit incremental response bytes against the hop's budget lease and `max_bytes`.
    pub fn debit_response(
        &self,
        admitted: &mut AdmittedHop,
        byte_count: u64,
    ) -> Result<(), CarrierError> {
        let next_total = admitted.response_bytes.saturating_add(byte_count);
        if let Some(max) = self.max_bytes {
            if next_total > max as u64 {
                return Err(CarrierError::HeapBudgetExceeded(reply_too_large(max)));
            }
        }
        admitted.response_bytes = next_total;
        self.session
            .debit_response_bytes(&admitted.lease, byte_count)
            .map_err(CarrierError::Denied)
    }

    /// Map a transport failure while still reporting session revocation first.
    pub fn fail_hop(&self, admitted: &AdmittedHop, error: HopError) -> (NetErrorKind, String) {
        if let Err(denial) = self.session.debit_response_bytes(&admitted.lease, 0) {
            return (
                NetErrorKind::RefusedByGrant,
                format!(
                    "{} is outside grants in app.json: {}",
                    admitted.request.url, denial.operation_summary
                ),
            );
        }
        (error.kind, error.message)
    }
}
