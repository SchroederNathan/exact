#![forbid(unsafe_code)]
//! Commit-level HTTP carrier rules shared by TypeScript and compiled app code (LLP 1279.000 D4):
//! manual redirect loop with grant re-admission on every hop, connect-time resolved-IP SSRF and
//! cloud-metadata checks, cross-origin credential header stripping, request and response byte
//! limits, request cancellation tables, and app-file uploads and downloads.

mod address;
pub mod download;
mod exchange;
mod socket;
pub mod transfer;
pub mod upload;

use address::crosses_local_network;
pub use address::{
    check_resolved_ips, is_disallowed_metadata_ip, is_globally_routable_ip, is_localhost,
};
use download::{Download, StagedFile, Written};
use exact_grants::{origin_of, Operation};
pub use exact_grants::{policy::APP_PRINCIPAL, HttpMethod, Origin};
pub use exact_service_authority::CapSecSession;
use exact_service_authority::{BudgetDebit, BudgetLease, DenialReason, DenialRecord};

/// Builds a resolved `CapSecSession` for `net.fetch` grant lines, returning `Ok(None)` when no
/// `net.fetch` lines are present.
pub fn fetch_session_from_grants(grants: &str) -> Result<Option<CapSecSession>, String> {
    let fetch: Vec<_> = grants
        .lines()
        .filter(|line| line.split_whitespace().next() == Some("net.fetch"))
        .collect();
    if fetch.is_empty() {
        return Ok(None);
    }
    let policy = exact_grants::policy::AppGrantPolicy {
        app: exact_grants::GrantSet::parse(&fetch.join("\n"))?,
        ..exact_grants::policy::AppGrantPolicy::empty()
    }
    .resolve(&Default::default())
    .map_err(|why| why.join("; "))?;
    Ok(Some(CapSecSession::new(Arc::new(policy))))
}
pub use exchange::{
    classify_carrier_error, classify_io_error, AdmittedHop, AsyncHttpClient, HeadOutcome, HopBody,
    HopDest, HopError, HopEvent, HopRequest, HopTimeout, HttpExchange, NetErrorKind, OnHopEvent,
};
pub use socket::SocketGrants;
use std::collections::BTreeMap;
use std::io::Read;
use std::net::IpAddr;
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::Arc;
pub use transfer::{
    admit_transfer, b64_decode, b64_encode, generate_transfer_id, now_epoch_ms,
    BackgroundTransferBackend, OnTransferUpdate, TransferDirection, TransferEventKind,
    TransferInfo, TransferNotification, TransferOpError, TransferSpec, TransferState,
    TransferUpdate, ERR_ALREADY_RUNNING, TRANSFER_MAX_FINISHED, TRANSFER_MAX_REPLY_BODY,
    TRANSFER_TTL_MS,
};
use upload::{FilePart, RequestBody, Upload};
use url::Url;

const MAX_REDIRECT_HOPS: usize = 10;

/// Grant suggestion emitted when a granted host resolves to a local-network address.
pub const LOCAL_NETWORK_GRANT: &str = "net.fetch local-network";
const SOCKET_LOCAL_NETWORK_GRANT: &str = "net.websocket local-network";

/// Only the transport can set the authority, framing and connection fields.
const TRANSPORT_HEADERS: [&str; 10] = [
    "connection",
    "content-length",
    "expect",
    "host",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Format the byte-limit refusal when a request body or its headers exceed `max_bytes`.
pub fn request_too_large(max_bytes: usize) -> String {
    format!("the body is larger than the {max_bytes} bytes the app can take now")
}

/// Format the byte-limit refusal when a reply exceeds `max_bytes`.
pub fn reply_too_large(max_bytes: usize) -> String {
    format!("the reply is larger than the {max_bytes} bytes the app can take now")
}

fn header_bytes(headers: &[(String, String)]) -> usize {
    headers.iter().fold(0usize, |n, (k, v)| {
        n.saturating_add(k.len()).saturating_add(v.len())
    })
}

/// Whether `name` is an HTTP method-override header.
pub fn is_method_override_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("x-http-method")
        || name.eq_ignore_ascii_case("x-http-method-override")
        || name.eq_ignore_ascii_case("x-method-override")
}

/// True when an HTTP request must be treated as a write: either `method` is not `GET`/`HEAD`, or
/// a method-override header (`X-HTTP-Method`, `X-HTTP-Method-Override`, `X-Method-Override`) asks
/// for a method other than `GET`/`HEAD`.
pub fn is_write_request(method: &str, headers: &[(String, String)]) -> bool {
    if !method.eq_ignore_ascii_case("GET") && !method.eq_ignore_ascii_case("HEAD") {
        return true;
    }
    headers.iter().any(|(name, value)| {
        is_method_override_header(name)
            && value.split(',').any(|part| {
                let tok = part.trim();
                !tok.is_empty()
                    && !tok.eq_ignore_ascii_case("GET")
                    && !tok.eq_ignore_ascii_case("HEAD")
            })
    })
}

/// RFC 9110 §5.1 and §5.5.
fn check_request_headers(headers: &[(String, String)]) -> Result<(), CarrierError> {
    for (name, value) in headers {
        let token = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
        if !token || value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
            return Err(CarrierError::InvalidInput(format!(
                "invalid request header {name:?}"
            )));
        }
        let lower = name.to_ascii_lowercase();
        if TRANSPORT_HEADERS.contains(&lower.as_str()) {
            return Err(CarrierError::InvalidInput(format!(
                "the transport sets the `{lower}` header"
            )));
        }
        if is_method_override_header(&lower) {
            for part in value.split(',') {
                let tok = part.trim();
                if tok.eq_ignore_ascii_case("CONNECT")
                    || tok.eq_ignore_ascii_case("TRACE")
                    || tok.eq_ignore_ascii_case("TRACK")
                {
                    return Err(CarrierError::InvalidInput(format!(
                        "forbidden HTTP method override `{tok}` in `{name}`"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Error returned by HTTP carriers (either structured capability denial or transport/bounds error).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarrierError {
    Denied(DenialRecord),
    InvalidInput(String),
    HeapBudgetExceeded(String),
    Transport(String),
}

/// Outbound HTTP request passed to [`HttpTransport`].
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub url: String,
    pub origin: Origin,
    /// Other checked addresses for this hop, in connection order. Only use them before sending.
    pub alternatives: Vec<IpAddr>,
    pub method: HttpMethod,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Sent instead of `body`, which is then empty. Only a transport that opens files gets one.
    pub file: Option<Arc<FilePart>>,
    /// A file or a reader takes the body as it arrives. Use an idle timeout.
    pub streaming: bool,
}

impl HttpRequest {
    pub fn peers(&self, first: IpAddr) -> impl Iterator<Item = std::net::SocketAddr> + '_ {
        std::iter::once(first)
            .chain(self.alternatives.iter().copied())
            .map(|ip| (ip, self.origin.port).into())
    }
}

/// Raw HTTP response returned by [`HttpTransport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse<B = Vec<u8>> {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: B,
}

/// Host HTTP transport abstraction with explicit connect-time DNS resolution hook so
/// [`ExactHttpCarrier`] enforces resolved-IP SSRF checks before any bytes are sent.
pub trait HttpTransport: Send + Sync {
    /// Resolve `host` to the IP addresses the transport will connect to.
    fn resolve_ips(&self, host: &str) -> Result<Vec<IpAddr>, String>;

    /// Open the regular file an `app:/` path names inside the app's own folders. The carrier has
    /// checked the `fs.read` grant.
    fn open_file(&self, _path: &str) -> Result<upload::AppFile, String> {
        Err(upload::NO_APP_FILES.into())
    }

    /// Start the file that will replace the one an `app:/` path names. The carrier has checked the
    /// `fs.write` grant.
    fn stage_file(&self, _path: &str) -> Result<Box<dyn StagedFile>, String> {
        Err(download::NO_REPLY_FILES.into())
    }

    /// Perform one non-redirecting HTTP hop (redirects must not be followed internally).
    /// Reserve the UTF-8 size of status and header fields before copying them.
    /// A second reservation only charges any increase in the reported total.
    fn send_hop(
        &self,
        req: &HttpRequest,
        resolved_ip: IpAddr,
        reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn Read>>, CarrierError>;
}

/// The session owner retains each issued capability while the worker can run its source.
/// A worker only borrows this table, so closing the session cancels even a blocked hop.
pub struct HttpCalls<C> {
    calls: std::sync::Mutex<BTreeMap<u64, (C, Option<Box<dyn Send>>)>>,
    current: std::sync::atomic::AtomicU64,
}

impl<C> Default for HttpCalls<C> {
    fn default() -> Self {
        Self {
            calls: Default::default(),
            current: Default::default(),
        }
    }
}

impl<C> HttpCalls<C> {
    pub fn issue(&self, ticket: u64, capability: C) {
        self.calls
            .lock()
            .unwrap()
            .insert(ticket, (capability, None));
    }

    pub fn finish(&self, tickets: impl Iterator<Item = u64>) {
        let mut calls = self.calls.lock().unwrap();
        for ticket in tickets {
            calls.remove(&ticket);
        }
    }

    pub fn retain(&self, live: impl Fn(&C) -> bool) {
        self.calls.lock().unwrap().retain(|_, (cap, _)| live(cap));
    }

    /// The serial worker selects a ticket on entry and again on every resume.
    pub fn enter(owner: &std::sync::Weak<Self>, ticket: u64) {
        if let Some(owner) = owner.upgrade() {
            owner
                .current
                .store(ticket, std::sync::atomic::Ordering::Release);
        }
    }

    /// Prepare without holding up the issuer. Only resume while retirement is excluded.
    pub fn start<T: Send + 'static>(
        owner: &std::sync::Weak<Self>,
        prepare: impl FnOnce() -> T,
        resume: impl FnOnce(&T),
    ) -> Result<PendingHop<C>, String> {
        let closed = "HTTP call cancelled";
        let ticket = owner
            .upgrade()
            .ok_or(closed)?
            .current
            .load(std::sync::atomic::Ordering::Acquire);
        let task = prepare();
        let calls = owner.upgrade().ok_or(closed)?;
        let mut issued = calls.calls.lock().unwrap();
        let (_, handle) = issued.get_mut(&ticket).ok_or(closed)?;
        resume(&task);
        *handle = Some(Box::new(task));
        Ok(PendingHop {
            owner: owner.clone(),
            ticket,
        })
    }
}

pub struct PendingHop<C> {
    owner: std::sync::Weak<HttpCalls<C>>,
    ticket: u64,
}

impl<C> Drop for PendingHop<C> {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.upgrade() {
            if let Some((_, task)) = owner.calls.lock().unwrap().get_mut(&self.ticket) {
                task.take();
            }
        }
    }
}

/// A streaming transport reserves the response head before sending it.
/// The body follows in bounded chunks and ends with one completion.
pub enum HttpEvent {
    Reserve(usize, SyncSender<()>),
    Head(u16, Vec<(String, String)>),
    Chunk(Vec<u8>),
    End(Result<(), String>),
}

/// The response body as the sender delivers it. Dropping it cancels the task.
struct HttpBody<C> {
    events: Receiver<HttpEvent>,
    chunk: std::io::Cursor<Vec<u8>>,
    _task: PendingHop<C>,
}

impl<C> Read for HttpBody<C> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.chunk.position() == self.chunk.get_ref().len() as u64 {
            match self.events.recv() {
                Ok(HttpEvent::Chunk(chunk)) => self.chunk = std::io::Cursor::new(chunk),
                Ok(HttpEvent::End(Err(error))) => return Err(std::io::Error::other(error)),
                Ok(HttpEvent::End(Ok(()))) => return Ok(0),
                _ => return Err(std::io::Error::other("HTTP response interrupted")),
            }
        }
        self.chunk.read(buf)
    }
}

impl<C: 'static> PendingHop<C> {
    /// Keep the task live until the carrier finishes reading or refuses the response.
    pub fn response(
        self,
        received: Receiver<HttpEvent>,
        reserve: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn Read>>, CarrierError> {
        let (status, headers) = loop {
            match received.recv() {
                Ok(HttpEvent::Reserve(bytes, allow)) => {
                    reserve(bytes)?;
                    let _ = allow.send(());
                }
                Ok(HttpEvent::Head(status, headers)) => break (status, headers),
                Ok(HttpEvent::End(Err(error))) => return Err(CarrierError::Transport(error)),
                _ => {
                    return Err(CarrierError::Transport(
                        "the HTTP sender ended without a response".into(),
                    ))
                }
            }
        };
        let body = HttpBody {
            events: received,
            chunk: Default::default(),
            _task: self,
        };
        Ok(HttpResponse {
            status,
            headers,
            body: Box::new(body),
        })
    }
}

/// Writes the body of a reply that was admitted under the lease.
pub(crate) type Save<'a> =
    Box<dyn FnOnce(&BudgetLease, Box<dyn Read>) -> Result<Written, CarrierError> + 'a>;

enum Destination {
    Collect(Option<Download>),
    Reader,
}

/// An admitted final HTTP response whose body is read incrementally under its budget lease.
pub struct AdmittedResponse<'a> {
    session: &'a CapSecSession,
    reply: HttpResponse<Box<dyn Read>>,
    lease: BudgetLease,
}

impl AdmittedResponse<'_> {
    /// Take the response status and headers, leaving an empty body.
    pub fn head(&mut self) -> HttpResponse {
        HttpResponse {
            status: self.reply.status,
            headers: std::mem::take(&mut self.reply.headers),
            body: Vec::new(),
        }
    }

    /// Read the next body bytes into `bytes`, debiting them against the response budget.
    pub fn read(&mut self, bytes: &mut [u8]) -> Result<usize, CarrierError> {
        read_admitted(self.session, &self.lease, &mut *self.reply.body, bytes)
    }
}

/// Commit-level HTTP carrier enforcing grant admission on every hop, connect-time resolved-IP
/// SSRF blocking, cross-origin credential stripping, and pre-buffer size reservation.
pub struct ExactHttpCarrier {
    session: CapSecSession,
    transport: Arc<dyn HttpTransport>,
    armed: Option<Arc<std::sync::atomic::AtomicBool>>,
}

impl ExactHttpCarrier {
    pub fn new(session: CapSecSession, transport: Arc<dyn HttpTransport>) -> Self {
        Self {
            session,
            transport,
            armed: None,
        }
    }

    /// Refuse every request while `armed` is clear.
    pub fn gated(mut self, armed: Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.armed = Some(armed);
        self
    }

    /// Execute an HTTP request with manual redirect re-admission and SSRF protection.
    pub fn fetch(
        &self,
        principal: &str,
        url: &str,
        method_str: &str,
        headers: Vec<(String, String)>,
        body: impl Into<RequestBody>,
        max_bytes: usize,
    ) -> Result<HttpResponse, CarrierError> {
        self.fetch_to(
            principal,
            url,
            method_str,
            headers,
            body.into(),
            max_bytes,
            None,
        )
        .map(|(reply, _)| reply)
    }

    /// As [`Self::fetch`]. With `to`, the body of a 2xx reply goes to that app file.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch_to(
        &self,
        principal: &str,
        url: &str,
        method_str: &str,
        headers: Vec<(String, String)>,
        body: RequestBody,
        max_bytes: usize,
        to: Option<Download>,
    ) -> Result<(HttpResponse, Option<Written>), CarrierError> {
        let (mut response, reserved, save) = self.response(
            principal,
            url,
            method_str,
            headers,
            body,
            max_bytes,
            Destination::Collect(to),
        )?;
        let mut head = response.head();
        let written = match save {
            Some(save) => Some(save(&response.lease, response.reply.body)?),
            None => {
                head.body = read_response(
                    &self.session,
                    &response.lease,
                    response.reply.body,
                    max_bytes,
                    reserved,
                )?;
                None
            }
        };
        Ok((head, written))
    }

    /// Send the request and return the admitted final response so the caller can pull its body
    /// incrementally while holding its budget lease.
    #[allow(clippy::too_many_arguments)]
    pub fn fetch_stream(
        &self,
        principal: &str,
        url: &str,
        method_str: &str,
        headers: Vec<(String, String)>,
        body: RequestBody,
        max_bytes: usize,
    ) -> Result<AdmittedResponse<'_>, CarrierError> {
        let (response, _, _) = self.response(
            principal,
            url,
            method_str,
            headers,
            body,
            max_bytes,
            Destination::Reader,
        )?;
        Ok(response)
    }

    /// Convenience helper for requests with no custom headers or file bodies.
    pub fn fetch_simple(
        &self,
        principal: &str,
        url: &str,
        method: &str,
        body: Vec<u8>,
        max_bytes: usize,
    ) -> Result<HttpResponse, CarrierError> {
        self.fetch(principal, url, method, Vec::new(), body, max_bytes)
    }

    /// Hold the final hop's grant until the consumer has finished with its body.
    #[allow(clippy::too_many_arguments)]
    fn response(
        &self,
        principal: &str,
        url: &str,
        method_str: &str,
        headers: Vec<(String, String)>,
        body: RequestBody,
        max_bytes: usize,
        destination: Destination,
    ) -> Result<(AdmittedResponse<'_>, usize, Option<Save<'_>>), CarrierError> {
        if self
            .armed
            .as_ref()
            .is_some_and(|armed| !armed.load(std::sync::atomic::Ordering::Acquire))
        {
            let denial = DenialRecord {
                turn_id: self.session.turn_id(),
                principal: principal.to_string(),
                cap: "net.fetch".into(),
                operation_summary: "request outside a declared HTTP operation".into(),
                reason: DenialReason::OutsideGrant,
                untrusted: true,
                suggested_minimal_grant: None,
            };
            self.session.emit_denial(&denial);
            return Err(CarrierError::Denied(denial));
        }
        check_request_headers(&headers)?;
        let mut current_url = url.to_string();
        let mut current_method = HttpMethod::parse(method_str).ok_or_else(|| {
            CarrierError::InvalidInput(format!("unsupported HTTP method `{method_str}`"))
        })?;
        let mut current_headers = headers;
        let mut prev_origin: Option<Origin> = None;

        let epoch = self.session.session_epoch();
        let (mut current_body, mut current_file) = match body {
            RequestBody::Bytes(bytes) => (bytes, None),
            RequestBody::File(upload) => {
                (Vec::new(), (upload.open)(self, principal, upload, epoch)?)
            }
        };
        let streaming = !matches!(destination, Destination::Collect(None));
        let mut save = match destination {
            Destination::Collect(Some(to)) => Some((to.stage)(self, principal, to.path, epoch)?),
            _ => None,
        };
        for hop in 0..=MAX_REDIRECT_HOPS {
            let file_bytes = current_file.as_ref().map_or(0, |file| file.len);
            let (current_origin, url, lease) = prepare_hop_admission(
                &self.session,
                principal,
                epoch,
                &current_url,
                current_method,
                &mut current_headers,
                current_body.len(),
                file_bytes,
                Some(max_bytes),
                prev_origin.as_ref(),
            )?;

            // Connect-time resolved-IP validation: blocks cloud metadata always and blocks DNS
            // rebinding to private/link-local/loopback IPs unless admitted for that class.
            let ips = self.transport.resolve_ips(&current_origin.host);
            self.session
                .debit_response_bytes(&lease, 0)
                .map_err(CarrierError::Denied)?;
            let ips = ips.map_err(CarrierError::Transport)?;
            let mut alternatives = address::checked_addresses(
                &self.session,
                principal,
                &current_origin,
                current_method,
                ips,
            )?;
            let ip = alternatives.remove(0);

            let req = HttpRequest {
                url,
                origin: current_origin,
                alternatives,
                method: current_method,
                headers: current_headers,
                body: current_body,
                file: current_file,
                streaming,
            };
            self.session
                .debit_response_bytes(&lease, 0)
                .map_err(CarrierError::Denied)?;
            let mut reserved = 0;
            let mut reserve = |bytes: usize| {
                if bytes > max_bytes {
                    return Err(CarrierError::HeapBudgetExceeded(reply_too_large(max_bytes)));
                }
                self.session
                    .debit_response_bytes(&lease, bytes.saturating_sub(reserved) as u64)
                    .map_err(CarrierError::Denied)?;
                reserved = reserved.max(bytes);
                Ok(())
            };
            let resp = self.transport.send_hop(&req, ip, &mut reserve);
            self.session
                .debit_response_bytes(&lease, 0)
                .map_err(CarrierError::Denied)?;
            let resp = resp?;
            // Enforce the minimum even for in-memory transports with no delegate.
            reserve(header_bytes(&resp.headers).saturating_add(3))?;
            current_headers = req.headers;
            current_body = req.body;
            current_file = req.file;
            if let Some((next_url, body_cleared)) = apply_redirect(
                hop,
                resp.status,
                &resp.headers,
                &req.url,
                &mut current_method,
                &mut current_headers,
                &mut current_body,
            )? {
                // Charge intermediate bodies under their own leases.
                read_response(&self.session, &lease, resp.body, max_bytes, reserved)?;
                if body_cleared {
                    if let Some(file) = current_file.take() {
                        file.progress.begin(0);
                    }
                }
                if let Some(file) = &current_file {
                    file.progress.record(0);
                }
                prev_origin = Some(req.origin);
                current_url = next_url;
                continue;
            }
            let save = save.take_if(|_| (200..300).contains(&resp.status));
            return Ok((
                AdmittedResponse {
                    session: &self.session,
                    reply: resp,
                    lease,
                },
                reserved,
                save,
            ));
        }
        Err(CarrierError::Transport("too many HTTP redirects".into()))
    }

    /// Open the part before the first hop. The file stays open, so replacing it under its name
    /// changes nothing the request sends.
    pub(crate) fn open(
        &self,
        principal: &str,
        Upload { part, progress, .. }: Upload,
        epoch: u64,
    ) -> Result<Option<Arc<FilePart>>, CarrierError> {
        let read = Operation::FsRead {
            path: part.path.clone(),
        };
        self.session
            .authorize_at_epoch(principal, &read, BudgetDebit::one_call(), Some(epoch))
            .map_err(CarrierError::Denied)?;
        let refused = |why| CarrierError::Transport(format!("exactBodyFrom: {}: {why}", part.path));
        let (file, bytes) = self.transport.open_file(&part.path).map_err(refused)?;
        let size = bytes.end - bytes.start;
        let len = part.length(size).map_err(CarrierError::Transport)?;
        progress.begin(len);
        let start = bytes.start + part.start;
        Ok((len > 0).then(|| {
            Arc::new(FilePart {
                file,
                start,
                len,
                progress,
            })
        }))
    }

    /// Check the grant and start the file before the first hop, so that a refusal sends nothing.
    /// The file stays unpublished unless the whole body arrives.
    pub(crate) fn stage<'a>(
        &'a self,
        principal: &str,
        path: String,
        epoch: u64,
    ) -> Result<Save<'a>, CarrierError> {
        let write = Operation::FsWrite { path: path.clone() };
        let grant = self
            .session
            .authorize_at_epoch(principal, &write, BudgetDebit::one_call(), Some(epoch))
            .map_err(CarrierError::Denied)?;
        let failed =
            |path: &str, why| CarrierError::Transport(format!("exactBodyTo: {path}: {why}"));
        let mut file = self
            .transport
            .stage_file(&path)
            .map_err(|why| failed(&path, why))?;
        Ok(Box::new(move |lease, mut body| {
            let mut chunk = [0; 8192];
            let mut bytes = 0;
            loop {
                let count = read_admitted(&self.session, lease, &mut *body, &mut chunk)?;
                let debit = BudgetDebit {
                    request_bytes: count as u64,
                    bytes_out: count as u64,
                    ..BudgetDebit::default()
                };
                self.session
                    .debit(&grant, debit)
                    .map_err(CarrierError::Denied)?;
                if count == 0 {
                    break;
                }
                file.write(&chunk[..count])
                    .map_err(|why| failed(&path, why))?;
                bytes += count as u64;
            }
            file.publish().map_err(|why| failed(&path, why))?;
            Ok(Written { path, bytes })
        }))
    }
}

/// The next bytes under the initiating lease, or none at the end of the body.
fn read_admitted(
    session: &CapSecSession,
    lease: &BudgetLease,
    reader: &mut dyn Read,
    chunk: &mut [u8],
) -> Result<usize, CarrierError> {
    loop {
        let read = reader.read(chunk);
        let count = *read.as_ref().unwrap_or(&0) as u64;
        session
            .debit_response_bytes(lease, count)
            .map_err(CarrierError::Denied)?;
        match read {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            read => return read.map_err(|e| CarrierError::Transport(e.to_string())),
        }
    }
}

/// Retain only admitted bytes within `max_bytes`, given `reserved` bytes already charged for the
/// response head.
fn read_response(
    session: &CapSecSession,
    lease: &BudgetLease,
    mut reader: Box<dyn Read>,
    max_bytes: usize,
    reserved: usize,
) -> Result<Vec<u8>, CarrierError> {
    let limit = max_bytes - reserved;
    let mut body = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let count = read_admitted(session, lease, &mut *reader, &mut chunk)?;
        if count == 0 {
            return Ok(body);
        }
        if count > limit.saturating_sub(body.len()) {
            return Err(CarrierError::HeapBudgetExceeded(reply_too_large(max_bytes)));
        }
        let spare = body.capacity() - body.len();
        if spare < count {
            let rem = limit - body.len();
            let want = count.max(body.len()).min(rem);
            body.try_reserve_exact(want)
                .map_err(|_| CarrierError::HeapBudgetExceeded("reply allocation failed".into()))?;
        }
        body.extend_from_slice(&chunk[..count]);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_hop_admission(
    session: &CapSecSession,
    principal: &str,
    epoch: u64,
    current_url: &str,
    method: HttpMethod,
    headers: &mut Vec<(String, String)>,
    body_bytes: usize,
    file_bytes: u64,
    max_bytes: Option<usize>,
    prev_origin: Option<&Origin>,
) -> Result<(Origin, String, BudgetLease), CarrierError> {
    let (origin, url) = parse_http_origin(current_url)?;
    if let Some(prev) = prev_origin {
        if crosses_local_network(prev, &origin) {
            return Err(CarrierError::Transport(format!(
                "a redirect may not lead from {} to {}: one is on the local network and the other is not",
                prev.host, origin.host
            )));
        }
        if prev != &origin {
            strip_cross_origin_credentials(headers);
        }
    }

    let size = body_bytes.saturating_add(header_bytes(headers));
    if let Some(max) = max_bytes {
        if size > max {
            return Err(CarrierError::HeapBudgetExceeded(request_too_large(max)));
        }
    }
    let req_bytes = (size as u64).saturating_add(file_bytes);
    let op = Operation::FetchMethod {
        origin: origin.clone(),
        method,
    };
    let debit = BudgetDebit {
        calls: 1,
        request_bytes: req_bytes,
        response_bytes: 0,
        bytes_out: req_bytes,
        hold_concurrency: true,
    };
    let lease = session
        .authorize_at_epoch(principal, &op, debit, Some(epoch))
        .map_err(CarrierError::Denied)?;
    // Authorize every method requested via method-override headers under the same origin so
    // a read-only grant (e.g. `net.fetch <origin> GET`) cannot be bypassed with an override.
    for (name, value) in headers.iter() {
        if !is_method_override_header(name) {
            continue;
        }
        for part in value.split(',') {
            let tok = part.trim();
            if tok.is_empty() {
                continue;
            }
            let override_method = HttpMethod::parse(tok).ok_or_else(|| {
                CarrierError::InvalidInput(format!(
                    "unsupported HTTP method `{tok}` in `{name}` header"
                ))
            })?;
            if override_method != method {
                let ov_op = Operation::FetchMethod {
                    origin: origin.clone(),
                    method: override_method,
                };
                session
                    .authorize_at_epoch(principal, &ov_op, BudgetDebit::default(), Some(epoch))
                    .map_err(CarrierError::Denied)?;
            }
        }
    }
    Ok((origin, url, lease))
}

pub(crate) fn apply_redirect(
    hop: usize,
    status: u16,
    reply_headers: &[(String, String)],
    req_url: &str,
    method: &mut HttpMethod,
    req_headers: &mut Vec<(String, String)>,
    body: &mut Vec<u8>,
) -> Result<Option<(String, bool)>, CarrierError> {
    let Some(location) =
        find_header(reply_headers, "location").filter(|_| is_redirect_status(status))
    else {
        return Ok(None);
    };
    if hop == MAX_REDIRECT_HOPS {
        return Err(CarrierError::Transport("too many HTTP redirects".into()));
    }
    let next_url = resolve_redirect_url(req_url, location)?;
    let cleared = redirect_to_get(status, method, req_headers);
    if cleared {
        body.clear();
    }
    Ok(Some((next_url, cleared)))
}

/// Apply Fetch's HTTP-redirect rule: 301 and 302 change only POST to GET, and 303 changes every
/// method but GET and HEAD. Returns whether the method changed, so the caller must drop the body.
pub fn redirect_to_get(
    status: u16,
    method: &mut HttpMethod,
    headers: &mut Vec<(String, String)>,
) -> bool {
    let changes = match status {
        301 | 302 => *method == HttpMethod::Post,
        303 => !matches!(method, HttpMethod::Get | HttpMethod::Head),
        _ => false,
    };
    if changes {
        *method = HttpMethod::Get;
        // They describe the body that is gone (RFC 9110 §15.4).
        headers.retain(|(name, _)| {
            !["type", "encoding", "language", "location"]
                .iter()
                .any(|rest| name.eq_ignore_ascii_case(&format!("content-{rest}")))
        });
    }
    changes
}

fn parse_http_origin(url: &str) -> Result<(Origin, String), CarrierError> {
    let parsed_url =
        Url::parse(url).map_err(|e| CarrierError::InvalidInput(format!("bad URL: {e}")))?;
    if !parsed_url.username().is_empty() || parsed_url.password().is_some() {
        return Err(CarrierError::InvalidInput(
            "URL must not contain userinfo".into(),
        ));
    }
    let parsed = origin_of(url).map_err(|e| CarrierError::InvalidInput(format!("bad URL: {e}")))?;
    if !matches!(parsed.scheme.as_str(), "http" | "https") {
        return Err(CarrierError::InvalidInput(
            "HTTP fetch requires http or https URL".into(),
        ));
    }
    // Pass the admitted serialization to the host, including normalized numeric addresses.
    Ok((parsed, parsed_url.into()))
}

fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn strip_cross_origin_credentials(headers: &mut Vec<(String, String)>) {
    headers.retain(|(k, _)| {
        !k.eq_ignore_ascii_case("authorization")
            && !k.eq_ignore_ascii_case("cookie")
            && !k.eq_ignore_ascii_case("proxy-authorization")
    });
}

fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String, CarrierError> {
    let base = Url::parse(current_url)
        .map_err(|e| CarrierError::InvalidInput(format!("bad base URL: {e}")))?;
    let resolved = base
        .join(location)
        .map_err(|e| CarrierError::InvalidInput(format!("bad redirect location: {e}")))?;
    Ok(resolved.into())
}
