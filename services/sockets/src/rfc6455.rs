//! Pure-Rust RFC 6455 client WebSocket handshake and incremental frame codec (zero extra crates).
//!
//! Used directly by native hosts whose TLS/socket layer does not include a pull-based WebSocket
//! framer (such as Linux GIO `GSocketClient`), and verified against RFC 6455 test vectors.

use crate::{WsErrorKind, WsFailure, WsOpened};
use url::Url;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HANDSHAKE_BYTES: usize = 64 * 1024;

pub const OP_CONTINUATION: u8 = 0x0;
pub const OP_TEXT: u8 = 0x1;
pub const OP_BINARY: u8 = 0x2;
pub const OP_CLOSE: u8 = 0x8;
pub const OP_PING: u8 = 0x9;
pub const OP_PONG: u8 = 0xA;

/// Compute RFC 3174 SHA-1 digest (used solely for the RFC 6455 §1.3 `Sec-WebSocket-Accept` header).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in [h0, h1, h2, h3, h4].into_iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Standard RFC 4648 Base64 encoding with `=` padding.
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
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

/// Compute `Sec-WebSocket-Accept` from a client `Sec-WebSocket-Key` (RFC 6455 §1.3).
pub fn accept_key(client_key: &str) -> String {
    let mut combined = Vec::with_capacity(client_key.len() + WS_GUID.len());
    combined.extend_from_slice(client_key.as_bytes());
    combined.extend_from_slice(WS_GUID.as_bytes());
    base64_encode(&sha1(&combined))
}

/// Encode 16 random bytes into a `Sec-WebSocket-Key` header value.
pub fn generate_key(entropy: [u8; 16]) -> String {
    base64_encode(&entropy)
}

/// Build the HTTP/1.1 WebSocket opening handshake request bytes.
pub fn build_handshake_request(
    url: &str,
    client_key: &str,
    headers: &[(String, String)],
    protocols: &[String],
) -> Result<Vec<u8>, String> {
    if client_key.bytes().any(|b| b == b'\r' || b == b'\n') {
        return Err("invalid WebSocket key".into());
    }
    for p in protocols {
        if p.bytes().any(|b| b == b'\r' || b == b'\n') {
            return Err("invalid WebSocket subprotocol".into());
        }
    }
    for (name, value) in headers {
        if name.bytes().any(|b| b == b'\r' || b == b'\n' || b == b':')
            || value.bytes().any(|b| b == b'\r' || b == b'\n')
        {
            return Err(format!("invalid WebSocket header {name:?}"));
        }
    }
    let parsed = Url::parse(url).map_err(|e| format!("bad WebSocket URL: {e}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "WebSocket URL has no host".to_owned())?;
    let default_port = if parsed.scheme() == "wss" { 443 } else { 80 };
    let port = parsed.port().unwrap_or(default_port);
    let host_header = if port == default_port {
        host.to_owned()
    } else {
        format!("{host}:{port}")
    };
    let mut target = parsed.path().to_owned();
    if target.is_empty() {
        target.push('/');
    }
    if let Some(q) = parsed.query() {
        target.push('?');
        target.push_str(q);
    }

    let mut req = format!(
        "GET {target} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {client_key}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if !protocols.is_empty() {
        req.push_str("Sec-WebSocket-Protocol: ");
        req.push_str(&protocols.join(", "));
        req.push_str("\r\n");
    }
    for (name, value) in headers {
        req.push_str(name);
        req.push_str(": ");
        req.push_str(value);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    Ok(req.into_bytes())
}

/// Structured failure returned when parsing an HTTP/1.1 WebSocket upgrade response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HandshakeError {
    /// Server answered with a non-101 HTTP status (e.g. 401, 403, 503); carries status and headers.
    HttpRejected {
        status: u16,
        headers: Vec<(String, String)>,
        message: String,
    },
    /// Malformed HTTP/1.1 response or RFC 6455 upgrade validation error.
    Protocol(String),
}

impl HandshakeError {
    pub fn into_ws_failure(self) -> WsFailure {
        match self {
            Self::HttpRejected {
                status,
                headers,
                message,
            } => WsFailure::http_status(status, headers, message),
            Self::Protocol(message) => WsFailure::new(WsErrorKind::Protocol, message),
        }
    }
}

impl std::fmt::Display for HandshakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HttpRejected { message, .. } | Self::Protocol(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for HandshakeError {}

fn decode_http_field(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// Parse an HTTP/1.1 WebSocket upgrade response from the front of `buf`.
///
/// Returns `Ok(None)` when the header block (`\r\n\r\n`) is incomplete.
/// Returns `Ok(Some((consumed, opened)))` when valid 101 Switching Protocols is received.
pub fn parse_handshake_response(
    buf: &[u8],
    expected_key: &str,
    requested_protocols: &[String],
) -> Result<Option<(usize, WsOpened)>, HandshakeError> {
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n");
    let Some(header_end) = end else {
        if buf.len() > MAX_HANDSHAKE_BYTES {
            return Err(HandshakeError::Protocol(
                "WebSocket handshake response headers exceed 64 KiB".into(),
            ));
        }
        return Ok(None);
    };
    if header_end > MAX_HANDSHAKE_BYTES {
        return Err(HandshakeError::Protocol(
            "WebSocket handshake response headers exceed 64 KiB".into(),
        ));
    }
    let consumed = header_end + 4;
    let head_bytes = &buf[..header_end];
    let mut lines = head_bytes
        .split(|&b| b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let status_line_bytes = lines
        .next()
        .ok_or_else(|| HandshakeError::Protocol("empty WebSocket handshake response".into()))?;
    let status_line = decode_http_field(status_line_bytes);
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or("");
    let status_str = parts.next().unwrap_or("");
    if version != "HTTP/1.1" {
        return Err(HandshakeError::Protocol(format!(
            "invalid HTTP version in WebSocket handshake: {version}"
        )));
    }
    let status_code = status_str.parse::<u16>().map_err(|_| {
        HandshakeError::Protocol(format!(
            "invalid HTTP status in WebSocket handshake: {status_str}"
        ))
    })?;

    let mut headers = Vec::new();
    let mut has_upgrade = false;
    let mut has_connection = false;
    let mut got_accept: Option<String> = None;
    let mut got_protocol: Option<String> = None;
    let mut got_extensions = false;

    for line_bytes in lines {
        if line_bytes.is_empty() {
            continue;
        }
        let Some(colon) = line_bytes.iter().position(|&b| b == b':') else {
            return Err(HandshakeError::Protocol(
                "malformed header in WebSocket handshake response".into(),
            ));
        };
        let name = decode_http_field(&line_bytes[..colon]);
        let name = name.trim();
        let value = decode_http_field(&line_bytes[colon + 1..]);
        let value = value.trim();
        if name.eq_ignore_ascii_case("upgrade")
            && value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("websocket"))
        {
            has_upgrade = true;
        } else if name.eq_ignore_ascii_case("connection")
            && value
                .split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("upgrade"))
        {
            has_connection = true;
        } else if name.eq_ignore_ascii_case("sec-websocket-accept") {
            if got_accept.is_some() {
                return Err(HandshakeError::Protocol(
                    "duplicate Sec-WebSocket-Accept header in WebSocket handshake".into(),
                ));
            }
            got_accept = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("sec-websocket-protocol") {
            if got_protocol.is_some() {
                return Err(HandshakeError::Protocol(
                    "duplicate Sec-WebSocket-Protocol header in WebSocket handshake".into(),
                ));
            }
            got_protocol = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("sec-websocket-extensions") && !value.is_empty() {
            got_extensions = true;
        }
        headers.push((name.to_owned(), value.to_owned()));
    }

    if status_code != 101 {
        return Err(HandshakeError::HttpRejected {
            status: status_code,
            headers,
            message: format!("WebSocket handshake rejected with HTTP {status_code}"),
        });
    }
    if !has_upgrade || !has_connection {
        return Err(HandshakeError::Protocol(
            "WebSocket handshake missing Upgrade/Connection headers".into(),
        ));
    }
    if got_extensions {
        return Err(HandshakeError::Protocol(
            "server negotiated unrequested WebSocket extensions".into(),
        ));
    }
    let expected_accept = accept_key(expected_key);
    if got_accept.as_deref() != Some(expected_accept.as_str()) {
        return Err(HandshakeError::Protocol(
            "WebSocket handshake Sec-WebSocket-Accept mismatch".into(),
        ));
    }
    let protocol = match got_protocol {
        Some(proto) => {
            if !requested_protocols.iter().any(|p| p == &proto) {
                return Err(HandshakeError::Protocol(format!(
                    "server selected unrequested WebSocket subprotocol `{proto}`"
                )));
            }
            proto
        }
        None => String::new(),
    };
    Ok(Some((consumed, WsOpened { protocol, headers })))
}

/// Encode a single masked client-to-server RFC 6455 frame (`FIN = 1`, `MASK = 1`).
///
/// Control frames (`OP_CLOSE`, `OP_PING`, `OP_PONG`) must be at most 125 bytes per RFC 6455 §5.5.
pub fn encode_client_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let is_control = (opcode & 0x08) != 0;
    let payload = if is_control && payload.len() > 125 {
        &payload[..125]
    } else {
        payload
    };
    let len = payload.len();
    let header_len = if len <= 125 {
        6
    } else if len <= 65535 {
        8
    } else {
        14
    };
    let mut out = Vec::with_capacity(header_len + len);
    out.push(0x80 | (opcode & 0x0F));
    if len <= 125 {
        out.push(0x80 | (len as u8));
    } else if len <= 65535 {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask);
    for (i, &byte) in payload.iter().enumerate() {
        out.push(byte ^ mask[i & 3]);
    }
    out
}

/// Encode an RFC 6455 close frame payload (`code: u16 BE` + UTF-8 reason).
pub fn encode_close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + reason.len());
    out.extend_from_slice(&code.to_be_bytes());
    out.extend_from_slice(reason.as_bytes());
    out
}

/// Decode a peer's RFC 6455 close frame payload into `(code, reason)`.
pub fn decode_close_payload(payload: &[u8]) -> Result<(u16, String), (u16, String)> {
    if payload.is_empty() {
        return Ok((1005, String::new()));
    }
    if payload.len() == 1 {
        return Err((1002, "invalid 1-byte close frame payload".into()));
    }
    let code = u16::from_be_bytes([payload[0], payload[1]]);
    let valid_code = matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999);
    if !valid_code {
        return Err((1002, format!("invalid close status code {code}")));
    }
    let reason = std::str::from_utf8(&payload[2..])
        .map_err(|_| (1007, "close frame reason is not valid UTF-8".to_owned()))?;
    Ok((code, reason.to_owned()))
}

/// A decoded complete RFC 6455 message or control frame from a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodedFrame {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close { code: u16, reason: String },
}

/// Incremental server-to-client RFC 6455 frame parser and fragment reassembler.
#[derive(Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    pos: usize,
    frag_opcode: Option<u8>,
    frag_bytes: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            if self.buf.capacity() > 256 * 1024 {
                self.buf.shrink_to(64 * 1024);
            }
            self.pos = 0;
        } else if self.pos >= 64 * 1024 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    pub fn pending_bytes(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    /// Parse and return the next complete message or control frame, or `Ok(None)` if more bytes
    /// are needed. Returns `Err((close_code, reason))` on RFC 6455 protocol or UTF-8 violations.
    pub fn next_event(&mut self) -> Result<Option<DecodedFrame>, (u16, String)> {
        loop {
            let slice = &self.buf[self.pos..];
            if slice.len() < 2 {
                if self.pos > 0 && self.pos == self.buf.len() {
                    self.buf.clear();
                    if self.buf.capacity() > 256 * 1024 {
                        self.buf.shrink_to(64 * 1024);
                    }
                    self.pos = 0;
                }
                return Ok(None);
            }
            let b0 = slice[0];
            let b1 = slice[1];
            let fin = (b0 & 0x80) != 0;
            let rsv = b0 & 0x70;
            let opcode = b0 & 0x0F;
            let masked = (b1 & 0x80) != 0;
            if rsv != 0 {
                return Err((1002, "unexpected RSV bits set on WebSocket frame".into()));
            }
            if masked {
                return Err((1002, "server sent a masked WebSocket frame".into()));
            }
            let is_control = (opcode & 0x08) != 0;
            let len7 = (b1 & 0x7F) as usize;
            let (header_len, payload_len) = match len7 {
                0..=125 => (2usize, len7),
                126 => {
                    if slice.len() < 4 {
                        return Ok(None);
                    }
                    (4, u16::from_be_bytes([slice[2], slice[3]]) as usize)
                }
                127 => {
                    if slice.len() < 10 {
                        return Ok(None);
                    }
                    let raw = u64::from_be_bytes([
                        slice[2], slice[3], slice[4], slice[5], slice[6], slice[7], slice[8],
                        slice[9],
                    ]);
                    if (raw & (1u64 << 63)) != 0 {
                        return Err((1002, "invalid 64-bit WebSocket payload length".into()));
                    }
                    let len = usize::try_from(raw)
                        .map_err(|_| (1009, "WebSocket frame length overflows usize".to_owned()))?;
                    (10, len)
                }
                _ => unreachable!(),
            };
            if is_control && (!fin || payload_len > 125) {
                return Err((1002, "invalid WebSocket control frame".into()));
            }
            let frame_total = header_len
                .checked_add(payload_len)
                .ok_or_else(|| (1009, "WebSocket frame length overflows usize".to_owned()))?;
            if slice.len() < frame_total {
                return Ok(None);
            }
            let payload = &slice[header_len..frame_total];

            match opcode {
                OP_PING => {
                    let data = payload.to_vec();
                    self.pos += frame_total;
                    return Ok(Some(DecodedFrame::Ping(data)));
                }
                OP_PONG => {
                    let data = payload.to_vec();
                    self.pos += frame_total;
                    return Ok(Some(DecodedFrame::Pong(data)));
                }
                OP_CLOSE => {
                    let decoded = decode_close_payload(payload)?;
                    self.pos += frame_total;
                    return Ok(Some(DecodedFrame::Close {
                        code: decoded.0,
                        reason: decoded.1,
                    }));
                }
                OP_TEXT | OP_BINARY => {
                    if self.frag_opcode.is_some() {
                        return Err((
                            1002,
                            "unexpected data frame inside fragmented message".into(),
                        ));
                    }
                    if fin {
                        let data = payload.to_vec();
                        self.pos += frame_total;
                        if opcode == OP_TEXT {
                            let text = String::from_utf8(data).map_err(|_| {
                                (1007, "WebSocket text frame is not valid UTF-8".to_owned())
                            })?;
                            return Ok(Some(DecodedFrame::Text(text)));
                        }
                        return Ok(Some(DecodedFrame::Binary(data)));
                    }
                    self.frag_opcode = Some(opcode);
                    self.frag_bytes.clear();
                    self.frag_bytes.extend_from_slice(payload);
                    self.pos += frame_total;
                }
                OP_CONTINUATION => {
                    let Some(start_op) = self.frag_opcode else {
                        return Err((1002, "unexpected continuation frame".into()));
                    };
                    self.frag_bytes.extend_from_slice(payload);
                    self.pos += frame_total;
                    if fin {
                        self.frag_opcode = None;
                        let data = std::mem::take(&mut self.frag_bytes);
                        if start_op == OP_TEXT {
                            let text = String::from_utf8(data).map_err(|_| {
                                (1007, "WebSocket text message is not valid UTF-8".to_owned())
                            })?;
                            return Ok(Some(DecodedFrame::Text(text)));
                        }
                        return Ok(Some(DecodedFrame::Binary(data)));
                    }
                }
                _ => {
                    return Err((1002, format!("unsupported WebSocket opcode {opcode:#x}")));
                }
            }
        }
    }
}
