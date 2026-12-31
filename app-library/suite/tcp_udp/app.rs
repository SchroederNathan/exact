use exact_app::{life, Error};

#[derive(Default)]
struct NetApp;

exact_app::export!(NetApp: netOp);

impl NetApp {
    async fn net_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "tcp" => run_tcp().await,
            "udp" => run_udp().await,
            "life" => Ok(match life::state() {
                life::State::Foreground => "foreground".into(),
                life::State::Background => "background".into(),
            }),
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}

#[cfg(target_arch = "wasm32")]
async fn run_tcp() -> Result<String, Error> {
    Err(Error::code(
        "E_UNSUPPORTED",
        "A web page cannot open raw TCP or UDP sockets",
    ))
}

#[cfg(target_arch = "wasm32")]
async fn run_udp() -> Result<String, Error> {
    Err(Error::code(
        "E_UNSUPPORTED",
        "A web page cannot open raw TCP or UDP sockets",
    ))
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_tcp() -> Result<String, Error> {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    let (tx, mut rx) = exact_app::channel::<String>(4);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| Error::code("E_TCP", e.to_string()))?;
    let addr = listener
        .local_addr()
        .map_err(|e| Error::code("E_TCP", e.to_string()))?;

    let server_tx = tx.clone();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 64];
            if let Ok(n) = stream.read(&mut buf) {
                let mut reply = b"echo:".to_vec();
                reply.extend_from_slice(&buf[..n]);
                let _ = stream.write_all(&reply);
                let _ = server_tx.blocking_send(String::from_utf8_lossy(&reply).into_owned());
            }
        }
    });

    let client_reply = exact_app::blocking(move || -> Result<String, String> {
        let mut s = TcpStream::connect(addr).map_err(|e| e.to_string())?;
        s.write_all(b"hello-tcp").map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
    })
    .await?
    .map_err(|e| Error::code("E_TCP", e))?;

    let served = rx
        .recv()
        .await
        .ok_or_else(|| Error::code("E_TCP", "server channel closed"))?;
    if served != client_reply {
        return Err(Error::code("E_TCP", "server/client mismatch"));
    }
    Ok(client_reply)
}

#[cfg(not(target_arch = "wasm32"))]
async fn run_udp() -> Result<String, Error> {
    use std::net::{Ipv4Addr, UdpSocket};

    exact_app::blocking(|| -> Result<String, String> {
        let srv = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let srv_addr = srv.local_addr().map_err(|e| e.to_string())?;
        let cli = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        cli.send_to(b"hello-udp", srv_addr)
            .map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64];
        let (n, peer) = srv.recv_from(&mut buf).map_err(|e| e.to_string())?;
        let mut out = b"udp:".to_vec();
        out.extend_from_slice(&buf[..n]);
        srv.send_to(&out, peer).map_err(|e| e.to_string())?;
        let (rn, _) = cli.recv_from(&mut buf).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&buf[..rn]).into_owned())
    })
    .await?
    .map_err(|e| Error::code("E_UDP", e))
}
