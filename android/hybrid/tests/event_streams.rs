//! The commands and inputs of a declared stream (LLP 1016.000 D12). Compile it with
//! these two rows, which `loop/tables/units/android-app-http.toml` sets:
//! `event record opened closed 1000 1 0` and `line record opened closed 1000 1 1`.
#![cfg(exact_event_streams)]

use exact_android::{FixedMeasure, Session};
use exact_core_engine::StreamInput;
use exact_engine_api::{SafeAreaInsets, Viewport};
use wire::Mirror;

mod wire;

const CONTRACT: &str = r#"
source edits(room: string) -> string:
  url "https://127.0.0.1:4433/{room}"
component App:
  state room = "one"
  state live = true
  state log = ""
  resource event = edits(room) when live as shape string else empty()
  action record:
    log = log + event + "|"
    live = event != "stop"
  action opened:
    log = log + "open|"
  action closed:
    log = log + "end|"
  action move:
    room = "two"
  view:
    column:
      text `${event} ${log}`
      button "Move" press=move testId="move"
"#;

/// A kind, a connection and what follows them.
#[derive(Debug, PartialEq)]
enum Command {
    Start(u64, u32, u32, String),
    Read(u64),
    Stop(u64),
}

fn commands(session: &mut Session, now: u64) -> Vec<Command> {
    let frame = session.take_streams(now);
    let mut rest = &frame[..];
    let mut take = |count: usize| {
        let (head, tail) = rest.split_at(count);
        rest = tail;
        head
    };
    let mut found = Vec::new();
    let mut left = frame.len();
    while left > 0 {
        let kind = take(1)[0];
        let id = u64::from_le_bytes(take(8).try_into().unwrap());
        left -= 9;
        found.push(match kind {
            0 => {
                let [idle, wait, count] =
                    [(); 3].map(|_| u32::from_le_bytes(take(4).try_into().unwrap()));
                left -= 12 + count as usize;
                let request = String::from_utf8(take(count as usize).to_vec()).unwrap();
                Command::Start(id, idle, wait, request)
            }
            1 => Command::Read(id),
            _ => Command::Stop(id),
        });
    }
    found
}

struct App {
    session: Session,
    mirror: Mirror,
}

impl App {
    fn new() -> Self {
        Self::with(CONTRACT)
    }

    fn with(source: &str) -> Self {
        let plan = contract::compile(source).unwrap();
        let viewport = Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        };
        let session = Session::boot(
            &plan.encode(),
            1,
            viewport,
            SafeAreaInsets::default(),
            FixedMeasure,
        );
        Self {
            session: session.unwrap(),
            mirror: Mirror::default(),
        }
    }

    fn shown(&mut self) -> String {
        if let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
        self.mirror.texts_under(self.mirror.roots[0])[0].clone()
    }
}

fn start(id: u64, wait: u32, room: &str) -> Command {
    let request = format!("https://127.0.0.1:4433/{room}\0Accept\0text/event-stream");
    Command::Start(id, 1000, wait, request)
}

#[test]
fn a_stream_opens_once_and_each_event_is_a_turn() {
    let mut app = App::new();
    assert!(
        app.session.take_http_requests().is_empty(),
        "the carrier of single answers sends it too"
    );
    assert_eq!(commands(&mut app.session, 0), [start(1, 0, "one")]);
    assert_eq!(app.shown(), " ");
    let open = StreamInput::Open(200, "text/event-stream; charset=utf-8");
    app.session.stream_input(1, open, 10);
    assert_eq!(commands(&mut app.session, 10), []);
    let two = b"data: \"a\"\n\ndata: \"b\"\n\ndata: \"c";
    app.session.stream_input(1, StreamInput::Bytes(two), 20);
    assert_eq!(commands(&mut app.session, 20), [Command::Read(1)]);
    assert_eq!(app.shown(), "b open|a|b|");
    let rest = b"\"\n\ndata: \"stop\"\n\ndata: \"late\"\n\n";
    app.session.stream_input(1, StreamInput::Bytes(rest), 30);
    assert_eq!(commands(&mut app.session, 30), [Command::Stop(1)]);
    assert_eq!(app.shown(), " open|a|b|c|stop|");
}

#[test]
fn a_silent_connection_opens_again_and_a_refused_one_ends() {
    let mut app = App::new();
    commands(&mut app.session, 0);
    for (id, wait) in [(1, 1000), (2, 2000), (3, 4000)] {
        app.session.stream_input(id, StreamInput::Idle, 0);
        let again = [Command::Stop(id), start(id + 1, wait, "one")];
        assert_eq!(commands(&mut app.session, 0), again);
    }
    let refused = StreamInput::Open(302, "");
    app.session.stream_input(4, refused, 0);
    assert_eq!(commands(&mut app.session, 0), [Command::Stop(4)]);
    assert_eq!(app.shown(), " end|");
}

#[test]
fn a_changed_argument_replaces_the_connection_and_its_event() {
    let mut app = App::new();
    commands(&mut app.session, 0);
    let open = StreamInput::Open(200, "text/event-stream");
    app.session.stream_input(1, open, 0);
    let event = StreamInput::Bytes(b"data: \"a\"\n\n");
    app.session.stream_input(1, event, 0);
    commands(&mut app.session, 0);
    assert_eq!(app.shown(), "a open|a|");
    let node = app.mirror.by_test_id("move").unwrap();
    let generation = app.mirror.nodes[&node].generation;
    let revision = app.mirror.revision;
    assert!(app.session.press(revision, node, generation, 1));
    let moved = [Command::Stop(1), start(2, 0, "two")];
    assert_eq!(commands(&mut app.session, 1), moved);
    let late = StreamInput::Bytes(b"data: \"late\"\n\n");
    app.session.stream_input(1, late, 2);
    assert_eq!(app.shown(), " open|a|");
}

#[test]
fn each_line_of_an_ndjson_source_is_a_turn() {
    let header = "\"https://127.0.0.1:4433/{room}\"\n  header \"Accept\" \"application/x-ndjson\"";
    let lines = CONTRACT
        .replace("\"https://127.0.0.1:4433/{room}\"", header)
        .replace("event", "line");
    let mut app = App::with(&lines);
    let opened = commands(&mut app.session, 0);
    let request = "https://127.0.0.1:4433/one\0Accept\0application/x-ndjson".to_owned();
    assert_eq!(opened, [Command::Start(1, 1000, 0, request)]);
    let open = StreamInput::Open(200, "application/x-ndjson");
    app.session.stream_input(1, open, 0);
    let two = StreamInput::Bytes(b"\"a\"\n\"b\"\n");
    app.session.stream_input(1, two, 0);
    assert_eq!(app.shown(), "b open|a|b|");
}
