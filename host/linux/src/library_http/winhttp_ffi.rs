//! WinHTTP FFI declarations, proxy discovery, error classification, header queries, and string
//! helpers (LLP 1279, step 2 & step 5b).

use exact_service_http::{HopError, NetErrorKind};
use std::{ffi::c_void, io, ptr};

pub(super) type Hinternet = *mut c_void;
pub(super) type Bool = i32;
pub(super) type StatusCallback = unsafe extern "system" fn(Hinternet, usize, u32, *mut c_void, u32);

pub(super) const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
pub(super) const WINHTTP_ACCESS_TYPE_NAMED_PROXY: u32 = 3;
pub(super) const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
pub(super) const WINHTTP_FLAG_ASYNC: u32 = 0x1000_0000;
pub(super) const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
pub(super) const WINHTTP_IGNORE_REQUEST_TOTAL_LENGTH: u32 = 0xFFFF_FFFF;

pub(super) const WINHTTP_OPTION_SECURITY_FLAGS: u32 = 31;
pub(super) const WINHTTP_OPTION_CONTEXT_VALUE: u32 = 45;
pub(super) const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
pub(super) const WINHTTP_OPTION_MAX_CONNS_PER_SERVER: u32 = 73;
pub(super) const WINHTTP_OPTION_MAX_CONNS_PER_1_0_SERVER: u32 = 74;
pub(super) const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
pub(super) const WINHTTP_OPTION_DECOMPRESSION: u32 = 118;
pub(super) const WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL: u32 = 133;
pub(super) const WINHTTP_OPTION_HTTP2_RECEIVE_WINDOW: u32 = 134;

pub(super) const SECURITY_FLAG_IGNORE_UNKNOWN_CA: u32 = 0x0000_0100;
pub(super) const WINHTTP_DISABLE_COOKIES: u32 = 0x0000_0001;
pub(super) const WINHTTP_DISABLE_REDIRECTS: u32 = 0x0000_0002;
pub(super) const WINHTTP_DISABLE_AUTHENTICATION: u32 = 0x0000_0004;
pub(super) const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
pub(super) const WINHTTP_DECOMPRESSION_FLAG_ALL: u32 = 0x0000_0003;
pub(super) const WINHTTP_PROTOCOL_FLAG_HTTP2: u32 = 0x1;

pub(super) const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
pub(super) const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
pub(super) const WINHTTP_QUERY_RAW_HEADERS_CRLF: u32 = 22;
pub(super) const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

pub(super) const WINHTTP_CALLBACK_STATUS_CONNECTING_TO_SERVER: u32 = 0x0000_0004;
pub(super) const WINHTTP_CALLBACK_STATUS_CONNECTED_TO_SERVER: u32 = 0x0000_0008;
pub(super) const WINHTTP_CALLBACK_STATUS_SENDING_REQUEST: u32 = 0x0000_0010;
pub(super) const WINHTTP_CALLBACK_STATUS_REQUEST_SENT: u32 = 0x0000_0020;
pub(super) const WINHTTP_CALLBACK_STATUS_RESPONSE_RECEIVED: u32 = 0x0000_0080;
pub(super) const WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING: u32 = 0x0000_0800;
pub(super) const WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE: u32 = 0x0002_0000;
pub(super) const WINHTTP_CALLBACK_STATUS_DATA_AVAILABLE: u32 = 0x0004_0000;
pub(super) const WINHTTP_CALLBACK_STATUS_READ_COMPLETE: u32 = 0x0008_0000;
pub(super) const WINHTTP_CALLBACK_STATUS_WRITE_COMPLETE: u32 = 0x0010_0000;
pub(super) const WINHTTP_CALLBACK_STATUS_REQUEST_ERROR: u32 = 0x0020_0000;
pub(super) const WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE: u32 = 0x0040_0000;
pub(super) const WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS: u32 = 0xFFFF_FFFF;

pub(super) const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub(super) const ERROR_WINHTTP_TIMEOUT: u32 = 12002;
pub(super) const ERROR_WINHTTP_INVALID_URL: u32 = 12005;
pub(super) const ERROR_WINHTTP_UNRECOGNIZED_SCHEME: u32 = 12006;
pub(super) const ERROR_WINHTTP_NAME_NOT_RESOLVED: u32 = 12007;
pub(super) const ERROR_WINHTTP_OPERATION_CANCELLED: u32 = 12017;
pub(super) const ERROR_WINHTTP_CANNOT_CONNECT: u32 = 12029;
pub(super) const ERROR_WINHTTP_CONNECTION_ERROR: u32 = 12030;
pub(super) const ERROR_WINHTTP_SECURE_CERT_DATE_INVALID: u32 = 12037;
pub(super) const ERROR_WINHTTP_SECURE_CERT_CN_INVALID: u32 = 12038;
pub(super) const ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED: u32 = 12044;
pub(super) const ERROR_WINHTTP_SECURE_INVALID_CA: u32 = 12045;
pub(super) const ERROR_WINHTTP_SECURE_CERT_REV_FAILED: u32 = 12057;
pub(super) const ERROR_WINHTTP_INVALID_SERVER_RESPONSE: u32 = 12152;
pub(super) const ERROR_WINHTTP_SECURE_CHANNEL_ERROR: u32 = 12157;
pub(super) const ERROR_WINHTTP_SECURE_CERT_REVOKED: u32 = 12170;
pub(super) const ERROR_WINHTTP_SECURE_INVALID_CERT: u32 = 12169;
pub(super) const ERROR_WINHTTP_SECURE_FAILURE: u32 = 12175;
pub(super) const ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE: u32 = 12179;
pub(super) const ERROR_WINHTTP_CHUNKED_ENCODING_HEADER_SIZE_OVERFLOW: u32 = 12183;

#[repr(C)]
pub(super) struct WinHttpAsyncResult {
    pub result: usize,
    pub error: u32,
}

#[repr(C)]
struct WinHttpCurrentUserIeProxyConfig {
    f_auto_detect: Bool,
    lpsz_auto_config_url: *mut u16,
    lpsz_proxy: *mut u16,
    lpsz_proxy_bypass: *mut u16,
}

#[repr(C)]
struct WinHttpProxyInfo {
    dw_access_type: u32,
    lpsz_proxy: *mut u16,
    lpsz_proxy_bypass: *mut u16,
}

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpGetIEProxyConfigForCurrentUser(
        proxy_config: *mut WinHttpCurrentUserIeProxyConfig,
    ) -> Bool;
    fn WinHttpGetDefaultProxyConfiguration(proxy_info: *mut WinHttpProxyInfo) -> Bool;
    pub(super) fn WinHttpOpen(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Hinternet;
    pub(super) fn WinHttpConnect(
        session: Hinternet,
        server_name: *const u16,
        server_port: u16,
        reserved: u32,
    ) -> Hinternet;
    pub(super) fn WinHttpOpenRequest(
        connect: Hinternet,
        verb: *const u16,
        object_name: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept_types: *const *const u16,
        flags: u32,
    ) -> Hinternet;
    pub(super) fn WinHttpSetOption(
        handle: Hinternet,
        option: u32,
        buffer: *const c_void,
        buffer_len: u32,
    ) -> Bool;
    pub(super) fn WinHttpSetTimeouts(
        handle: Hinternet,
        resolve_timeout: i32,
        connect_timeout: i32,
        send_timeout: i32,
        receive_timeout: i32,
    ) -> Bool;
    pub(super) fn WinHttpSetStatusCallback(
        handle: Hinternet,
        callback: StatusCallback,
        notification_flags: u32,
        reserved: usize,
    ) -> usize;
    pub(super) fn WinHttpAddRequestHeaders(
        request: Hinternet,
        headers: *const u16,
        headers_len: u32,
        modifiers: u32,
    ) -> Bool;
    pub(super) fn WinHttpSendRequest(
        request: Hinternet,
        headers: *const u16,
        headers_len: u32,
        optional: *const c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> Bool;
    pub(super) fn WinHttpWriteData(
        request: Hinternet,
        buffer: *const c_void,
        bytes_to_write: u32,
        bytes_written: *mut u32,
    ) -> Bool;
    pub(super) fn WinHttpReceiveResponse(request: Hinternet, reserved: *mut c_void) -> Bool;
    pub(super) fn WinHttpQueryHeaders(
        request: Hinternet,
        info_level: u32,
        name: *const u16,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> Bool;
    pub(super) fn WinHttpQueryDataAvailable(request: Hinternet, bytes_available: *mut u32) -> Bool;
    pub(super) fn WinHttpReadData(
        request: Hinternet,
        buffer: *mut c_void,
        bytes_to_read: u32,
        bytes_read: *mut u32,
    ) -> Bool;
    pub(super) fn WinHttpCloseHandle(handle: Hinternet) -> Bool;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn GetLastError() -> u32;
    fn GlobalFree(hmem: *mut c_void) -> *mut c_void;
}

pub(super) enum SystemProxy {
    NoProxy,
    Automatic,
    Named {
        proxy: Vec<u16>,
        bypass: Option<Vec<u16>>,
    },
}

unsafe fn copy_and_free_wide(ptr: *mut u16) -> Option<Vec<u16>> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let out = if len > 0 {
        let slice = unsafe { std::slice::from_raw_parts(ptr, len + 1) };
        Some(slice.to_vec())
    } else {
        None
    };
    unsafe { GlobalFree(ptr.cast()) };
    out
}

pub(super) fn read_system_proxy() -> SystemProxy {
    let mut ie = WinHttpCurrentUserIeProxyConfig {
        f_auto_detect: 0,
        lpsz_auto_config_url: ptr::null_mut(),
        lpsz_proxy: ptr::null_mut(),
        lpsz_proxy_bypass: ptr::null_mut(),
    };
    if unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut ie) } != 0 {
        let auto_url = unsafe { copy_and_free_wide(ie.lpsz_auto_config_url) };
        let proxy = unsafe { copy_and_free_wide(ie.lpsz_proxy) };
        let bypass = unsafe { copy_and_free_wide(ie.lpsz_proxy_bypass) };
        if ie.f_auto_detect != 0 || auto_url.is_some() {
            return SystemProxy::Automatic;
        }
        if let Some(proxy) = proxy {
            return SystemProxy::Named { proxy, bypass };
        }
    }
    let mut def = WinHttpProxyInfo {
        dw_access_type: 0,
        lpsz_proxy: ptr::null_mut(),
        lpsz_proxy_bypass: ptr::null_mut(),
    };
    if unsafe { WinHttpGetDefaultProxyConfiguration(&mut def) } != 0 {
        let proxy = unsafe { copy_and_free_wide(def.lpsz_proxy) };
        let bypass = unsafe { copy_and_free_wide(def.lpsz_proxy_bypass) };
        if def.dw_access_type == WINHTTP_ACCESS_TYPE_NAMED_PROXY {
            if let Some(proxy) = proxy {
                return SystemProxy::Named { proxy, bypass };
            }
        }
    }
    SystemProxy::NoProxy
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    if h.eq_ignore_ascii_case("localhost") || h.to_ascii_lowercase().ends_with(".localhost") {
        return true;
    }
    h.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

pub(super) fn has_header(headers: &[(String, String)], name: &str) -> bool {
    headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
}

pub(super) fn classify_winhttp_error(code: u32) -> NetErrorKind {
    match code {
        ERROR_WINHTTP_TIMEOUT => NetErrorKind::Timeout,
        ERROR_WINHTTP_OPERATION_CANCELLED => NetErrorKind::Cancelled,
        ERROR_WINHTTP_NAME_NOT_RESOLVED => NetErrorKind::NameNotFound,
        ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_CONNECTION_ERROR => NetErrorKind::NoConnection,
        ERROR_WINHTTP_SECURE_CERT_DATE_INVALID
        | ERROR_WINHTTP_SECURE_CERT_CN_INVALID
        | ERROR_WINHTTP_CLIENT_AUTH_CERT_NEEDED
        | ERROR_WINHTTP_SECURE_INVALID_CA
        | ERROR_WINHTTP_SECURE_CERT_REV_FAILED
        | ERROR_WINHTTP_SECURE_CHANNEL_ERROR
        | ERROR_WINHTTP_SECURE_INVALID_CERT
        | ERROR_WINHTTP_SECURE_CERT_REVOKED
        | ERROR_WINHTTP_SECURE_FAILURE
        | ERROR_WINHTTP_SECURE_CERT_WRONG_USAGE => NetErrorKind::Tls,
        ERROR_WINHTTP_INVALID_URL | ERROR_WINHTTP_UNRECOGNIZED_SCHEME => NetErrorKind::InvalidInput,
        ERROR_WINHTTP_INVALID_SERVER_RESPONSE
        | ERROR_WINHTTP_CHUNKED_ENCODING_HEADER_SIZE_OVERFLOW => NetErrorKind::Protocol,
        _ => NetErrorKind::Other,
    }
}

pub(super) fn winhttp_error(code: u32) -> String {
    match code {
        ERROR_WINHTTP_TIMEOUT => "The request timed out.".into(),
        ERROR_WINHTTP_OPERATION_CANCELLED => "The request was cancelled.".into(),
        0 => "HTTP request failed".into(),
        other => format!(
            "WinHTTP error {other}: {}",
            io::Error::from_raw_os_error(other as i32)
        ),
    }
}

pub(super) fn winhttp_hop_error(code: u32) -> HopError {
    HopError::new(classify_winhttp_error(code), winhttp_error(code))
}

pub(super) fn query_status_code(h_req: Hinternet) -> Result<u16, HopError> {
    let mut code: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&raw mut code).cast(),
            &mut size,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(winhttp_hop_error(unsafe { GetLastError() }));
    }
    Ok(code as u16)
}

pub(super) fn query_raw_headers(h_req: Hinternet) -> Result<Vec<(String, String)>, HopError> {
    // Fast-path: 4 KiB stack buffer satisfies nearly all HTTP responses in a single WinHTTP call.
    let mut stack = [0u16; 2048];
    let mut byte_len: u32 = (stack.len() * 2) as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            ptr::null(),
            stack.as_mut_ptr().cast(),
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    let wide_owned: Vec<u16>;
    let wide_slice: &[u16] = if ok != 0 {
        let len_u16 = ((byte_len as usize) / 2).min(stack.len());
        &stack[..len_u16]
    } else {
        let err = unsafe { GetLastError() };
        if err != ERROR_INSUFFICIENT_BUFFER || byte_len == 0 {
            return if err == 0 {
                Ok(Vec::new())
            } else {
                Err(winhttp_hop_error(err))
            };
        }
        let mut wide = vec![0u16; (byte_len as usize).div_ceil(2)];
        let ok2 = unsafe {
            WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                ptr::null(),
                wide.as_mut_ptr().cast(),
                &mut byte_len,
                ptr::null_mut(),
            )
        };
        if ok2 == 0 {
            return Err(winhttp_hop_error(unsafe { GetLastError() }));
        }
        let len_u16 = ((byte_len as usize) / 2).min(wide.len());
        wide.truncate(len_u16);
        wide_owned = wide;
        &wide_owned
    };

    let text = String::from_utf16_lossy(wide_slice);
    let mut headers = Vec::new();
    for (idx, line) in text.split("\r\n").enumerate() {
        if idx == 0 || line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    Ok(headers)
}

pub(super) fn request_target(url: &str) -> String {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let no_frag = after_scheme.split('#').next().unwrap_or(after_scheme);
    match no_frag.find(['/', '?']) {
        Some(pos) => {
            let tail = &no_frag[pos..];
            if tail.starts_with('?') {
                format!("/{tail}")
            } else {
                tail.to_owned()
            }
        }
        None => "/".to_owned(),
    }
}

pub(super) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
