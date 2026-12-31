//! Dynamic `dlopen`/`dlsym` bindings for GLib, GObject, GIO, and `libsoup-3.0` (cached once per
//! process via `OnceLock`), plus non-blocking `MSG_NOSIGNAL` upload socket writes (LLP 1279,
//! step 2 & step 5b).

use exact_service_http::NetErrorKind;
use std::{
    ffi::{c_char, c_int, c_ulong, c_void, CStr},
    io::ErrorKind,
    os::fd::{FromRawFd, OwnedFd},
    sync::OnceLock,
};

pub(super) const RTLD_NOW: c_int = 2;
pub(super) const G_PRIORITY_DEFAULT: c_int = 0;
pub(super) const G_IO_OUT: u32 = 4;
pub(super) const G_IO_ERR: u32 = 8;
pub(super) const G_IO_HUP: u32 = 16;
pub(super) const SOUP_MESSAGE_NO_REDIRECT: u32 = 1 << 1;
pub(super) const SOUP_MESSAGE_NEW_CONNECTION: u32 = 1 << 2;
pub(super) const SOUP_MESSAGE_DO_NOT_USE_AUTH_CACHE: u32 = 1 << 4;

#[repr(C)]
pub(super) struct GError {
    pub domain: u32,
    pub code: c_int,
    pub message: *const c_char,
}

pub(super) type GSourceFunc = unsafe extern "C" fn(*mut c_void) -> c_int;
pub(super) type GUnixFdSourceFunc = unsafe extern "C" fn(c_int, u32, *mut c_void) -> c_int;
pub(super) type GDestroyNotify = unsafe extern "C" fn(*mut c_void);
/// Exact two-argument `GClosureNotify` signature required by `g_signal_connect_data`.
pub(super) type GClosureNotify = unsafe extern "C" fn(*mut c_void, *mut c_void);
pub(super) type GAsyncReadyCallback = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
pub(super) type SoupHeadersForeach =
    unsafe extern "C" fn(*const c_char, *const c_char, *mut c_void);

unsafe extern "C" {
    fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
    fn sigemptyset(set: *mut [u64; 16]) -> c_int;
    fn sigaddset(set: *mut [u64; 16], signum: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const [u64; 16], oldset: *mut [u64; 16]) -> c_int;
}

/// Dynamic function table resolved from GLib, GObject, GIO, and libsoup 3.
#[derive(Clone, Copy)]
pub(super) struct SoupApi {
    // GLib
    pub g_main_context_new: unsafe extern "C" fn() -> *mut c_void,
    pub g_main_context_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub g_main_context_unref: unsafe extern "C" fn(*mut c_void),
    pub g_main_context_push_thread_default: unsafe extern "C" fn(*mut c_void),
    pub g_main_context_pop_thread_default: unsafe extern "C" fn(*mut c_void),
    pub g_main_context_iteration: unsafe extern "C" fn(*mut c_void, c_int) -> c_int,
    pub g_main_loop_new: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
    pub g_main_loop_run: unsafe extern "C" fn(*mut c_void),
    pub g_main_loop_quit: unsafe extern "C" fn(*mut c_void),
    pub g_main_loop_unref: unsafe extern "C" fn(*mut c_void),
    pub g_idle_source_new: unsafe extern "C" fn() -> *mut c_void,
    pub g_timeout_source_new: unsafe extern "C" fn(u32) -> *mut c_void,
    pub g_unix_fd_source_new: unsafe extern "C" fn(c_int, u32) -> *mut c_void,
    pub g_get_monotonic_time: unsafe extern "C" fn() -> i64,
    pub g_source_set_ready_time: unsafe extern "C" fn(*mut c_void, i64),
    pub g_source_set_callback:
        unsafe extern "C" fn(*mut c_void, Option<GSourceFunc>, *mut c_void, Option<GDestroyNotify>),
    pub g_source_attach: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32,
    pub g_source_destroy: unsafe extern "C" fn(*mut c_void),
    pub g_source_unref: unsafe extern "C" fn(*mut c_void),
    pub g_bytes_new_with_free_func: unsafe extern "C" fn(
        *const c_void,
        usize,
        Option<GDestroyNotify>,
        *mut c_void,
    ) -> *mut c_void,
    pub g_bytes_unref: unsafe extern "C" fn(*mut c_void),
    pub g_error_free: unsafe extern "C" fn(*mut GError),
    pub g_quark_to_string: unsafe extern "C" fn(u32) -> *const c_char,
    // GObject
    pub g_object_ref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub g_object_unref: unsafe extern "C" fn(*mut c_void),
    pub g_signal_connect_data: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_void,
        *mut c_void,
        Option<GClosureNotify>,
        u32,
    ) -> c_ulong,
    pub g_signal_handler_disconnect: unsafe extern "C" fn(*mut c_void, c_ulong),
    // GIO
    pub g_cancellable_new: unsafe extern "C" fn() -> *mut c_void,
    pub g_cancellable_cancel: unsafe extern "C" fn(*mut c_void),
    pub g_cancellable_is_cancelled: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub g_input_stream_read_async: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        usize,
        c_int,
        *mut c_void,
        Option<GAsyncReadyCallback>,
        *mut c_void,
    ),
    pub g_input_stream_read_finish:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut GError) -> isize,
    #[cfg(test)]
    pub g_input_stream_read: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        usize,
        *mut c_void,
        *mut *mut GError,
    ) -> isize,
    pub g_unix_input_stream_new: unsafe extern "C" fn(c_int, c_int) -> *mut c_void,
    pub g_tls_file_database_new:
        unsafe extern "C" fn(*const c_char, *mut *mut GError) -> *mut c_void,
    // libsoup-3.0
    pub soup_session_new_with_options: unsafe extern "C" fn(*const c_char, ...) -> *mut c_void,
    pub soup_session_abort: unsafe extern "C" fn(*mut c_void),
    pub soup_session_remove_feature_by_type: unsafe extern "C" fn(*mut c_void, usize),
    pub soup_session_set_tls_database: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub soup_auth_manager_get_type: unsafe extern "C" fn() -> usize,
    pub soup_session_send_async: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        c_int,
        *mut c_void,
        Option<GAsyncReadyCallback>,
        *mut c_void,
    ),
    pub soup_session_send_finish:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut *mut GError) -> *mut c_void,
    #[cfg(test)]
    pub soup_session_send: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut *mut GError,
    ) -> *mut c_void,
    pub soup_message_new: unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void,
    pub soup_message_add_flags: unsafe extern "C" fn(*mut c_void, u32),
    pub soup_message_get_status: unsafe extern "C" fn(*mut c_void) -> u32,
    pub soup_message_get_request_headers: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub soup_message_get_response_headers: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    pub soup_message_headers_append:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char),
    pub soup_message_headers_foreach:
        unsafe extern "C" fn(*mut c_void, SoupHeadersForeach, *mut c_void),
    pub soup_message_set_request_body:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, isize),
    pub soup_message_set_request_body_from_bytes:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void),
}

// SAFETY: Function pointers from shared libraries are immutable and safe across threads.
unsafe impl Send for SoupApi {}
unsafe impl Sync for SoupApi {}

fn last_dlerror() -> String {
    unsafe { dlerror().as_ref().map(|p| CStr::from_ptr(p)) }.map_or_else(
        || "unknown dynamic linker error".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    )
}

fn open_so(name: &CStr) -> Result<*mut c_void, String> {
    let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
    if handle.is_null() {
        return Err(format!(
            "cannot load {} ({}); install libsoup-3.0-0",
            name.to_string_lossy(),
            last_dlerror()
        ));
    }
    Ok(handle)
}

unsafe fn load_sym<T: Copy>(handle: *mut c_void, name: &CStr) -> Result<T, String> {
    let ptr = unsafe { dlsym(handle, name.as_ptr()) };
    if ptr.is_null() {
        return Err(format!(
            "missing symbol {}: {}",
            name.to_string_lossy(),
            last_dlerror()
        ));
    }
    Ok(unsafe { std::mem::transmute_copy(&ptr) })
}

static CACHED_API: OnceLock<Result<SoupApi, String>> = OnceLock::new();

impl SoupApi {
    pub(super) fn load() -> Result<Self, String> {
        CACHED_API.get_or_init(Self::load_uncached).clone()
    }

    fn load_uncached() -> Result<Self, String> {
        let glib = open_so(c"libglib-2.0.so.0")?;
        let gobj = open_so(c"libgobject-2.0.so.0")?;
        let gio = open_so(c"libgio-2.0.so.0")?;
        let soup = open_so(c"libsoup-3.0.so.0")?;
        unsafe {
            Ok(Self {
                g_main_context_new: load_sym(glib, c"g_main_context_new")?,
                g_main_context_ref: load_sym(glib, c"g_main_context_ref")?,
                g_main_context_unref: load_sym(glib, c"g_main_context_unref")?,
                g_main_context_push_thread_default: load_sym(
                    glib,
                    c"g_main_context_push_thread_default",
                )?,
                g_main_context_pop_thread_default: load_sym(
                    glib,
                    c"g_main_context_pop_thread_default",
                )?,
                g_main_context_iteration: load_sym(glib, c"g_main_context_iteration")?,
                g_main_loop_new: load_sym(glib, c"g_main_loop_new")?,
                g_main_loop_run: load_sym(glib, c"g_main_loop_run")?,
                g_main_loop_quit: load_sym(glib, c"g_main_loop_quit")?,
                g_main_loop_unref: load_sym(glib, c"g_main_loop_unref")?,
                g_idle_source_new: load_sym(glib, c"g_idle_source_new")?,
                g_timeout_source_new: load_sym(glib, c"g_timeout_source_new")?,
                g_unix_fd_source_new: load_sym(glib, c"g_unix_fd_source_new")?,
                g_get_monotonic_time: load_sym(glib, c"g_get_monotonic_time")?,
                g_source_set_ready_time: load_sym(glib, c"g_source_set_ready_time")?,
                g_source_set_callback: load_sym(glib, c"g_source_set_callback")?,
                g_source_attach: load_sym(glib, c"g_source_attach")?,
                g_source_destroy: load_sym(glib, c"g_source_destroy")?,
                g_source_unref: load_sym(glib, c"g_source_unref")?,
                g_bytes_new_with_free_func: load_sym(glib, c"g_bytes_new_with_free_func")?,
                g_bytes_unref: load_sym(glib, c"g_bytes_unref")?,
                g_error_free: load_sym(glib, c"g_error_free")?,
                g_quark_to_string: load_sym(glib, c"g_quark_to_string")?,
                g_object_ref: load_sym(gobj, c"g_object_ref")?,
                g_object_unref: load_sym(gobj, c"g_object_unref")?,
                g_signal_connect_data: load_sym(gobj, c"g_signal_connect_data")?,
                g_signal_handler_disconnect: load_sym(gobj, c"g_signal_handler_disconnect")?,
                g_cancellable_new: load_sym(gio, c"g_cancellable_new")?,
                g_cancellable_cancel: load_sym(gio, c"g_cancellable_cancel")?,
                g_cancellable_is_cancelled: load_sym(gio, c"g_cancellable_is_cancelled")?,
                g_input_stream_read_async: load_sym(gio, c"g_input_stream_read_async")?,
                g_input_stream_read_finish: load_sym(gio, c"g_input_stream_read_finish")?,
                #[cfg(test)]
                g_input_stream_read: load_sym(gio, c"g_input_stream_read")?,
                g_unix_input_stream_new: load_sym(gio, c"g_unix_input_stream_new")?,
                g_tls_file_database_new: load_sym(gio, c"g_tls_file_database_new")?,
                soup_session_new_with_options: load_sym(soup, c"soup_session_new_with_options")?,
                soup_session_abort: load_sym(soup, c"soup_session_abort")?,
                soup_session_remove_feature_by_type: load_sym(
                    soup,
                    c"soup_session_remove_feature_by_type",
                )?,
                soup_session_set_tls_database: load_sym(soup, c"soup_session_set_tls_database")?,
                soup_auth_manager_get_type: load_sym(soup, c"soup_auth_manager_get_type")?,
                soup_session_send_async: load_sym(soup, c"soup_session_send_async")?,
                soup_session_send_finish: load_sym(soup, c"soup_session_send_finish")?,
                #[cfg(test)]
                soup_session_send: load_sym(soup, c"soup_session_send")?,
                soup_message_new: load_sym(soup, c"soup_message_new")?,
                soup_message_add_flags: load_sym(soup, c"soup_message_add_flags")?,
                soup_message_get_status: load_sym(soup, c"soup_message_get_status")?,
                soup_message_get_request_headers: load_sym(
                    soup,
                    c"soup_message_get_request_headers",
                )?,
                soup_message_get_response_headers: load_sym(
                    soup,
                    c"soup_message_get_response_headers",
                )?,
                soup_message_headers_append: load_sym(soup, c"soup_message_headers_append")?,
                soup_message_headers_foreach: load_sym(soup, c"soup_message_headers_foreach")?,
                soup_message_set_request_body: load_sym(soup, c"soup_message_set_request_body")?,
                soup_message_set_request_body_from_bytes: load_sym(
                    soup,
                    c"soup_message_set_request_body_from_bytes",
                )?,
            })
        }
    }
}

/// Raises `SO_SNDBUF` / `SO_RCVBUF` on the internal upload `AF_UNIX` pair so 256 KiB upload
/// chunks write without unnecessary mid-chunk `WouldBlock` splits.
/// Blocks `SIGPIPE` on the dedicated `exact-soup-http` worker thread (P12: no process-wide
/// signal handler mutation) so writing to a closed upload pipe returns `EPIPE` cleanly.
pub(super) fn block_sigpipe_on_current_thread() {
    const SIG_BLOCK: c_int = 0;
    const SIGPIPE: c_int = 13;
    let mut set = [0u64; 16];
    unsafe {
        let _ = sigemptyset(&mut set);
        let _ = sigaddset(&mut set, SIGPIPE);
        let _ = pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut());
    }
}

/// Creates a non-blocking, close-on-exec Linux pipe and asks the kernel for a `size`-byte pipe
/// ring buffer (allowed unprivileged up to `/proc/sys/fs/pipe-max-size`, typically 1 MiB).
pub(super) fn create_nonblocking_pipe(size: c_int) -> std::io::Result<(OwnedFd, OwnedFd)> {
    const O_NONBLOCK: c_int = 0x800;
    const O_CLOEXEC: c_int = 0x80000;
    const F_SETPIPE_SZ: c_int = 1031;
    let mut fds = [-1 as c_int; 2];
    if unsafe { pipe2(fds.as_mut_ptr(), O_NONBLOCK | O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let reader = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    let writer = unsafe { OwnedFd::from_raw_fd(fds[1]) };
    let _ = unsafe { fcntl(fds[1], F_SETPIPE_SZ, size) };
    Ok((reader, writer))
}

pub(super) enum SendRes {
    Wrote(usize),
    WouldBlock,
    Closed,
    Err(std::io::Error),
}

pub(super) fn nonblocking_pipe_write(fd: c_int, data: &[u8]) -> SendRes {
    loop {
        let rc = unsafe { write(fd, data.as_ptr().cast(), data.len()) };
        if rc > 0 {
            return SendRes::Wrote(rc as usize);
        }
        if rc == 0 {
            return SendRes::Closed;
        }
        let err = std::io::Error::last_os_error();
        match err.kind() {
            ErrorKind::Interrupted => continue,
            ErrorKind::WouldBlock => return SendRes::WouldBlock,
            ErrorKind::BrokenPipe | ErrorKind::ConnectionReset => return SendRes::Closed,
            _ => return SendRes::Err(err),
        }
    }
}

fn decode_http_field(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

pub(super) unsafe extern "C" fn collect_header(
    name: *const c_char,
    value: *const c_char,
    user_data: *mut c_void,
) {
    if name.is_null() || value.is_null() {
        return;
    }
    let headers = unsafe { &mut *user_data.cast::<Vec<(String, String)>>() };
    let k = decode_http_field(unsafe { CStr::from_ptr(name) }.to_bytes());
    let v = decode_http_field(unsafe { CStr::from_ptr(value) }.to_bytes());
    headers.push((k, v));
}

pub(super) fn take_gerror(api: SoupApi, err: *mut GError) -> (NetErrorKind, String) {
    if err.is_null() {
        return (NetErrorKind::Other, "HTTP request failed".into());
    }
    let (domain_name, code, msg) = unsafe {
        let d_ptr = (api.g_quark_to_string)((*err).domain);
        let d = if d_ptr.is_null() {
            String::new()
        } else {
            CStr::from_ptr(d_ptr).to_string_lossy().into_owned()
        };
        let m = (*err)
            .message
            .as_ref()
            .map(|p| CStr::from_ptr(p).to_string_lossy().into_owned())
            .unwrap_or_else(|| "HTTP request failed".to_owned());
        (d, (*err).code, m)
    };
    unsafe { (api.g_error_free)(err) };
    let kind = match domain_name.as_str() {
        "g-resolver-error-quark" => NetErrorKind::NameNotFound,
        "g-tls-error-quark" => NetErrorKind::Tls,
        "g-io-error-quark" => match code {
            19 => NetErrorKind::Cancelled,
            24 => NetErrorKind::Timeout,
            37..=39 | 44 => NetErrorKind::NoConnection,
            _ => NetErrorKind::classify_message(&msg),
        },
        _ => NetErrorKind::classify_message(&msg),
    };
    (kind, msg)
}
