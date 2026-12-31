use super::*;
use std::net::{Ipv4Addr, TcpListener};

fn accept_ws_server_handshake(stream: &mut TcpStream) -> (String, Vec<(String, String)>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0);
        buf.extend_from_slice(&tmp[..n]);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut key = String::new();
    let mut proto = None;
    let mut headers = Vec::new();
    for (i, line) in text.split("\r\n").enumerate() {
        if i == 0 || line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim().to_owned();
            if k.eq_ignore_ascii_case("sec-websocket-key") {
                key = v.clone();
            } else if k.eq_ignore_ascii_case("sec-websocket-protocol") {
                proto = v.split(',').next().map(|s| s.trim().to_owned());
            }
            headers.push((k.trim().to_owned(), v));
        }
    }
    let accept = rfc6455::accept_key(&key);
    let mut resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n"
    );
    if let Some(p) = &proto {
        resp.push_str(&format!("Sec-WebSocket-Protocol: {p}\r\n"));
    }
    resp.push_str("\r\n");
    stream.write_all(resp.as_bytes()).unwrap();
    (proto.unwrap_or_default(), headers)
}

fn read_client_frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).unwrap();
    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    assert!(masked, "client frames must be masked");
    let len_code = head[1] & 0x7F;
    let len: usize = if len_code < 126 {
        len_code as usize
    } else if len_code == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext).unwrap();
        u16::from_be_bytes(ext) as usize
    } else {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext).unwrap();
        u64::from_be_bytes(ext) as usize
    };
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).unwrap();
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).unwrap();
    for (i, b) in payload.iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
    (opcode, payload)
}

fn write_server_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) {
    let mut frame = Vec::with_capacity(payload.len() + 10);
    frame.push(0x80 | opcode);
    if payload.len() < 126 {
        frame.push(payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        frame.push(126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    frame.extend_from_slice(payload);
    stream.write_all(&frame).unwrap();
}

#[test]
fn desktop_ws_pool_verifies_headers_protocol_frames_backpressure_and_100_sockets() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_s = stop.clone();
    let server = thread::spawn(move || {
        let mut handles = Vec::new();
        while !stop_s.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    let stop_c = stop_s.clone();
                    handles.push(thread::spawn(move || {
                        let (_, headers) = accept_ws_server_handshake(&mut stream);
                        let is_multi = headers
                            .iter()
                            .any(|(k, v)| k.eq_ignore_ascii_case("x-mode") && v == "hold");
                        if is_multi {
                            write_server_frame(&mut stream, OP_TEXT, b"held");
                            while !stop_c.load(Ordering::Relaxed) {
                                let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
                                let mut b = [0u8; 1];
                                match stream.read(&mut b) {
                                    Ok(0) => break,
                                    Err(e)
                                        if matches!(
                                            e.kind(),
                                            ErrorKind::WouldBlock | ErrorKind::TimedOut
                                        ) => {}
                                    _ => break,
                                }
                            }
                            return;
                        }
                        assert!(headers
                            .iter()
                            .any(|(k, v)| k.eq_ignore_ascii_case("x-auth") && v == "tok-42"));
                        loop {
                            let (op, payload) = read_client_frame(&mut stream);
                            match op {
                                OP_TEXT => {
                                    write_server_frame(&mut stream, OP_TEXT, &payload);
                                    write_server_frame(&mut stream, OP_BINARY, b"extra");
                                }
                                OP_PING => write_server_frame(&mut stream, OP_PONG, &payload),
                                OP_CLOSE => {
                                    write_server_frame(&mut stream, OP_CLOSE, &payload);
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
        for h in handles {
            let _ = h.join();
        }
    });

    let client = open_ws_client().unwrap();

    let (tx, rx) = mpsc::channel();
    client.connect(
        1,
        SocketOpenRequest {
            url: format!("ws://127.0.0.1:{port}/chat"),
            origin: exact_service_http::Origin::new("ws", "127.0.0.1", port),
            headers: vec![("X-Auth".into(), "tok-42".into())],
            protocols: vec!["chat.v2".into(), "chat.v1".into()],
        },
        Arc::new(move |ev| {
            let _ = tx.send(ev);
        }),
    );
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Opened(o) => assert_eq!(o.protocol, "chat.v2"),
        other => panic!("expected Opened, got {other:?}"),
    }

    client.send(
        1,
        10,
        WsFrame {
            kind: WsMessageKind::Text,
            payload: b"hello".to_vec(),
        },
    );
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Sent {
            seq: 10, ok: true, ..
        } => {}
        other => panic!("expected Sent(10), got {other:?}"),
    }

    assert!(rx.recv_timeout(Duration::from_millis(120)).is_err());

    client.read(1, 1);
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Message(f) => {
            assert_eq!(f.kind, WsMessageKind::Text);
            assert_eq!(f.payload, b"hello");
        }
        other => panic!("expected Text, got {other:?}"),
    }
    assert!(rx.recv_timeout(Duration::from_millis(120)).is_err());

    client.read(1, 1);
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Message(f) => {
            assert_eq!(f.kind, WsMessageKind::Binary);
            assert_eq!(f.payload, b"extra");
        }
        other => panic!("expected Binary, got {other:?}"),
    }

    client.read(1, 1);
    client.send(
        1,
        11,
        WsFrame {
            kind: WsMessageKind::Ping,
            payload: b"ping!".to_vec(),
        },
    );
    let mut saw_sent = false;
    let mut saw_pong = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !(saw_sent && saw_pong) {
        assert!(Instant::now() < deadline);
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            WsEvent::Sent {
                seq: 11, ok: true, ..
            } => saw_sent = true,
            WsEvent::Message(f) if f.kind == WsMessageKind::Pong => {
                assert_eq!(f.payload, b"ping!");
                saw_pong = true;
            }
            other => panic!("unexpected during ping: {other:?}"),
        }
    }

    client.close(1, 4002, "bye".into());
    match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
        WsEvent::Closed {
            code: 4002,
            reason,
            clean: true,
        } => assert_eq!(reason, "bye"),
        other => panic!("expected Closed(4002), got {other:?}"),
    }

    let (mtx, mrx) = mpsc::channel();
    for id in 100..200u64 {
        let mtx = mtx.clone();
        client.connect(
            id,
            SocketOpenRequest {
                url: format!("ws://127.0.0.1:{port}/hold/{id}"),
                origin: exact_service_http::Origin::new("ws", "127.0.0.1", port),
                headers: vec![("X-Mode".into(), "hold".into())],
                protocols: Vec::new(),
            },
            Arc::new(move |ev| {
                if matches!(ev, WsEvent::Opened(_)) {
                    let _ = mtx.send(id);
                }
            }),
        );
    }
    for _ in 0..100 {
        let _ = mrx.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    for id in 100..200u64 {
        client.drop_socket(id);
    }

    drop(client);
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}
