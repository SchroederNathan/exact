//! Pooled asynchronous streaming HTTP, background transfer, and WebSocket clients for compiled
//! app code on Linux and Windows (LLP 1279, step 2 & step 5b).
//!
//! Each opened library owns one client, closed when that opening or the session ends, with no
//! process-wide mutable state (P12). Redirects are never followed by the client; `services/http`
//! enforces grants, credential stripping, method-override write rules, and literal private-IP
//! rules on every hop.

use exact_service_http::{AsyncHttpClient, BackgroundTransferBackend};
use exact_service_sockets::AsyncWebSocketClient;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::Arc};

#[cfg(test)]
mod bench;
#[cfg(test)]
mod repair_tests;
#[cfg(target_os = "linux")]
pub mod soup;
#[cfg(target_os = "linux")]
mod soup_ffi;
#[cfg(target_os = "linux")]
mod soup_upload;
pub mod staging;
#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
mod tests;
pub mod transfers;
#[cfg(target_os = "windows")]
pub mod winhttp;
#[cfg(target_os = "windows")]
mod winhttp_ca;
#[cfg(target_os = "windows")]
mod winhttp_ffi;
#[cfg(target_os = "windows")]
mod winhttp_handles;
pub mod ws;
mod ws_dial;

/// Opens one pooled asynchronous streaming HTTP client for a single library opening on the
/// current desktop host.
pub fn open_client() -> Result<Arc<dyn AsyncHttpClient>, String> {
    #[cfg(target_os = "linux")]
    {
        soup::open_client()
    }
    #[cfg(target_os = "windows")]
    {
        winhttp::open_client()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Err("desktop pooled HTTP client is only available on Linux and Windows".into())
    }
}

/// Opens one multiplexed asynchronous WebSocket client for a single library opening on the
/// current desktop host.
pub fn open_ws_client() -> Result<Arc<dyn AsyncWebSocketClient>, String> {
    ws::open_ws_client()
}

/// Opens the persisted desktop background HTTP transfer backend stored in `store_dir`.
pub fn open_transfers(store_dir: PathBuf) -> Result<Arc<dyn BackgroundTransferBackend>, String> {
    open_transfers_with_grants(store_dir, "")
}

/// Opens the persisted desktop background HTTP transfer backend enforcing `grants` on redirects.
pub fn open_transfers_with_grants(
    store_dir: PathBuf,
    grants: &str,
) -> Result<Arc<dyn BackgroundTransferBackend>, String> {
    transfers::DesktopTransferBackend::open_with_grants(store_dir, grants, Arc::new(open_client))
        .map(|b| b as Arc<dyn BackgroundTransferBackend>)
}

/// Per-app private state directory on desktop hosts so apps never share transfer journals or
/// local file roots across installations.
pub fn app_state_dir(app_identity: &str) -> PathBuf {
    let digest = Sha256::digest(app_identity.as_bytes());
    let mut slug = String::with_capacity(16);
    for &b in &digest[..8] {
        slug.push_str(&format!("{b:02x}"));
    }
    default_transfer_dir().join(slug)
}

/// Default per-user state root for desktop compiled-app-code data and transfer journals.
pub fn default_transfer_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Ok(dir) = std::env::var("LOCALAPPDATA") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("Exact").join("apps");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(dir) = std::env::var("XDG_STATE_HOME") {
            if !dir.is_empty() {
                return PathBuf::from(dir).join("exact").join("apps");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home)
                    .join(".local")
                    .join("state")
                    .join("exact")
                    .join("apps");
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Exact")
                .join("apps");
        }
    }
    std::env::temp_dir().join(format!("exact-apps-{}", std::process::id()))
}
