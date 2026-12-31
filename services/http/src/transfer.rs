//! Background HTTP transfer types and grant admission shared across hosts (LLP 1279, P11, P12).
//!
//! Each native host persists transfer records across launches (Apple `URLSession` background
//! configurations, Android `JobScheduler`/`JobService`, desktop journaled transfers), while the
//! web refuses background transfers because a browser terminates fetches when the tab closes.

use crate::address::check_host_without_dns;
use crate::{check_request_headers, prepare_hop_admission, CarrierError};
use exact_grants::HttpMethod;
use exact_service_authority::CapSecSession;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of finished background transfer records kept before pruning the oldest.
pub const TRANSFER_MAX_FINISHED: usize = 256;

/// Maximum age of finished background transfer records before automatic pruning (7 days).
pub const TRANSFER_TTL_MS: u64 = 7 * 86_400 * 1_000;

/// Maximum persisted upload response body size kept on disk across launches (4 MiB).
pub const TRANSFER_MAX_REPLY_BODY: usize = 4 * 1024 * 1024;

/// Error code returned when starting a transfer whose `id` is already queued or running, or when
/// calling `forget` on a queued or running transfer.
pub const ERR_ALREADY_RUNNING: &str = "E_ALREADY_RUNNING";

/// Whether a background transfer downloads to or uploads from a local file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    Download,
    Upload,
}

impl TransferDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Upload => "upload",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "download" => Some(Self::Download),
            "upload" => Some(Self::Upload),
            _ => None,
        }
    }
}

/// Lifecycle state of one persisted background transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl TransferState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

/// Notification metadata supplied when requesting an Android API 34+ user-initiated data transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferNotification {
    pub title: String,
    pub body: Option<String>,
}

/// Admitted background transfer request handed to a host [`BackgroundTransferBackend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSpec {
    pub id: String,
    pub direction: TransferDirection,
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub file_path: String,
    pub user_initiated: Option<TransferNotification>,
}

/// Current snapshot of a background transfer returned by `start`, `list`, and `status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferInfo {
    pub id: String,
    pub direction: TransferDirection,
    pub url: String,
    pub file_path: String,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_body: Option<Vec<u8>>,
}

/// Kind of incremental event delivered for an active background transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferEventKind {
    Progress,
    Completed,
    Failed,
    Cancelled,
}

/// Event delivered to the app library as a background transfer progresses or ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferUpdate {
    pub id: String,
    pub kind: TransferEventKind,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub status: Option<u16>,
    pub error: Option<String>,
    pub response_headers: Vec<(String, String)>,
    pub response_body: Option<Vec<u8>>,
}

/// Structured failure returned by [`BackgroundTransferBackend`] operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferOpError {
    pub code: &'static str,
    pub message: String,
}

impl TransferOpError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn already_running(id: &str) -> Self {
        Self::new(
            ERR_ALREADY_RUNNING,
            format!("background transfer `{id}` is already running"),
        )
    }

    pub fn transfer(message: impl Into<String>) -> Self {
        Self::new("E_TRANSFER", message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("E_INVALID", message)
    }
}

impl From<String> for TransferOpError {
    fn from(message: String) -> Self {
        if let Some(rest) = message.strip_prefix("E_ALREADY_RUNNING:") {
            Self::new(ERR_ALREADY_RUNNING, rest.trim())
        } else {
            Self::transfer(message)
        }
    }
}

impl std::fmt::Display for TransferOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for TransferOpError {}

/// Callback invoked from any host thread when a background transfer progresses or ends.
pub type OnTransferUpdate = Arc<dyn Fn(TransferUpdate) + Send + Sync>;

/// Host implementation of background HTTP file transfers surviving suspension and relaunch.
pub trait BackgroundTransferBackend: Send + Sync {
    /// Register or replace the active progress/completion listener for the current opening.
    fn set_listener(&self, on_update: OnTransferUpdate);

    /// Start and persist a background download or upload. Refuses an `id` that is already queued
    /// or running with `ERR_ALREADY_RUNNING`.
    fn start(&self, spec: TransferSpec) -> Result<TransferInfo, TransferOpError>;

    /// Return all known active and recently completed transfers persisted for this app/session.
    fn list(&self) -> Result<Vec<TransferInfo>, TransferOpError>;

    /// Return the current snapshot for transfer `id`, or `None` if unknown.
    fn status(&self, id: &str) -> Result<Option<TransferInfo>, TransferOpError>;

    /// Cancel an active transfer by `id`. Returns `true` if an active transfer was cancelled.
    fn cancel(&self, id: &str) -> Result<bool, TransferOpError>;

    /// Forget a finished (`Completed`, `Failed`, or `Cancelled`) transfer record and remove any
    /// persisted upload reply. Refuses a queued or running transfer with `ERR_ALREADY_RUNNING`.
    fn forget(&self, id: &str) -> Result<bool, TransferOpError>;
}

/// Generates a globally unique background transfer identifier that will not collide across
/// sessions or app relaunches.
pub fn generate_transfer_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let now_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u128, |d| d.as_nanos());
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(now_ns);
    h1.write_u32(std::process::id());
    h1.write_u64(seq);
    let r1 = h1.finish();
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(r1 ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let r2 = h2.finish();
    format!("transfer-{r1:016x}{r2:016x}")
}

/// Current UTC wall time in milliseconds since Unix epoch.
pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(u128::from(u64::MAX)) as u64)
}

/// Standard RFC 4648 Base64 encoding used to carry binary upload replies across value boundaries.
pub fn b64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Standard RFC 4648 Base64 decoding.
pub fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] == b'=' {
            if chunk[3] != b'=' {
                return None;
            }
            break;
        }
        let c = val(chunk[2])?;
        out.push((b << 4) | (c >> 2));
        if chunk[3] == b'=' {
            break;
        }
        let d = val(chunk[3])?;
        out.push((c << 6) | d);
    }
    Some(out)
}

/// Admit a background transfer against `net.fetch` grants, header validation, method-override
/// checks, and literal private/metadata IP restrictions before handing it to the host daemon.
pub fn admit_transfer(
    session: &CapSecSession,
    principal: &str,
    method_str: &str,
    url: &str,
    mut headers: Vec<(String, String)>,
) -> Result<(HttpMethod, String, Vec<(String, String)>), CarrierError> {
    check_request_headers(&headers)?;
    let method = HttpMethod::parse(method_str).ok_or_else(|| {
        CarrierError::InvalidInput(format!("unsupported HTTP method `{method_str}`"))
    })?;
    let epoch = session.session_epoch();
    let (origin, normalized_url, _lease) = prepare_hop_admission(
        session,
        principal,
        epoch,
        url,
        method,
        &mut headers,
        0,
        0,
        None,
        None,
    )?;
    check_host_without_dns(session, principal, &origin, method)?;
    Ok((method, normalized_url, headers))
}
