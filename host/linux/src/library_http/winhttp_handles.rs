//! Thread-safe WinHTTP session, connection cache, and refcounted request handle wrappers
//! (LLP 1279 step 5b).

use super::staging::open_upload_file;
use super::winhttp_ca::ExclusiveRoot;
use super::winhttp_ffi::*;
use exact_service_http::{HopBody, HopError, HopRequest, NetErrorKind};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    ptr,
    sync::{Arc, Mutex},
};

const MAX_CONNS_PER_SERVER: u32 = 4096;
const HTTP2_RECEIVE_WINDOW_BYTES: u32 = 256 * 1024;
const MAX_CONNECT_CACHE: usize = 512;

pub(super) struct SendHandle(pub(super) Hinternet);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

pub(super) struct ConnectHandle(pub(super) SendHandle);

impl Drop for ConnectHandle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0 .0) };
    }
}

/// Refcounted guard around a request `HINTERNET` so `WinHttpCloseHandle` never races with an
/// active `WinHttp*` call and never deadlocks if `status_callback` closes the handle re-entrantly.
struct RequestHandleState {
    raw: Hinternet,
    in_use: usize,
    closing: bool,
}

unsafe impl Send for RequestHandleState {}

pub(super) struct RequestHandle {
    inner: Mutex<RequestHandleState>,
}

pub(super) struct HandleLease<'a> {
    owner: &'a RequestHandle,
    raw: Hinternet,
}

impl HandleLease<'_> {
    pub(super) fn raw(&self) -> Hinternet {
        self.raw
    }
}

impl Drop for HandleLease<'_> {
    fn drop(&mut self) {
        let to_close = {
            let mut st = self.owner.inner.lock().unwrap_or_else(|e| e.into_inner());
            st.in_use = st.in_use.saturating_sub(1);
            if st.closing && st.in_use == 0 && !st.raw.is_null() {
                let raw = st.raw;
                st.raw = ptr::null_mut();
                Some(raw)
            } else {
                None
            }
        };
        if let Some(raw) = to_close {
            unsafe { WinHttpCloseHandle(raw) };
        }
    }
}

impl RequestHandle {
    pub(super) fn new(raw: Hinternet) -> Self {
        Self {
            inner: Mutex::new(RequestHandleState {
                raw,
                in_use: 0,
                closing: false,
            }),
        }
    }

    pub(super) fn acquire(&self) -> Option<HandleLease<'_>> {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if st.closing || st.raw.is_null() {
            return None;
        }
        st.in_use += 1;
        Some(HandleLease {
            owner: self,
            raw: st.raw,
        })
    }

    pub(super) fn close(&self) {
        let to_close = {
            let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            st.closing = true;
            if st.in_use == 0 && !st.raw.is_null() {
                let raw = st.raw;
                st.raw = ptr::null_mut();
                Some(raw)
            } else {
                None
            }
        };
        if let Some(raw) = to_close {
            unsafe { WinHttpCloseHandle(raw) };
        }
    }
}

pub(super) fn configure_session(session: Hinternet) {
    // Enable HTTP/2 without HTTP/3: on Windows 11 `WINHTTP_PROTOCOL_FLAG_HTTP3` adds ~1.13 ms of
    // per-request MsQuic/Alt-Svc overhead even on reused HTTP/1.1 or HTTP/2 connections.
    let h2: u32 = WINHTTP_PROTOCOL_FLAG_HTTP2;
    let _ = unsafe {
        WinHttpSetOption(
            session,
            WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
            (&raw const h2).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    let h2_window: u32 = HTTP2_RECEIVE_WINDOW_BYTES;
    let _ = unsafe {
        WinHttpSetOption(
            session,
            WINHTTP_OPTION_HTTP2_RECEIVE_WINDOW,
            (&raw const h2_window).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    let max_conns: u32 = MAX_CONNS_PER_SERVER;
    for opt in [
        WINHTTP_OPTION_MAX_CONNS_PER_SERVER,
        WINHTTP_OPTION_MAX_CONNS_PER_1_0_SERVER,
    ] {
        let _ = unsafe {
            WinHttpSetOption(
                session,
                opt,
                (&raw const max_conns).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
    }
    let never: u32 = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    let _ = unsafe {
        WinHttpSetOption(
            session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const never).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    let decomp: u32 = WINHTTP_DECOMPRESSION_FLAG_ALL;
    let _ = unsafe {
        WinHttpSetOption(
            session,
            WINHTTP_OPTION_DECOMPRESSION,
            (&raw const decomp).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    let _ = unsafe { WinHttpSetTimeouts(session, 0, 0, 0, 0) };
}

pub(super) struct SessionHandles {
    pub(super) session: SendHandle,
    pub(super) allow_loopback_direct: bool,
    pub(super) loopback_session: Mutex<Option<SendHandle>>,
    pub(super) connects: Mutex<HashMap<(bool, String, u16), Arc<ConnectHandle>>>,
    pub(super) test_root: Option<ExclusiveRoot>,
}

impl SessionHandles {
    pub(super) fn new(
        session: Hinternet,
        allow_loopback_direct: bool,
        test_root: Option<ExclusiveRoot>,
    ) -> Self {
        Self {
            session: SendHandle(session),
            allow_loopback_direct,
            loopback_session: Mutex::new(None),
            connects: Mutex::new(HashMap::new()),
            test_root,
        }
    }

    fn session_for(&self, loopback_direct: bool) -> Result<Hinternet, HopError> {
        if !loopback_direct {
            return Ok(self.session.0);
        }
        let mut slot = self
            .loopback_session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(h) = slot.as_ref() {
            return Ok(h.0);
        }
        let agent = to_wide("Exact");
        let raw = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_ASYNC,
            )
        };
        if raw.is_null() {
            return Err(winhttp_hop_error(unsafe { GetLastError() }));
        }
        configure_session(raw);
        *slot = Some(SendHandle(raw));
        Ok(raw)
    }

    pub(super) fn connect(&self, host: &str, port: u16) -> Result<Arc<ConnectHandle>, HopError> {
        let loopback_direct = self.allow_loopback_direct && is_loopback_host(host);
        let key = (loopback_direct, host.to_owned(), port);
        if let Some(h) = self
            .connects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned()
        {
            return Ok(h);
        }
        let h_session = self.session_for(loopback_direct)?;
        let wide = to_wide(host);
        let raw = unsafe { WinHttpConnect(h_session, wide.as_ptr(), port, 0) };
        if raw.is_null() {
            return Err(winhttp_hop_error(unsafe { GetLastError() }));
        }
        let handle = Arc::new(ConnectHandle(SendHandle(raw)));
        let mut map = self.connects.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&key).cloned() {
            return Ok(existing);
        }
        if map.len() >= MAX_CONNECT_CACHE {
            map.clear();
        }
        map.insert(key, handle.clone());
        Ok(handle)
    }
}

impl Drop for SessionHandles {
    fn drop(&mut self) {
        let connects =
            std::mem::take(&mut *self.connects.lock().unwrap_or_else(|e| e.into_inner()));
        drop(connects);
        if let Some(lb) = self
            .loopback_session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            unsafe { WinHttpCloseHandle(lb.0) };
        }
        unsafe { WinHttpCloseHandle(self.session.0) };
    }
}

pub(super) fn open_session_handle(proxy_mode: &SystemProxy) -> Result<Hinternet, String> {
    let agent = to_wide("Exact");
    let session = match proxy_mode {
        SystemProxy::NoProxy => unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_ASYNC,
            )
        },
        SystemProxy::Automatic => unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_ASYNC,
            )
        },
        SystemProxy::Named { proxy, bypass } => unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                proxy.as_ptr(),
                bypass.as_ref().map_or(ptr::null(), |b| b.as_ptr()),
                WINHTTP_FLAG_ASYNC,
            )
        },
    };
    if session.is_null() {
        return Err(format!(
            "WinHttpOpen failed: {}",
            winhttp_error(unsafe { GetLastError() })
        ));
    }
    configure_session(session);
    Ok(session)
}

pub(super) enum UploadIo {
    None,
    File {
        file: File,
        remaining: u64,
        write_buf: Vec<u8>,
        write_in_flight: bool,
    },
    Stream {
        chunked: bool,
        pending: VecDeque<Vec<u8>>,
        queued_bytes: usize,
        pending_wants: VecDeque<usize>,
        credit_outstanding: usize,
        eof: bool,
        sent_zero: bool,
        write_buf: Vec<u8>,
        write_offset: usize,
        write_in_flight: bool,
    },
}

pub(super) struct PreparedUpload {
    pub(super) inline_body: Arc<[u8]>,
    pub(super) upload_total: Option<u64>,
    pub(super) opt_len: u32,
    pub(super) total_len: u32,
    pub(super) upload_io: UploadIo,
    pub(super) extra_headers: Vec<(String, String)>,
    pub(super) force_h1: bool,
}

pub(super) fn prepare_upload(req: &HopRequest) -> Result<PreparedUpload, HopError> {
    let mut extra_headers = Vec::new();
    let mut force_h1 = false;
    let inline_body: Arc<[u8]>;
    let upload_total: Option<u64>;
    let (opt_len, total_len, upload_io) = match &req.body {
        HopBody::Empty => {
            inline_body = Arc::from([]);
            upload_total = None;
            (0u32, 0u32, UploadIo::None)
        }
        HopBody::Bytes(bytes) => {
            let len = u32::try_from(bytes.len()).map_err(|_| {
                HopError::new(
                    NetErrorKind::InvalidInput,
                    "Windows sends at most 4 GiB inline in one request.",
                )
            })?;
            inline_body = bytes.clone();
            upload_total = Some(bytes.len() as u64);
            (len, len, UploadIo::None)
        }
        HopBody::File {
            path,
            start,
            length,
        } => {
            inline_body = Arc::from([]);
            let (file, upload_len, _) = open_upload_file(path, *start, *length)
                .map_err(|why| HopError::new(NetErrorKind::Other, why))?;
            upload_total = Some(upload_len);
            if upload_len == 0 {
                (0u32, 0u32, UploadIo::None)
            } else {
                let total = match u32::try_from(upload_len) {
                    Ok(n) => n,
                    Err(_) => {
                        if !has_header(&req.headers, "content-length") {
                            extra_headers.push(("Content-Length".into(), upload_len.to_string()));
                        }
                        WINHTTP_IGNORE_REQUEST_TOTAL_LENGTH
                    }
                };
                (
                    0u32,
                    total,
                    UploadIo::File {
                        file,
                        remaining: upload_len,
                        write_buf: Vec::new(),
                        write_in_flight: false,
                    },
                )
            }
        }
        HopBody::Stream { length } => {
            inline_body = Arc::from([]);
            upload_total = *length;
            match *length {
                Some(0) => (0u32, 0u32, UploadIo::None),
                Some(n) => {
                    let total = match u32::try_from(n) {
                        Ok(v) => v,
                        Err(_) => {
                            if !has_header(&req.headers, "content-length") {
                                extra_headers.push(("Content-Length".into(), n.to_string()));
                            }
                            WINHTTP_IGNORE_REQUEST_TOTAL_LENGTH
                        }
                    };
                    (
                        0u32,
                        total,
                        UploadIo::Stream {
                            chunked: false,
                            pending: VecDeque::new(),
                            queued_bytes: 0,
                            pending_wants: VecDeque::new(),
                            credit_outstanding: 0,
                            eof: false,
                            sent_zero: false,
                            write_buf: Vec::new(),
                            write_offset: 0,
                            write_in_flight: false,
                        },
                    )
                }
                None => {
                    force_h1 = true;
                    if !has_header(&req.headers, "transfer-encoding") {
                        extra_headers.push(("Transfer-Encoding".into(), "chunked".into()));
                    }
                    (
                        0u32,
                        WINHTTP_IGNORE_REQUEST_TOTAL_LENGTH,
                        UploadIo::Stream {
                            chunked: true,
                            pending: VecDeque::new(),
                            queued_bytes: 0,
                            pending_wants: VecDeque::new(),
                            credit_outstanding: 0,
                            eof: false,
                            sent_zero: false,
                            write_buf: Vec::new(),
                            write_offset: 0,
                            write_in_flight: false,
                        },
                    )
                }
            }
        }
    };
    Ok(PreparedUpload {
        inline_body,
        upload_total,
        opt_len,
        total_len,
        upload_io,
        extra_headers,
        force_h1,
    })
}
