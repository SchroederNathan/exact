//! Pooled asynchronous streaming HTTP wire codec, event routing, and background transfer codec
//! for compiled app libraries on Android (LLP 1279, step 2 & step 5b).
//!
//! Each opened library owns one `LibraryHttpPool` (`AndroidLibraryHttpPool` pairing `HttpEngine`
//! with an unbounded `UrlConnectionLibraryHttpPool` for HTTP/1.1 origins on API 34+ / API 31-33
//! S-ext >= 7, or `UrlConnectionLibraryHttpPool` on API 29-30), closed with it.

use exact_service_http::{
    b64_decode, HopError, HopEvent, NetErrorKind, OnHopEvent, TransferDirection, TransferEventKind,
    TransferInfo, TransferOpError, TransferSpec, TransferState, TransferUpdate,
    ERR_ALREADY_RUNNING,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub(crate) const EV_HEAD: i32 = 1;
pub(crate) const EV_CHUNK: i32 = 2;
pub(crate) const EV_BODY_WANT: i32 = 3;
pub(crate) const EV_FILE_DONE: i32 = 4;
pub(crate) const EV_FAILED: i32 = 5;
pub(crate) const EV_PROGRESS: i32 = 6;

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const FLAG_REPORT_PROGRESS: i32 = 0x80;

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const BODY_NONE: i32 = 0;
#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const BODY_BYTES: i32 = 1;
#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const BODY_STREAM: i32 = 2;
#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const BODY_FILE: i32 = 3;

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const DEST_STREAM: i32 = 0;
#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) const DEST_FILE: i32 = 1;

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) struct PoolState {
    pending: Mutex<BTreeMap<u64, OnHopEvent>>,
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
impl PoolState {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::default(),
        })
    }

    pub(crate) fn insert(&self, id: u64, on_event: OnHopEvent) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, on_event);
    }

    pub(crate) fn remove(&self, id: u64) -> Option<OnHopEvent> {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id)
    }

    pub(crate) fn clear(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub(crate) fn deliver(&self, id: u64, kind: i32, status: u16, data: Vec<u8>, extra: i64) {
        let terminal =
            kind == EV_FAILED || kind == EV_FILE_DONE || (kind == EV_CHUNK && extra != 0);
        let sink = {
            let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            if terminal {
                map.remove(&id)
            } else {
                map.get(&id).cloned()
            }
        };
        let Some(sink) = sink else { return };
        match kind {
            EV_HEAD => match decode_headers(&data) {
                Ok(headers) => sink(HopEvent::Head { status, headers }),
                Err(why) => {
                    self.remove(id);
                    sink(HopEvent::Failed(HopError::new(NetErrorKind::Protocol, why)));
                }
            },
            EV_CHUNK => sink(HopEvent::Chunk {
                bytes: data,
                done: extra != 0,
            }),
            EV_BODY_WANT => sink(HopEvent::BodyWant {
                max_bytes: usize::try_from(extra.max(0)).unwrap_or(usize::MAX),
            }),
            EV_PROGRESS => {
                let bytes_total = if data.len() == 8 {
                    Some(u64::from_le_bytes(data.try_into().unwrap()))
                } else {
                    None
                };
                sink(HopEvent::Progress {
                    upload: status == 0,
                    bytes_done: extra.max(0) as u64,
                    bytes_total,
                });
            }
            EV_FILE_DONE => sink(HopEvent::FileDone {
                bytes_written: extra.max(0) as u64,
            }),
            EV_FAILED => sink(HopEvent::Failed(HopError::new(
                NetErrorKind::from_u8(status as u8),
                String::from_utf8_lossy(&data).into_owned(),
            ))),
            _ => {}
        }
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    let len = u32::try_from(s.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&s.as_bytes()[..len as usize]);
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn encode_head(url: &str, method: &str, headers: &[(String, String)]) -> Vec<u8> {
    let mut cap = 12 + url.len() + method.len();
    for (k, v) in headers {
        cap += 8 + k.len() + v.len();
    }
    let mut out = Vec::with_capacity(cap);
    push_str(&mut out, url);
    push_str(&mut out, method);
    out.extend_from_slice(&(headers.len() as u32).to_le_bytes());
    for (k, v) in headers {
        push_str(&mut out, k);
        push_str(&mut out, v);
    }
    out
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn encode_transfer_spec(spec: &TransferSpec) -> Vec<u8> {
    let mut out = Vec::new();
    push_str(&mut out, &spec.id);
    push_str(&mut out, spec.direction.as_str());
    push_str(&mut out, spec.method.as_str());
    push_str(&mut out, &spec.url);
    push_str(&mut out, &spec.file_path);
    out.extend_from_slice(&(spec.headers.len() as u32).to_le_bytes());
    for (k, v) in &spec.headers {
        push_str(&mut out, k);
        push_str(&mut out, v);
    }
    if let Some(notif) = &spec.user_initiated {
        out.push(1);
        push_str(&mut out, &notif.title);
        push_str(&mut out, notif.body.as_deref().unwrap_or(""));
    } else {
        out.push(0);
    }
    out
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn decode_transfer_op_error(msg: String) -> TransferOpError {
    if let Some(rest) = msg.strip_prefix("E_ALREADY_RUNNING:") {
        TransferOpError::new(ERR_ALREADY_RUNNING, rest)
    } else if let Some(rest) = msg.strip_prefix("E_INVALID:") {
        TransferOpError::invalid(rest)
    } else {
        TransferOpError::transfer(msg)
    }
}

pub(crate) fn decode_headers(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut at = 0usize;
    let read_u32 = |at: &mut usize| -> Result<usize, String> {
        let slice = bytes
            .get(*at..*at + 4)
            .ok_or_else(|| "truncated response headers".to_owned())?;
        *at += 4;
        Ok(u32::from_le_bytes(slice.try_into().unwrap()) as usize)
    };
    let read_str = |at: &mut usize| -> Result<&str, String> {
        let len = read_u32(at)?;
        let slice = bytes
            .get(*at..*at + len)
            .ok_or_else(|| "truncated response header field".to_owned())?;
        *at += len;
        std::str::from_utf8(slice).map_err(|_| "invalid UTF-8 in response header".to_owned())
    };
    let count = read_u32(&mut at)?;
    let max_possible = (bytes.len().saturating_sub(at)) / 8;
    if count > max_possible {
        return Err("truncated response header table".into());
    }
    let mut pairs = Vec::with_capacity(count);
    for _ in 0..count {
        let name = read_str(&mut at)?;
        let value = read_str(&mut at)?;
        pairs.push((name.to_owned(), value.to_owned()));
    }
    if at != bytes.len() {
        return Err("trailing bytes in response headers".into());
    }
    Ok(pairs)
}

/// Zero-dependency parser for JSON objects emitted by `LibraryTransferManager`.
#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn parse_transfer_info(bytes: &[u8]) -> Result<TransferInfo, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "invalid UTF-8 transfer json".to_owned())?;
    let mut cur = JsonCur::new(text);
    let obj = cur.parse_object()?;
    cur.expect_eof()?;
    transfer_info_from_map(&obj)
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn parse_transfer_list(bytes: &[u8]) -> Result<Vec<TransferInfo>, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "invalid UTF-8 transfer list".to_owned())?;
    let mut cur = JsonCur::new(text);
    cur.skip_ws();
    cur.expect(b'[')?;
    let mut out = Vec::new();
    loop {
        cur.skip_ws();
        if cur.peek() == Some(b']') {
            cur.pos += 1;
            break;
        }
        let obj = cur.parse_object()?;
        out.push(transfer_info_from_map(&obj)?);
        cur.skip_ws();
        if cur.peek() == Some(b',') {
            cur.pos += 1;
        } else {
            cur.expect(b']')?;
            break;
        }
    }
    cur.expect_eof()?;
    Ok(out)
}

#[cfg_attr(
    not(any(target_os = "android", exact_android_open_url)),
    allow(dead_code)
)]
pub(crate) fn parse_transfer_update(bytes: &[u8]) -> Option<TransferUpdate> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut cur = JsonCur::new(text);
    let obj = cur.parse_object().ok()?;
    cur.expect_eof().ok()?;
    let id = obj.get("id")?.as_str()?.to_owned();
    let kind = match obj.get("kind")?.as_str()? {
        "progress" => TransferEventKind::Progress,
        "completed" => TransferEventKind::Completed,
        "failed" => TransferEventKind::Failed,
        "cancelled" => TransferEventKind::Cancelled,
        _ => return None,
    };
    Some(TransferUpdate {
        id,
        kind,
        bytes_done: obj.get("bytesDone").and_then(JsonVal::as_u64).unwrap_or(0),
        bytes_total: obj.get("bytesTotal").and_then(JsonVal::as_u64),
        status: obj
            .get("status")
            .and_then(JsonVal::as_u64)
            .and_then(|n| u16::try_from(n).ok()),
        error: obj
            .get("error")
            .and_then(JsonVal::as_str)
            .map(str::to_owned),
        response_headers: obj
            .get("responseHeaders")
            .map(JsonVal::as_header_pairs)
            .unwrap_or_default(),
        response_body: obj
            .get("responseBodyBase64")
            .and_then(JsonVal::as_str)
            .and_then(b64_decode),
    })
}

fn transfer_info_from_map(obj: &BTreeMap<String, JsonVal>) -> Result<TransferInfo, String> {
    Ok(TransferInfo {
        id: obj
            .get("id")
            .and_then(JsonVal::as_str)
            .ok_or("missing transfer id")?
            .to_owned(),
        direction: TransferDirection::parse(
            obj.get("direction")
                .and_then(JsonVal::as_str)
                .unwrap_or("download"),
        )
        .unwrap_or(TransferDirection::Download),
        url: obj
            .get("url")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        file_path: obj
            .get("filePath")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_owned(),
        state: TransferState::parse(
            obj.get("state")
                .and_then(JsonVal::as_str)
                .unwrap_or("running"),
        )
        .unwrap_or(TransferState::Running),
        bytes_done: obj.get("bytesDone").and_then(JsonVal::as_u64).unwrap_or(0),
        bytes_total: obj.get("bytesTotal").and_then(JsonVal::as_u64),
        status: obj
            .get("status")
            .and_then(JsonVal::as_u64)
            .and_then(|n| u16::try_from(n).ok()),
        error: obj
            .get("error")
            .and_then(JsonVal::as_str)
            .map(str::to_owned),
        response_headers: obj
            .get("responseHeaders")
            .map(JsonVal::as_header_pairs)
            .unwrap_or_default(),
        response_body: obj
            .get("responseBodyBase64")
            .and_then(JsonVal::as_str)
            .and_then(b64_decode),
    })
}

enum JsonVal {
    Str(String),
    Num(u64),
    Array(Vec<JsonVal>),
    Null,
}

impl JsonVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn as_header_pairs(&self) -> Vec<(String, String)> {
        let JsonVal::Array(rows) = self else {
            return Vec::new();
        };
        rows.iter()
            .filter_map(|row| {
                let JsonVal::Array(pair) = row else {
                    return None;
                };
                Some((
                    pair.first()?.as_str()?.to_owned(),
                    pair.get(1)?.as_str()?.to_owned(),
                ))
            })
            .collect()
    }
}

struct JsonCur<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCur<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' in transfer json", b as char))
        }
    }

    fn expect_eof(&mut self) -> Result<(), String> {
        self.skip_ws();
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err("trailing characters in transfer json".into())
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        let hex = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or("truncated \\u escape")?;
        self.pos += 4;
        std::str::from_utf8(hex)
            .ok()
            .and_then(|s| u16::from_str_radix(s, 16).ok())
            .ok_or_else(|| "invalid \\u hex escape".to_owned())
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while let Some(b) = self.peek() {
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self.peek().ok_or("truncated string escape")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u1 = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&u1) {
                                if self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u") {
                                    self.pos += 2;
                                    let u2 = self.parse_hex4()?;
                                    if (0xDC00..=0xDFFF).contains(&u2) {
                                        let cp = 0x10000
                                            + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                                        out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                                        continue;
                                    }
                                }
                                out.push('\u{FFFD}');
                            } else {
                                out.push(char::from_u32(u1 as u32).unwrap_or('\u{FFFD}'));
                            }
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    let start = self.pos - 1;
                    while let Some(c) = self.peek() {
                        if c == b'"' || c == b'\\' {
                            break;
                        }
                        self.pos += 1;
                    }
                    let slice = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|_| "invalid utf8 in json string")?;
                    out.push_str(slice);
                }
            }
        }
        Err("unterminated json string".into())
    }

    fn parse_value(&mut self, depth: u8) -> Result<JsonVal, String> {
        if depth > 4 {
            return Err("transfer json nested too deeply".into());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'"') => Ok(JsonVal::Str(self.parse_string()?)),
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    if self.peek() == Some(b']') {
                        self.pos += 1;
                        break;
                    }
                    items.push(self.parse_value(depth + 1)?);
                    self.skip_ws();
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        self.expect(b']')?;
                        break;
                    }
                }
                Ok(JsonVal::Array(items))
            }
            Some(b'n') => {
                if self.bytes.get(self.pos..self.pos + 4) == Some(b"null") {
                    self.pos += 4;
                    Ok(JsonVal::Null)
                } else {
                    Err("invalid null token".into())
                }
            }
            Some(b'0'..=b'9') => {
                let start = self.pos;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
                let num = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|_| "invalid integer in transfer json")?
                    .parse::<u64>()
                    .map_err(|_| "integer overflow in transfer json")?;
                Ok(JsonVal::Num(num))
            }
            _ => Err("unexpected value in transfer json".into()),
        }
    }

    fn parse_object(&mut self) -> Result<BTreeMap<String, JsonVal>, String> {
        self.skip_ws();
        self.expect(b'{')?;
        let mut map = BTreeMap::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                break;
            }
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let val = self.parse_value(1)?;
            map.insert(key, val);
            self.skip_ws();
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else {
                self.expect(b'}')?;
                break;
            }
        }
        Ok(map)
    }
}
