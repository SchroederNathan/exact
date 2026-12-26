//! The smallest iOS app that follows a declared event stream (LLP 1016.000 D9).
#![cfg(target_os = "macos")]

use exact_apple_tool::{build, simulator::Simulator};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// Covers the launch of a new simulator's first app.
const LIMIT: Duration = Duration::from_secs(120);

/// The head of a request. It fails if the app sends none in time.
fn request(listener: &TcpListener) -> (TcpStream, String) {
    listener.set_nonblocking(true).unwrap();
    let limit = Instant::now() + LIMIT;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                assert!(Instant::now() < limit, "the app sent no request");
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("{error}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    (stream, String::from_utf8(head).unwrap().to_lowercase())
}

/// Without a button or a timer, an app takes the archive that otherwise only sends requests.
/// The server keeps the second event until the app has asked for `/heard`, which it does once it
/// has the first. The second event closes the gate, so a client that leaves has read it.
fn reads(
    name: &str,
    header: &str,
    media: &'static str,
    events: [&'static str; 2],
) -> exact_apple_tool::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.live","name":"Live"},
            "event_streams":{"event":{"on_event":"record","idle_ms":3600000}}}"#,
    )
    .unwrap();
    std::fs::write(
        &source,
        app_source(&listener.local_addr().unwrap().to_string(), header),
    )
    .unwrap();
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "live", &source)?;
    let server = std::thread::spawn(move || {
        let (mut stream, head) = request(&listener);
        assert!(head.starts_with("get /events "), "{head}");
        let accepted: Vec<_> = (head.lines())
            .filter_map(|line| line.strip_prefix("accept:"))
            .map(str::trim)
            .collect();
        assert_eq!(accepted, [media]);
        let answer = format!("HTTP/1.1 200 OK\r\nContent-Type: {media}\r\n\r\n");
        stream.write_all(answer.as_bytes()).unwrap();
        stream.write_all(events[0].as_bytes()).unwrap();
        let (mut heard, head) = request(&listener);
        assert!(head.starts_with("get /heard "), "{head}");
        heard
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\"ok\"")
            .unwrap();
        stream.write_all(events[1].as_bytes()).unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    });
    let mut device = Simulator::fresh_named(name)?;
    device.install(&product)?;
    let pid = device.start(&product, &[])?;
    server.join().unwrap();
    device.stop(pid)?;
    device.delete()
}

fn app_source(address: &str, header: &str) -> String {
    format!(
        r#"source events() -> string:
  url "http://{address}/events"
{header}source heard() -> string:
  url "http://{address}/heard"
component App:
  state live = true
  state first = false
  resource event = events() when live as shape string else empty()
  resource answer = heard() when first as shape string else empty()
  action record:
    first = true
    live = event != "stop"
  view:
    column:
      text event
      text answer
"#
    )
}

#[test]
#[ignore = "builds an iOS app and requires a simulator"]
fn an_app_with_a_stream_and_no_input_reads_its_events() -> exact_apple_tool::Result<()> {
    let events = ["data: \"go\"\n\n", "data: \"stop\"\n\n"];
    reads("event-streams", "", "text/event-stream", events)
}

/// A line of a few bytes must reach the app before the server sends the next one.
#[test]
#[ignore = "builds an iOS app and requires a simulator"]
fn an_app_reads_each_line_of_ndjson_as_it_arrives() -> exact_apple_tool::Result<()> {
    let header = "  header \"Accept\" \"application/x-ndjson\"\n";
    let lines = ["\"go\"\n", "\"stop\"\n"];
    reads("ndjson-streams", header, "application/x-ndjson", lines)
}
