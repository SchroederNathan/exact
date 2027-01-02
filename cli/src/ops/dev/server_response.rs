//! Response bodies for the local preview, including partial files and live reload.
use super::*;
use std::io::{Seek, SeekFrom};

// Ignore malformed and multipart ranges. An empty span is unsatisfiable.
fn byte_range(value: &str, size: u64) -> Option<std::ops::Range<u64>> {
    let (unit, bounds) = value.split_once('=')?;
    let (first, last) = bounds.split_once('-')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    // A decimal beyond u64 is past the end of any file.
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<u64>().unwrap_or(u64::MAX))
    };
    Some(match (first, last) {
        ("", "") => return None,
        ("", suffix) => size.saturating_sub(number(suffix)?)..size,
        (start, "") => number(start)?..size,
        (start, end) => number(start)?..size.min(number(end)?.saturating_add(1)),
    })
}

impl Request {
    pub(super) fn send(
        &self,
        stream: &mut Response<impl Write>,
        (revision, policy): (&str, Option<&str>),
        status: u16,
        kind: &str,
        mut body: impl Read + Seek,
        size: u64,
    ) -> io::Result<()> {
        if kind == HTML {
            let script = reload_script(revision);
            let mut headers = String::new();
            if let Some(policy) = policy {
                let body = script
                    .strip_prefix("<script>")
                    .unwrap()
                    .strip_suffix("</script>")
                    .unwrap();
                let hash = exact_static_web::chunk_api::inline_digest(body.as_bytes());
                let policy =
                    policy.replacen("script-src ", &format!("script-src 'sha256-{hash}' "), 1);
                if policy.contains(['\r', '\n']) {
                    return Err(io::Error::other("Invalid document policy"));
                }
                headers = format!("Content-Security-Policy: {policy}\r\n");
            }
            write_headers(stream, status, kind, size + script.len() as u64, &headers)?;
            if !self.head {
                inject_reload(stream, body, size, &script)?;
            }
            return Ok(());
        }
        // Only language files survive a reload. Revalidate even when the editor
        // changed a different file, since a new build can change the keys in use.
        if status == 200
            && kind.starts_with("application/json")
            && self.target.starts_with("/exact-texts/")
            && self.range.is_none()
        {
            let mut words = Vec::new();
            body.take(size).read_to_end(&mut words)?;
            let tag = format!(r#""{}""#, exact_static_web::chunk_api::digest(&words));
            let same = self.if_none_match.as_ref().is_some_and(|header| {
                header
                    .split(',')
                    .map(str::trim)
                    .any(|s| s == "*" || s.trim_start_matches("W/") == tag)
            });
            let status_line = if same {
                "HTTP/1.1 304 Not Modified\r\n".to_owned()
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n",
                    words.len()
                )
            };
            let headers = format!(
                "{status_line}Cache-Control: private, no-cache\r\nETag: {tag}\r\nConnection: close\r\n\r\n"
            );
            stream.headers(if same { 0 } else { words.len() as u64 }, &headers)?;
            if !self.head && !same {
                stream.write_all(&words)?;
            }
            return Ok(());
        }
        let range = self
            .range
            .as_deref()
            .filter(|_| status == 200)
            .and_then(|v| byte_range(v, size));
        let accept = if status == 200 {
            "Accept-Ranges: bytes\r\n"
        } else {
            ""
        };
        let len = if let Some(span) = range {
            if span.is_empty() {
                let headers = format!("{accept}Content-Range: bytes */{size}\r\n");
                return write_headers(stream, 416, kind, 0, &headers);
            }
            let len = span.end - span.start;
            let headers = format!(
                "{accept}Content-Range: bytes {}-{}/{size}\r\n",
                span.start,
                span.end - 1
            );
            body.seek(SeekFrom::Start(span.start))?;
            write_headers(stream, 206, kind, len, &headers)?;
            len
        } else {
            write_headers(stream, status, kind, size, accept)?;
            size
        };
        if !self.head {
            io::copy(&mut body.take(len), stream)?;
        }
        Ok(())
    }
}

fn inject_reload(
    stream: &mut Response<impl Write>,
    mut body: impl Read,
    size: u64,
    script: &str,
) -> io::Result<()> {
    // Generated pages end in </body></html>. Only the final buffer needs editing.
    let mut tail = [0; 8192];
    let prefix = size.saturating_sub(tail.len() as u64);
    io::copy(&mut body.by_ref().take(prefix), stream)?;
    let tail = &mut tail[..(size - prefix) as usize];
    body.read_exact(tail)?;
    let tag = b"</body>";
    let at = tail
        .windows(tag.len())
        .rposition(|w| w == tag)
        .unwrap_or(tail.len());
    stream.write_all(&tail[..at])?;
    stream.write_all(script.as_bytes())?;
    stream.write_all(&tail[at..])
}

// A proxy can stop reading while its client is busy. Each successful write
// starts a fresh idle interval, even if it accepted only part of a buffer.
const WRITE_IDLE: Duration = Duration::from_secs(16);

pub(super) struct Response<W> {
    output: W,
    expected: u64,
    sent: u64,
}

impl<W: Write> Write for Response<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_with_clock(bytes, Instant::now)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

impl<W: Write> Response<W> {
    pub(super) fn new(output: W) -> Self {
        Self {
            output,
            expected: 0,
            sent: 0,
        }
    }

    fn write_with_clock(
        &mut self,
        bytes: &[u8],
        mut now: impl FnMut() -> Instant,
    ) -> io::Result<usize> {
        let start = now();
        loop {
            match self.output.write(bytes) {
                Ok(n) => {
                    self.sent += n as u64;
                    return Ok(n);
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                    ) =>
                {
                    if now().duration_since(start) >= WRITE_IDLE {
                        return Err(ErrorKind::TimedOut.into());
                    }
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn headers(&mut self, len: u64, headers: &str) -> io::Result<()> {
        self.expected = len;
        let result = self.write_all(headers.as_bytes());
        self.sent = 0;
        result
    }

    pub(super) fn failure(
        &self,
        target: &str,
        head: bool,
        result: io::Result<()>,
    ) -> Option<String> {
        let kind = match result {
            Err(error) => error.kind(),
            Ok(()) if !head && self.sent != self.expected => ErrorKind::UnexpectedEof,
            Ok(()) => return None,
        };
        let path = target.split(['?', '#']).next().unwrap_or_default();
        let path = if path.starts_with('/') && !path.starts_with("//") {
            path
        } else {
            "<request>"
        };
        Some(format!(
            "exact dev: incomplete response for {} ({kind:?}, {} of {} body bytes sent)",
            path.escape_debug(),
            self.sent,
            if head { 0 } else { self.expected }
        ))
    }
}

pub(super) fn write_text(
    stream: &mut Response<impl Write>,
    status: u16,
    body: &str,
    head: bool,
) -> io::Result<()> {
    write_headers(stream, status, TEXT, body.len() as u64, "")?;
    if !head {
        stream.write_all(body.as_bytes())?;
    }
    Ok(())
}

pub(super) fn write_headers(
    stream: &mut Response<impl Write>,
    status: u16,
    kind: &str,
    len: u64,
    extra: &str,
) -> io::Result<()> {
    let reason = reason_phrase(status);
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n"
    );
    stream.headers(len, &header)
}

#[test]
fn a_short_region_is_an_incomplete_response() {
    let mut stream = Response::new(Vec::new());
    let request = Request {
        host: "localhost".into(),
        target: "/regions/file.js?key=private".into(),
        head: false,
        range: None,
        if_none_match: None,
    };
    let result = request.send(
        &mut stream,
        ("", None),
        200,
        JAVASCRIPT,
        Cursor::new(b"abc"),
        8,
    );
    assert_eq!(
        stream.failure(&request.target, false, result).unwrap(),
        "exact dev: incomplete response for /regions/file.js (UnexpectedEof, 3 of 8 body bytes sent)"
    );
}

#[cfg(test)]
struct Peer(std::vec::IntoIter<io::Result<usize>>);
#[cfg(test)]
impl Write for Peer {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        self.0
            .next()
            .expect("unexpected write after the last result")
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn short_writes_resume_after_timeouts_and_count_only_accepted_bytes() {
    let mut stream = Response::new(Peer(
        vec![
            Ok(2),
            Err(ErrorKind::WouldBlock.into()),
            Err(ErrorKind::TimedOut.into()),
            Ok(1),
            Err(ErrorKind::BrokenPipe.into()),
        ]
        .into_iter(),
    ));
    stream.expected = 6;
    let result = stream.write_all(b"abcdef");
    assert_eq!(
        stream
            .failure("https://private/path", false, result)
            .unwrap(),
        "exact dev: incomplete response for <request> (BrokenPipe, 3 of 6 body bytes sent)"
    );
}

#[test]
fn a_partial_write_restarts_the_sixteen_second_idle_limit() {
    let mut stream = Response::new(Peer(
        vec![
            Err(ErrorKind::WouldBlock.into()),
            Ok(1),
            Err(ErrorKind::TimedOut.into()),
            Err(ErrorKind::Interrupted.into()),
        ]
        .into_iter(),
    ));
    let start = Instant::now();
    // The peer accepts one byte at 15 s, then stalls for another 16 s.
    let mut seconds = [0, 15, 15, 30, 31].into_iter();
    let mut now = || start + Duration::from_secs(seconds.next().unwrap());
    assert_eq!(stream.write_with_clock(b"ab", &mut now).unwrap(), 1);
    let err = stream.write_with_clock(b"b", now).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TimedOut);
    assert_eq!(stream.output.0.len(), 0);
}
