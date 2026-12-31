use exact_grants::policy::{AppGrantPolicy, APP_PRINCIPAL};
use exact_grants::GrantSet;
use exact_service_authority::CapSecSession;
use exact_service_sockets::{
    admit_websocket, check_ws_resolved_ips,
    rfc6455::{
        accept_key, build_handshake_request, decode_close_payload, encode_client_frame,
        encode_close_payload, parse_handshake_response, DecodedFrame, FrameDecoder, OP_BINARY,
        OP_CLOSE, OP_CONTINUATION, OP_PING, OP_TEXT,
    },
    validate_close, SocketError,
};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

fn session_with(grants: &str) -> CapSecSession {
    let policy = AppGrantPolicy {
        app: GrantSet::parse(grants).unwrap(),
        ..AppGrantPolicy::empty()
    };
    CapSecSession::new(Arc::new(policy.resolve(&Default::default()).unwrap()))
}

fn server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(if fin { 0x80 } else { 0x00 } | (opcode & 0x0F));
    if payload.len() <= 125 {
        out.push(payload.len() as u8);
    } else if payload.len() <= 65535 {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

#[test]
fn rfc6455_accept_key_matches_spec_vector() {
    assert_eq!(
        accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

#[test]
fn handshake_request_and_response_validate_headers_and_subprotocol() {
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let req = build_handshake_request(
        "wss://chat.example:8443/live?room=1",
        key,
        &[("Authorization".into(), "Bearer tok".into())],
        &["chat.v2".into(), "chat.v1".into()],
    )
    .unwrap();
    let text = String::from_utf8(req).unwrap();
    assert!(text.starts_with("GET /live?room=1 HTTP/1.1\r\n"));
    assert!(text.contains("Host: chat.example:8443\r\n"));
    assert!(text.contains("Sec-WebSocket-Protocol: chat.v2, chat.v1\r\n"));
    assert!(text.contains("Authorization: Bearer tok\r\n"));

    let resp = b"HTTP/1.1 101 Switching Protocols\r\n\
        Upgrade: websocket\r\n\
        Connection: Upgrade\r\n\
        Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\
        Sec-WebSocket-Protocol: chat.v2\r\n\
        X-Server: test\r\n\r\nTRAILING";
    let (used, opened) = parse_handshake_response(resp, key, &["chat.v2".into(), "chat.v1".into()])
        .unwrap()
        .unwrap();
    assert_eq!(&resp[used..], b"TRAILING");
    assert_eq!(opened.protocol, "chat.v2");
    assert!(opened
        .headers
        .iter()
        .any(|(k, v)| k == "X-Server" && v == "test"));

    // Unrequested subprotocol is rejected.
    let err = parse_handshake_response(resp, key, &["chat.v1".into()]).unwrap_err();
    assert!(err.to_string().contains("unrequested"), "{err}");

    // Refused handshake preserves HTTP status and headers (401 vs 503).
    let resp_401 = b"HTTP/1.1 401 Unauthorized\r\n\
        WWW-Authenticate: Bearer realm=\"chat\"\r\n\
        X-Reason: expired\r\n\r\n";
    let err_401 = parse_handshake_response(resp_401, key, &[]).unwrap_err();
    match err_401 {
        exact_service_sockets::rfc6455::HandshakeError::HttpRejected {
            status, headers, ..
        } => {
            assert_eq!(status, 401);
            assert!(headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("www-authenticate") && v.contains("Bearer")));
        }
        other => panic!("expected HttpRejected 401, got {other:?}"),
    }
}

#[test]
fn frame_decoder_handles_fragments_interleaved_ping_large_binary_and_close() {
    let mut dec = FrameDecoder::new();
    let mut wire = Vec::new();
    wire.extend(server_frame(false, OP_TEXT, b"hel"));
    wire.extend(server_frame(true, OP_PING, b"hb"));
    wire.extend(server_frame(true, OP_CONTINUATION, b"lo"));
    let big = vec![0xAB; 70_000];
    wire.extend(server_frame(true, OP_BINARY, &big));
    wire.extend(server_frame(
        true,
        OP_CLOSE,
        &encode_close_payload(4001, "bye"),
    ));

    // Feed 7 bytes at a time to stress incremental boundary handling.
    let mut events = Vec::new();
    for chunk in wire.chunks(7) {
        dec.push(chunk);
        while let Some(ev) = dec.next_event().unwrap() {
            events.push(ev);
        }
    }
    assert_eq!(
        events,
        vec![
            DecodedFrame::Ping(b"hb".to_vec()),
            DecodedFrame::Text("hello".into()),
            DecodedFrame::Binary(big),
            DecodedFrame::Close {
                code: 4001,
                reason: "bye".into()
            },
        ]
    );

    // Client framing applies XOR mask cleanly.
    let masked = encode_client_frame(OP_TEXT, b"exact", [1, 2, 3, 4]);
    assert_eq!(masked[0], 0x81);
    assert_eq!(masked[1], 0x85);
    let unmasked: Vec<u8> = masked[6..]
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ masked[2 + (i & 3)])
        .collect();
    assert_eq!(unmasked, b"exact");

    // Invalid UTF-8 in close reason fails with 1007.
    let err = decode_close_payload(&[0x03, 0xE8, 0xFF]).unwrap_err();
    assert_eq!(err.0, 1007);
}

#[test]
fn websocket_admission_enforces_grants_headers_subprotocols_close_codes_and_ssrf() {
    let session =
        session_with("net.websocket wss://chat.example\nnet.websocket ws://127.0.0.1:9000");

    // Granted origin + custom headers + subprotocols pass.
    let admitted = admit_websocket(
        &session,
        APP_PRINCIPAL,
        "wss://chat.example/room",
        vec![("X-Token".into(), "abc".into())],
        vec!["proto.v1".into()],
    )
    .unwrap();
    assert_eq!(admitted.request.url, "wss://chat.example/room");

    // Ungranted origin is denied.
    let denied = admit_websocket(
        &session,
        APP_PRINCIPAL,
        "wss://other.example/room",
        vec![],
        vec![],
    );
    assert!(matches!(denied, Err(SocketError::Denied(_))));

    // Transport-owned headers are refused.
    let bad_hdr = admit_websocket(
        &session,
        APP_PRINCIPAL,
        "wss://chat.example/room",
        vec![("Sec-WebSocket-Key".into(), "forged".into())],
        vec![],
    );
    assert!(matches!(bad_hdr, Err(SocketError::InvalidInput(_))));

    // Duplicate subprotocols are refused.
    let dup = admit_websocket(
        &session,
        APP_PRINCIPAL,
        "wss://chat.example/room",
        vec![],
        vec!["a".into(), "a".into()],
    );
    assert!(matches!(dup, Err(SocketError::InvalidInput(_))));

    // Cloud metadata IP is always blocked even if host is granted.
    let meta = check_ws_resolved_ips(
        &session,
        APP_PRINCIPAL,
        &admitted.request.origin,
        &[IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))],
    );
    assert!(matches!(meta, Err(SocketError::Denied(_))));

    // Close codes: 1000 and 3000..=4999 allowed, 1006 / >123-byte reason rejected.
    assert!(validate_close(1000, "done").is_ok());
    assert!(validate_close(4000, "custom").is_ok());
    assert!(validate_close(1006, "").is_err());
    assert!(validate_close(1000, &"x".repeat(124)).is_err());

    // 6to4 embedding metadata IP (2002:a9fe:a9fe::1) and deprecated site-local (fec0::1) must be blocked.
    let six_to_four = check_ws_resolved_ips(
        &session,
        APP_PRINCIPAL,
        &admitted.request.origin,
        &["2002:a9fe:a9fe::1".parse().unwrap()],
    );
    assert!(matches!(six_to_four, Err(SocketError::Denied(_))));
    let site_local = check_ws_resolved_ips(
        &session,
        APP_PRINCIPAL,
        &admitted.request.origin,
        &["fec0::1".parse().unwrap()],
    );
    assert!(matches!(site_local, Err(SocketError::Denied(_))));

    // Explicit `net.websocket ws://localhost:9000` grant must be allowed!
    let localhost_sess = session_with("net.websocket ws://localhost:9000");
    assert!(admit_websocket(
        &localhost_sess,
        APP_PRINCIPAL,
        "ws://localhost:9000/live",
        vec![],
        vec![],
    )
    .is_ok());

    // Unsolicited Sec-WebSocket-Extensions must be rejected.
    let bad_ext = b"HTTP/1.1 101 Switching Protocols\r\n\
        Upgrade: websocket\r\n\
        Connection: Upgrade\r\n\
        Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\
        Sec-WebSocket-Extensions: permessage-deflate\r\n\r\n";
    assert!(parse_handshake_response(bad_ext, "dGhlIHNhbXBsZSBub25jZQ==", &[]).is_err());
}
