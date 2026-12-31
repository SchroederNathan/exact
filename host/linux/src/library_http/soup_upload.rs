//! Upload feeder (`HopBody::Stream` and `HopBody::File`) and response destination state for
//! Linux `libsoup-3.0` (LLP 1279 step 5b).

use super::soup_ffi::*;
use super::staging::{open_upload_file, read_upload_exact, StagingFile};
use exact_service_http::{HopBody, HopError, HopEvent, HopRequest, NetErrorKind};
use std::{
    collections::VecDeque,
    ffi::{c_int, c_void},
    fs::File,
    os::fd::{AsRawFd, IntoRawFd, OwnedFd},
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) const UPLOAD_WINDOW_BYTES: usize = 512 * 1024;
pub(super) const UPLOAD_CHUNK_BYTES: usize = 256 * 1024;
pub(super) const FILE_UPLOAD_CHUNK_BYTES: usize = 256 * 1024;
pub(super) const PIPE_BUF_BYTES: c_int = 1024 * 1024;
pub(super) const PROGRESS_MIN_BYTES: u64 = 256 * 1024;
pub(super) const PROGRESS_MIN_INTERVAL: Duration = Duration::from_millis(100);

pub(super) enum UploadFeeder {
    Stream {
        writer: OwnedFd,
        source: *mut c_void,
        pending: VecDeque<Vec<u8>>,
        front_off: usize,
        queued_bytes: usize,
        pending_wants: VecDeque<usize>,
        credit_outstanding: usize,
        eof: bool,
        sent_bytes: u64,
        total_bytes: Option<u64>,
        last_prog_bytes: u64,
        last_prog_at: Instant,
    },
    FileRange {
        writer: OwnedFd,
        source: *mut c_void,
        file: File,
        remaining: u64,
        total_bytes: u64,
        sent_bytes: u64,
        last_prog_bytes: u64,
        last_prog_at: Instant,
        buf: Vec<u8>,
        off: usize,
    },
}

impl UploadFeeder {
    pub(super) fn destroy_source(&mut self, api: SoupApi) {
        let src = match self {
            Self::Stream { source, .. } | Self::FileRange { source, .. } => source,
        };
        if !src.is_null() {
            unsafe {
                (api.g_source_destroy)(*src);
                (api.g_source_unref)(*src);
            }
            *src = ptr::null_mut();
        }
    }

    pub(super) fn has_source(&self) -> bool {
        match self {
            Self::Stream { source, .. } | Self::FileRange { source, .. } => !source.is_null(),
        }
    }

    pub(super) fn fd_and_source(&mut self) -> (c_int, &mut *mut c_void) {
        match self {
            Self::Stream { writer, source, .. } | Self::FileRange { writer, source, .. } => {
                (writer.as_raw_fd(), source)
            }
        }
    }

    /// Pumps outbound upload bytes into the non-blocking upload pipe and returns
    /// `(events, fail_err, need_watch, close_now)` for the caller to process outside any borrow.
    pub(super) fn pump_step(
        &mut self,
        report_progress: bool,
    ) -> (Vec<HopEvent>, Option<HopError>, bool, bool) {
        let mut events = Vec::new();
        let mut close_now = false;
        let mut need_watch = false;
        let mut fail_err: Option<HopError> = None;

        match self {
            Self::Stream {
                writer,
                pending,
                front_off,
                queued_bytes,
                pending_wants,
                credit_outstanding,
                eof,
                sent_bytes,
                total_bytes,
                last_prog_bytes,
                last_prog_at,
                ..
            } => {
                while let Some(front) = pending.front() {
                    if *front_off >= front.len() {
                        pending.pop_front();
                        *front_off = 0;
                        continue;
                    }
                    let slice = &front[*front_off..];
                    match nonblocking_pipe_write(writer.as_raw_fd(), slice) {
                        SendRes::Wrote(n) => {
                            *front_off += n;
                            *queued_bytes = queued_bytes.saturating_sub(n);
                            *sent_bytes = sent_bytes.saturating_add(n as u64);
                            if *front_off >= front.len() {
                                pending.pop_front();
                                *front_off = 0;
                            }
                            if report_progress
                                && (sent_bytes.saturating_sub(*last_prog_bytes)
                                    >= PROGRESS_MIN_BYTES
                                    || last_prog_at.elapsed() >= PROGRESS_MIN_INTERVAL)
                            {
                                *last_prog_bytes = *sent_bytes;
                                *last_prog_at = Instant::now();
                                events.push(HopEvent::Progress {
                                    upload: true,
                                    bytes_done: *sent_bytes,
                                    bytes_total: *total_bytes,
                                });
                            }
                        }
                        SendRes::WouldBlock => {
                            need_watch = true;
                            break;
                        }
                        SendRes::Closed => {
                            close_now = true;
                            break;
                        }
                        SendRes::Err(e) => {
                            fail_err = Some(HopError::new(
                                NetErrorKind::NoConnection,
                                format!("upload stream write failed: {e}"),
                            ));
                            break;
                        }
                    }
                }
                if !close_now && fail_err.is_none() {
                    if *eof && !need_watch {
                        if report_progress {
                            events.push(HopEvent::Progress {
                                upload: true,
                                bytes_done: *sent_bytes,
                                bytes_total: *total_bytes,
                            });
                        }
                        close_now = true;
                    } else if !*eof && pending.len() < 4 && pending_wants.len() < 2 {
                        let inflight = queued_bytes.saturating_add(*credit_outstanding);
                        if inflight <= UPLOAD_CHUNK_BYTES {
                            let grant = UPLOAD_WINDOW_BYTES
                                .saturating_sub(inflight)
                                .min(UPLOAD_CHUNK_BYTES);
                            if grant > 0 {
                                *credit_outstanding = credit_outstanding.saturating_add(grant);
                                pending_wants.push_back(grant);
                                events.push(HopEvent::BodyWant { max_bytes: grant });
                            }
                        }
                    }
                }
            }
            Self::FileRange {
                writer,
                file,
                remaining,
                total_bytes,
                sent_bytes,
                last_prog_bytes,
                last_prog_at,
                buf,
                off,
                ..
            } => loop {
                if *off < buf.len() {
                    match nonblocking_pipe_write(writer.as_raw_fd(), &buf[*off..]) {
                        SendRes::Wrote(n) => {
                            *off += n;
                            *sent_bytes = sent_bytes.saturating_add(n as u64);
                            if *off >= buf.len() {
                                buf.clear();
                                *off = 0;
                            }
                            if report_progress
                                && (sent_bytes.saturating_sub(*last_prog_bytes)
                                    >= PROGRESS_MIN_BYTES
                                    || last_prog_at.elapsed() >= PROGRESS_MIN_INTERVAL)
                            {
                                *last_prog_bytes = *sent_bytes;
                                *last_prog_at = Instant::now();
                                events.push(HopEvent::Progress {
                                    upload: true,
                                    bytes_done: *sent_bytes,
                                    bytes_total: Some(*total_bytes),
                                });
                            }
                        }
                        SendRes::WouldBlock => {
                            need_watch = true;
                            break;
                        }
                        SendRes::Closed => {
                            close_now = true;
                            break;
                        }
                        SendRes::Err(e) => {
                            fail_err = Some(HopError::new(
                                NetErrorKind::NoConnection,
                                format!("file range upload write failed: {e}"),
                            ));
                            break;
                        }
                    }
                } else if *remaining == 0 {
                    if report_progress {
                        events.push(HopEvent::Progress {
                            upload: true,
                            bytes_done: *sent_bytes,
                            bytes_total: Some(*total_bytes),
                        });
                    }
                    close_now = true;
                    break;
                } else {
                    buf.resize(FILE_UPLOAD_CHUNK_BYTES, 0);
                    match read_upload_exact(file, buf, *remaining) {
                        Ok(0) => {
                            buf.clear();
                            close_now = true;
                            break;
                        }
                        Ok(n) => {
                            buf.truncate(n);
                            *off = 0;
                            *remaining = remaining.saturating_sub(n as u64);
                        }
                        Err(e) => {
                            fail_err = Some(HopError::new(NetErrorKind::Other, e));
                            break;
                        }
                    }
                }
            },
        }
        (events, fail_err, need_watch, close_now)
    }
}

pub(super) enum DestMode {
    Stream {
        credits: u32,
        pending_eof_chunk: Option<Vec<u8>>,
    },
    File {
        path: String,
        staging: Option<StagingFile>,
        last_prog_bytes: u64,
        last_prog_at: Instant,
    },
}

pub(super) struct PreparedBody {
    pub(super) upload_feeder: Option<UploadFeeder>,
    pub(super) initial_body_want: bool,
    pub(super) direct_upload_total: Option<u64>,
}

unsafe extern "C" fn destroy_arc_slice(data: *mut c_void) {
    if !data.is_null() {
        drop(unsafe { Box::from_raw(data.cast::<Arc<[u8]>>()) });
    }
}

pub(super) fn attach_request_body(
    api: SoupApi,
    msg: *mut c_void,
    req: &HopRequest,
) -> Result<PreparedBody, HopError> {
    let mut upload_feeder = None;
    let mut initial_body_want = false;
    let mut direct_upload_total = None;

    match &req.body {
        HopBody::Empty => {}
        HopBody::Bytes(bytes) if bytes.is_empty() => {}
        HopBody::Bytes(bytes) => {
            direct_upload_total = Some(bytes.len() as u64);
            let boxed = Box::new(bytes.clone());
            let data_ptr = boxed.as_ptr().cast();
            let data_len = boxed.len();
            let user_data = Box::into_raw(boxed).cast();
            let gbytes = unsafe {
                (api.g_bytes_new_with_free_func)(
                    data_ptr,
                    data_len,
                    Some(destroy_arc_slice),
                    user_data,
                )
            };
            unsafe {
                (api.soup_message_set_request_body_from_bytes)(msg, ptr::null(), gbytes);
                (api.g_bytes_unref)(gbytes);
            }
        }
        HopBody::File {
            path,
            start,
            length,
        } => {
            let (file, upload_len, total_len) = open_upload_file(path, *start, *length)
                .map_err(|why| HopError::new(NetErrorKind::InvalidInput, why))?;
            let upload_isize = isize::try_from(upload_len).map_err(|_| {
                HopError::new(
                    NetErrorKind::InvalidInput,
                    "upload file size exceeds platform limit",
                )
            })?;
            if upload_len > 0 {
                if *start == 0 && upload_len == total_len && !req.report_progress {
                    let fd = file.into_raw_fd();
                    let gstream = unsafe { (api.g_unix_input_stream_new)(fd, 1) };
                    unsafe {
                        (api.soup_message_set_request_body)(
                            msg,
                            ptr::null(),
                            gstream,
                            upload_isize,
                        );
                        (api.g_object_unref)(gstream);
                    }
                } else {
                    let (reader, writer) =
                        create_nonblocking_pipe(PIPE_BUF_BYTES).map_err(|e| {
                            HopError::new(
                                NetErrorKind::Other,
                                format!("create upload pipe failed: {e}"),
                            )
                        })?;
                    let rfd = reader.into_raw_fd();
                    let gstream = unsafe { (api.g_unix_input_stream_new)(rfd, 1) };
                    unsafe {
                        (api.soup_message_set_request_body)(
                            msg,
                            ptr::null(),
                            gstream,
                            upload_isize,
                        );
                        (api.g_object_unref)(gstream);
                    }
                    upload_feeder = Some(UploadFeeder::FileRange {
                        writer,
                        source: ptr::null_mut(),
                        file,
                        remaining: upload_len,
                        total_bytes: upload_len,
                        sent_bytes: 0,
                        last_prog_bytes: 0,
                        last_prog_at: Instant::now(),
                        buf: Vec::new(),
                        off: 0,
                    });
                }
            }
        }
        HopBody::Stream { length } => {
            let content_len = match length {
                None => -1isize,
                Some(n) => isize::try_from(*n).map_err(|_| {
                    HopError::new(
                        NetErrorKind::InvalidInput,
                        "upload length exceeds platform limit",
                    )
                })?,
            };
            let (reader, writer) = create_nonblocking_pipe(PIPE_BUF_BYTES).map_err(|e| {
                HopError::new(
                    NetErrorKind::Other,
                    format!("create upload stream failed: {e}"),
                )
            })?;
            let rfd = reader.into_raw_fd();
            let gstream = unsafe { (api.g_unix_input_stream_new)(rfd, 1) };
            unsafe {
                (api.soup_message_set_request_body)(msg, ptr::null(), gstream, content_len);
                (api.g_object_unref)(gstream);
            }
            let mut pending_wants = VecDeque::new();
            pending_wants.push_back(UPLOAD_CHUNK_BYTES);
            upload_feeder = Some(UploadFeeder::Stream {
                writer,
                source: ptr::null_mut(),
                pending: VecDeque::new(),
                front_off: 0,
                queued_bytes: 0,
                pending_wants,
                credit_outstanding: UPLOAD_CHUNK_BYTES,
                eof: false,
                sent_bytes: 0,
                total_bytes: *length,
                last_prog_bytes: 0,
                last_prog_at: Instant::now(),
            });
            initial_body_want = true;
        }
    }

    Ok(PreparedBody {
        upload_feeder,
        initial_body_want,
        direct_upload_total,
    })
}
