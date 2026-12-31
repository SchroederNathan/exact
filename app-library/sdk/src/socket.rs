//! Library-owned WebSockets under `net.websocket` grants (LLP 1279 step 5b).
//!
//! A socket belongs to the library opening rather than to the call that opened it, imposes no
//! fixed count limit, and pauses reading from the network when the reader is slower than the peer.

use crate::{abi, runtime, runtime::WsSocketState};
use std::cell::RefCell;
use std::fmt;
use std::future::{poll_fn, Future, IntoFuture};
use std::pin::Pin;
use std::rc::Rc;
use std::task::Poll;

pub use crate::http::ErrorKind;

/// Why a WebSocket operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub(crate) kind: ErrorKind,
    pub(crate) code: &'static str,
    pub(crate) status: Option<u16>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) message: String,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        let code = match kind {
            ErrorKind::Timeout => "E_TIMEOUT",
            ErrorKind::RefusedByGrant => "E_DENIED",
            ErrorKind::Cancelled => "E_CANCELLED",
            ErrorKind::InvalidInput => "E_INVALID",
            ErrorKind::Protocol => "E_PROTOCOL",
            _ => "E_SOCKET",
        };
        Self {
            kind,
            code,
            status: None,
            headers: Vec::new(),
            message: message.into(),
        }
    }

    pub(crate) fn from_wire(
        kind_code: u8,
        message: String,
        status: Option<u16>,
        headers: Vec<(String, String)>,
    ) -> Self {
        let kind = if status.is_some() {
            ErrorKind::HttpStatus
        } else {
            ErrorKind::from_wire(kind_code)
        };
        let mut err = Self::new(kind, message);
        err.status = status;
        err.headers = headers;
        err
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    /// HTTP status code when the server refused the WebSocket upgrade handshake (e.g. 401 or 503).
    pub fn status(&self) -> Option<u16> {
        self.status
    }

    /// HTTP response headers returned when the server refused the WebSocket upgrade handshake.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// Case-insensitive lookup of the first refused-handshake header matching `name`.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// A WebSocket message or control frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
}

/// Closing status reported when a WebSocket closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseInfo {
    pub code: u16,
    pub reason: String,
    pub clean: bool,
}

/// Builder for opening an outbound WebSocket (`socket::connect(url).await?`).
pub struct Connect {
    url: String,
    headers: Vec<(String, String)>,
    protocols: Vec<String>,
}

/// Starts building a WebSocket connection to `url` (`ws://` or `wss://`).
///
/// Implements [`IntoFuture`], so `socket::connect(url).await?` and
/// `socket::connect(url).header(...).protocol(...).await?` both work directly.
pub fn connect(url: impl Into<String>) -> Connect {
    Connect {
        url: url.into(),
        headers: Vec::new(),
        protocols: Vec::new(),
    }
}

impl Connect {
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn bearer(self, token: impl AsRef<str>) -> Self {
        self.header("Authorization", format!("Bearer {}", token.as_ref()))
    }

    pub fn protocol(mut self, protocol: impl Into<String>) -> Self {
        self.protocols.push(protocol.into());
        self
    }

    pub fn protocols<I, S>(mut self, protocols: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.protocols.extend(protocols.into_iter().map(Into::into));
        self
    }
}

impl IntoFuture for Connect {
    type Output = Result<Socket, Error>;
    type IntoFuture = Pin<Box<dyn Future<Output = Self::Output>>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            let (socket_id, state) =
                runtime::current(|rt| rt.ws_connect(self.url, self.headers, self.protocols));
            struct CloseGuard(Option<(u64, Rc<RefCell<WsSocketState>>)>);
            impl Drop for CloseGuard {
                fn drop(&mut self) {
                    if let Some((id, st)) = self.0.take() {
                        runtime::try_current(|rt| rt.ws_send_close(id, &st, 1000, String::new()));
                    }
                }
            }
            let mut guard = CloseGuard(Some((socket_id, state.clone())));
            let opened = poll_fn(|cx| {
                let mut st = state.borrow_mut();
                if let Some(res) = st.opened.take() {
                    Poll::Ready(res)
                } else {
                    st.open_waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            })
            .await?;
            guard.0 = None;
            Ok(Socket {
                inner: Rc::new(SocketInner {
                    id: socket_id,
                    protocol: opened.0,
                    headers: opened.1,
                    state,
                }),
            })
        })
    }
}

struct SocketInner {
    id: u64,
    protocol: String,
    headers: Vec<(String, String)>,
    state: Rc<RefCell<WsSocketState>>,
}

impl Drop for SocketInner {
    fn drop(&mut self) {
        runtime::try_current(|rt| rt.ws_send_close(self.id, &self.state, 1000, String::new()));
    }
}

/// An open WebSocket owned by the library opening. Can be stored in app state and outlive the
/// call that opened it; dropping the last handle closes the socket cleanly.
pub struct Socket {
    inner: Rc<SocketInner>,
}

/// Sending half returned by [`Socket::split`].
#[derive(Clone)]
pub struct SocketSender {
    inner: Rc<SocketInner>,
}

/// Receiving half returned by [`Socket::split`].
pub struct SocketReceiver {
    inner: Rc<SocketInner>,
}

impl Socket {
    /// Negotiated subprotocol chosen by the server, or empty if none.
    pub fn protocol(&self) -> &str {
        &self.inner.protocol
    }

    /// Handshake response headers reported by the host transport.
    pub fn headers(&self) -> &[(String, String)] {
        &self.inner.headers
    }

    /// Case-insensitive lookup of the first handshake response header matching `name`.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.inner
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Splits this socket into independent send and receive halves for concurrent full-duplex use.
    pub fn split(self) -> (SocketSender, SocketReceiver) {
        let sender = SocketSender {
            inner: self.inner.clone(),
        };
        let receiver = SocketReceiver { inner: self.inner };
        (sender, receiver)
    }

    pub async fn send_text(&self, text: impl Into<String>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::TEXT, text.into().into_bytes()).await
    }

    pub async fn send_binary(&self, bytes: impl Into<Vec<u8>>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::BINARY, bytes.into()).await
    }

    pub async fn send(&self, message: Message) -> Result<(), Error> {
        match message {
            Message::Text(text) => self.send_text(text).await,
            Message::Binary(bytes) => self.send_binary(bytes).await,
            Message::Ping(bytes) => self.ping(bytes).await,
            Message::Pong(bytes) => send_inner(&self.inner, abi::ws_kind::PONG, bytes).await,
        }
    }

    pub async fn ping(&self, payload: impl Into<Vec<u8>>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::PING, payload.into()).await
    }

    /// Waits until all queued outbound frames have been accepted by the transport.
    pub async fn flush(&self) -> Result<(), Error> {
        runtime::Runtime::ws_flush(&self.inner.state).await
    }

    /// Receives the next message, returning `Ok(None)` once closed. Pulls messages on demand so
    /// a slow reader holds the sender back without unbounded buffering.
    pub async fn recv(&self) -> Result<Option<Message>, Error> {
        recv_inner(&self.inner).await
    }

    /// Returns close status details once the socket has closed.
    pub fn close_info(&self) -> Option<CloseInfo> {
        self.inner.state.borrow().closed.clone()
    }

    /// Flushes queued sends, sends an RFC 6455 close frame (`1000` or `3000..=4999`), and awaits
    /// the closing handshake.
    pub async fn close(&self, code: u16, reason: impl Into<String>) -> Result<CloseInfo, Error> {
        close_inner(&self.inner, code, reason.into()).await
    }
}

impl SocketSender {
    pub fn protocol(&self) -> &str {
        &self.inner.protocol
    }

    pub async fn send_text(&self, text: impl Into<String>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::TEXT, text.into().into_bytes()).await
    }

    pub async fn send_binary(&self, bytes: impl Into<Vec<u8>>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::BINARY, bytes.into()).await
    }

    pub async fn send(&self, message: Message) -> Result<(), Error> {
        match message {
            Message::Text(text) => self.send_text(text).await,
            Message::Binary(bytes) => self.send_binary(bytes).await,
            Message::Ping(bytes) => self.ping(bytes).await,
            Message::Pong(bytes) => send_inner(&self.inner, abi::ws_kind::PONG, bytes).await,
        }
    }

    pub async fn ping(&self, payload: impl Into<Vec<u8>>) -> Result<(), Error> {
        send_inner(&self.inner, abi::ws_kind::PING, payload.into()).await
    }

    pub async fn flush(&self) -> Result<(), Error> {
        runtime::Runtime::ws_flush(&self.inner.state).await
    }

    pub async fn close(&self, code: u16, reason: impl Into<String>) -> Result<CloseInfo, Error> {
        close_inner(&self.inner, code, reason.into()).await
    }
}

impl SocketReceiver {
    pub fn protocol(&self) -> &str {
        &self.inner.protocol
    }

    pub async fn recv(&self) -> Result<Option<Message>, Error> {
        recv_inner(&self.inner).await
    }

    pub fn close_info(&self) -> Option<CloseInfo> {
        self.inner.state.borrow().closed.clone()
    }
}

async fn send_inner(inner: &SocketInner, kind: u8, payload: Vec<u8>) -> Result<(), Error> {
    runtime::Runtime::ws_send(inner.id, &inner.state, kind, payload).await
}

async fn recv_inner(inner: &SocketInner) -> Result<Option<Message>, Error> {
    poll_fn(|cx| runtime::current(|rt| rt.poll_ws_recv(inner.id, &inner.state, cx))).await
}

async fn close_inner(inner: &SocketInner, code: u16, reason: String) -> Result<CloseInfo, Error> {
    let _ = runtime::Runtime::ws_flush(&inner.state).await;
    runtime::current(|rt| rt.ws_send_close(inner.id, &inner.state, code, reason));
    poll_fn(|cx| {
        let mut st = inner.state.borrow_mut();
        if let Some(info) = st.closed.clone() {
            Poll::Ready(Ok(info))
        } else if let Some(err) = st.failed.clone() {
            Poll::Ready(Err(err))
        } else {
            if !st.close_waiters.iter().any(|w| w.will_wake(cx.waker())) {
                st.close_waiters.push(cx.waker().clone());
            }
            Poll::Pending
        }
    })
    .await
}
