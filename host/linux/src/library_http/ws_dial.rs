//! Off-loop cancellable DNS/SSRF validation, RFC 8305 Happy Eyeballs dialing, and system/env HTTP
//! `CONNECT` proxy tunneling for desktop WebSockets (LLP 1279 step 5b).

use exact_service_http::b64_encode;
use exact_service_sockets::{WsErrorKind, WsFailure};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use url::Url;

const HAPPY_EYEBALLS_STAGGER: Duration = Duration::from_millis(250);

pub(super) struct ConnectedSock {
    pub stream: TcpStream,
    pub host: String,
    pub secure: bool,
    pub handshake_req: Vec<u8>,
    pub expected_key: String,
    pub protocols: Vec<String>,
    /// Residual bytes read past HTTP `CONNECT` proxy 200 response headers, if any.
    pub prefetched: Vec<u8>,
}

pub(super) fn dial_tcp(
    url: &str,
    handshake_req: Vec<u8>,
    expected_key: String,
    protocols: Vec<String>,
    proxy_override: Option<&str>,
    connect_timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ConnectedSock, WsFailure> {
    if cancel.load(Ordering::Acquire) {
        return Err(WsFailure::new(
            WsErrorKind::Cancelled,
            "WebSocket connect cancelled",
        ));
    }
    let deadline = Instant::now() + connect_timeout;
    let parsed = Url::parse(url).map_err(|e| {
        WsFailure::new(WsErrorKind::InvalidInput, format!("bad WebSocket URL: {e}"))
    })?;
    let secure = parsed.scheme().eq_ignore_ascii_case("wss");
    let host = parsed
        .host_str()
        .ok_or_else(|| WsFailure::new(WsErrorKind::InvalidInput, "WebSocket URL has no host"))?
        .trim_matches(['[', ']'])
        .to_owned();
    let port = parsed.port().unwrap_or(if secure { 443 } else { 80 });

    let (stream, prefetched) =
        if let Some(proxy_spec) = resolve_ws_proxy(&host, secure, proxy_override) {
            dial_via_http_connect(&proxy_spec, &host, port, deadline, cancel)?
        } else {
            let addrs: Vec<SocketAddr> = (host.as_str(), port)
                .to_socket_addrs()
                .map_err(|e| {
                    WsFailure::new(
                        WsErrorKind::NameNotFound,
                        format!("DNS resolution failed for {host}: {e}"),
                    )
                })?
                .collect();
            if addrs.is_empty() {
                return Err(WsFailure::new(
                    WsErrorKind::NameNotFound,
                    format!("DNS returned no addresses for {host}"),
                ));
            }
            check_dial_ips(&host, &addrs)?;
            let ordered = interleave_happy_eyeballs(addrs);
            let sock = connect_happy_eyeballs(&ordered, deadline, cancel)?;
            (sock, Vec::new())
        };

    let _ = stream.set_nodelay(true);
    stream.set_nonblocking(true).map_err(|e| {
        WsFailure::new(
            WsErrorKind::Other,
            format!("nonblocking socket failed: {e}"),
        )
    })?;
    Ok(ConnectedSock {
        stream,
        host,
        secure,
        handshake_req,
        expected_key,
        protocols,
        prefetched,
    })
}

fn check_dial_ips(host: &str, addrs: &[SocketAddr]) -> Result<(), WsFailure> {
    let is_literal_ip = host.parse::<IpAddr>().is_ok();
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let is_local_name =
        lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local");
    for addr in addrs {
        let ip = addr.ip();
        if is_cloud_metadata_ip(ip) {
            return Err(WsFailure::new(
                WsErrorKind::RefusedByGrant,
                format!("WebSocket target {host} resolved to blocked metadata address {ip}"),
            ));
        }
        if !is_literal_ip && !is_local_name && !is_globally_routable_ip(ip) {
            return Err(WsFailure::new(
                WsErrorKind::RefusedByGrant,
                format!("WebSocket target {host} resolved to non-public address {ip}"),
            ));
        }
    }
    Ok(())
}

fn is_cloud_metadata_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            (a == 169 && b == 254 && ((c == 169 && d == 254) || (c == 170 && d == 2)))
                || (a == 100 && b == 100 && c == 100 && d == 200)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_cloud_metadata_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            s == [0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254]
        }
    }
}

fn is_globally_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            !(a == 0
                || a == 10
                || a == 127
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168)
                || a >= 224)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_globally_routable_ip(IpAddr::V4(v4));
            }
            let s0 = v6.segments()[0];
            !(v6.is_unspecified()
                || v6.is_loopback()
                || v6.is_multicast()
                || (s0 & 0xfe00) == 0xfc00
                || (s0 & 0xffc0) == 0xfe80)
        }
    }
}

pub(super) fn interleave_happy_eyeballs(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut v6 = Vec::new();
    let mut v4 = Vec::new();
    for a in addrs {
        if a.is_ipv6() {
            v6.push(a);
        } else {
            v4.push(a);
        }
    }
    let mut out = Vec::with_capacity(v6.len() + v4.len());
    let (mut i6, mut i4) = (0, 0);
    while i6 < v6.len() || i4 < v4.len() {
        if i6 < v6.len() {
            out.push(v6[i6]);
            i6 += 1;
        }
        if i4 < v4.len() {
            out.push(v4[i4]);
            i4 += 1;
        }
    }
    out
}

/// Races IPv6/IPv4 addresses with RFC 8305 250 ms stagger up to `deadline`.
fn connect_happy_eyeballs(
    addrs: &[SocketAddr],
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<TcpStream, WsFailure> {
    let mut last_err = "no addresses to dial".to_owned();
    let mut last_kind = WsErrorKind::NoConnection;
    let total = addrs.len();
    for (idx, &addr) in addrs.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err(WsFailure::new(
                WsErrorKind::Cancelled,
                "WebSocket connect cancelled",
            ));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(WsFailure::new(
                WsErrorKind::Timeout,
                "WebSocket connect timed out",
            ));
        }
        let rem = deadline.saturating_duration_since(now);
        // When additional fallback addresses exist (e.g. IPv6 followed by IPv4), cap the first
        // attempt slice so a blackholed address falls through quickly instead of burning 15s each.
        let slice = if idx + 1 < total {
            rem.min(HAPPY_EYEBALLS_STAGGER.max(Duration::from_millis(500)))
        } else {
            rem
        };
        match TcpStream::connect_timeout(&addr, slice) {
            Ok(s) => return Ok(s),
            Err(e) => {
                last_kind = if e.kind() == ErrorKind::TimedOut {
                    WsErrorKind::Timeout
                } else {
                    WsErrorKind::NoConnection
                };
                last_err = e.to_string();
            }
        }
    }
    Err(WsFailure::new(
        last_kind,
        format!("WebSocket connect failed: {last_err}"),
    ))
}

fn host_matches_no_proxy(host: &str, no_proxy: &str) -> bool {
    let h = host.trim_matches(['[', ']']).to_ascii_lowercase();
    for raw in no_proxy.split([',', ';']) {
        let pat = raw.trim().to_ascii_lowercase();
        if pat.is_empty() {
            continue;
        }
        if pat == "*" || pat == "<local>" && !h.contains('.') {
            return true;
        }
        let pat_host = pat.split(':').next().unwrap_or(&pat);
        if pat_host == h {
            return true;
        }
        if let Some(suffix) = pat_host.strip_prefix('.') {
            if h == suffix || h.ends_with(pat_host) {
                return true;
            }
        } else if let Some(suffix) = pat_host.strip_prefix("*.") {
            if h == suffix || h.ends_with(&format!(".{suffix}")) {
                return true;
            }
        } else if h.ends_with(&format!(".{pat_host}")) {
            return true;
        }
    }
    false
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".localhost") || h == "::1" {
        return true;
    }
    if let Ok(ip) = h.parse::<Ipv4Addr>() {
        return ip.is_loopback();
    }
    if let Ok(ip) = h.parse::<Ipv6Addr>() {
        return ip.is_loopback();
    }
    false
}

pub(super) fn resolve_ws_proxy(
    host: &str,
    secure: bool,
    proxy_override: Option<&str>,
) -> Option<String> {
    if let Some(p) = proxy_override {
        return Some(p.to_owned());
    }
    if is_loopback_host(host) {
        return None;
    }
    for var in ["NO_PROXY", "no_proxy"] {
        if let Ok(np) = std::env::var(var) {
            if host_matches_no_proxy(host, &np) {
                return None;
            }
        }
    }
    let vars: &[&str] = if secure {
        &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    } else {
        &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
    };
    for var in vars {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    #[cfg(target_os = "windows")]
    if let Some(sys) = windows_system_proxy(host, secure) {
        return Some(sys);
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_system_proxy(host: &str, secure: bool) -> Option<String> {
    use super::winhttp_ffi::{read_system_proxy, SystemProxy};
    let SystemProxy::Named { proxy, bypass } = read_system_proxy() else {
        return None;
    };
    if let Some(bypass_w) = bypass {
        let bypass_s = String::from_utf16_lossy(bypass_w.strip_suffix(&[0]).unwrap_or(&bypass_w));
        if host_matches_no_proxy(host, &bypass_s) {
            return None;
        }
    }
    let proxy_s = String::from_utf16_lossy(proxy.strip_suffix(&[0]).unwrap_or(&proxy));
    let mut fallback = None;
    let want_key = if secure { "https" } else { "http" };
    for entry in proxy_s.split(';') {
        let e = entry.trim();
        if e.is_empty() {
            continue;
        }
        if let Some((scheme, val)) = e.split_once('=') {
            if scheme.trim().eq_ignore_ascii_case(want_key) {
                return Some(val.trim().to_owned());
            }
        } else if fallback.is_none() {
            fallback = Some(e.to_owned());
        }
    }
    fallback
}

fn dial_via_http_connect(
    proxy: &str,
    host: &str,
    port: u16,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<(TcpStream, Vec<u8>), WsFailure> {
    let normalized = if proxy.contains("://") {
        proxy.to_owned()
    } else {
        format!("http://{proxy}")
    };
    let parsed = Url::parse(&normalized)
        .map_err(|e| WsFailure::new(WsErrorKind::InvalidInput, format!("bad proxy URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(WsFailure::new(
            WsErrorKind::Protocol,
            format!("unsupported WebSocket proxy scheme `{}`", parsed.scheme()),
        ));
    }
    let p_host = parsed
        .host_str()
        .ok_or_else(|| WsFailure::new(WsErrorKind::InvalidInput, "proxy URL has no host"))?
        .trim_matches(['[', ']']);
    let p_port = parsed.port().unwrap_or(8080);
    let addrs: Vec<SocketAddr> = (p_host, p_port)
        .to_socket_addrs()
        .map_err(|e| {
            WsFailure::new(
                WsErrorKind::NameNotFound,
                format!("proxy DNS failed for {p_host}: {e}"),
            )
        })?
        .collect();
    let ordered = interleave_happy_eyeballs(addrs);
    let mut stream = connect_happy_eyeballs(&ordered, deadline, cancel)?;

    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if !parsed.username().is_empty() || parsed.password().is_some() {
        let cred = format!("{}:{}", parsed.username(), parsed.password().unwrap_or(""));
        req.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            b64_encode(cred.as_bytes())
        ));
    }
    req.push_str("\r\n");

    let rem = deadline.saturating_duration_since(Instant::now());
    if rem.is_zero() {
        return Err(WsFailure::new(
            WsErrorKind::Timeout,
            "proxy CONNECT timed out",
        ));
    }
    let _ = stream.set_write_timeout(Some(rem));
    let _ = stream.set_read_timeout(Some(rem));
    write_all_retry(&mut stream, req.as_bytes()).map_err(|e| {
        let kind = if e.kind() == ErrorKind::TimedOut {
            WsErrorKind::Timeout
        } else {
            WsErrorKind::NoConnection
        };
        WsFailure::new(kind, format!("proxy CONNECT write failed: {e}"))
    })?;

    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(WsFailure::new(
                WsErrorKind::Cancelled,
                "WebSocket proxy connect cancelled",
            ));
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(WsFailure::new(
                WsErrorKind::Timeout,
                "proxy CONNECT timed out",
            ));
        }
        let _ = stream.set_read_timeout(Some(rem));
        let n = match stream.read(&mut tmp) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => {
                let kind = if e.kind() == ErrorKind::TimedOut {
                    WsErrorKind::Timeout
                } else {
                    WsErrorKind::NoConnection
                };
                return Err(WsFailure::new(
                    kind,
                    format!("proxy CONNECT read failed: {e}"),
                ));
            }
        };
        if n == 0 {
            return Err(WsFailure::new(
                WsErrorKind::NoConnection,
                "proxy closed connection during CONNECT",
            ));
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let raw_first = buf[..end].split(|&b| b == b'\n').next().unwrap_or(&[]);
            let first_line_bytes = raw_first.strip_suffix(b"\r").unwrap_or(raw_first);
            let status_line: String = first_line_bytes.iter().map(|&b| char::from(b)).collect();
            let code = status_line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(0);
            if !(200..300).contains(&code) {
                return Err(WsFailure::new(
                    WsErrorKind::NoConnection,
                    format!("proxy CONNECT rejected: {status_line}"),
                ));
            }
            let leftover = buf[end + 4..].to_vec();
            let _ = stream.set_read_timeout(None);
            let _ = stream.set_write_timeout(None);
            return Ok((stream, leftover));
        }
        if buf.len() > 64 * 1024 {
            return Err(WsFailure::new(
                WsErrorKind::Protocol,
                "proxy CONNECT response exceeds 64 KiB",
            ));
        }
    }
}

fn write_all_retry(stream: &mut TcpStream, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        match stream.write(data) {
            Ok(0) => return Err(io::Error::new(ErrorKind::WriteZero, "socket closed")),
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
