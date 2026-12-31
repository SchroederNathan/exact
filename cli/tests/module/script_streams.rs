//! A function of `app.ts` that loops over a stream of the app's own module.
use std::fs;
use std::path::Path;

/// The failures of each test, or none without the TypeScript tools.
fn failures(app: &Path, suite: &str) -> Option<Vec<Vec<String>>> {
    fs::write(app.join("app.test.contract"), suite).unwrap();
    let out = exact_cli::run(&["test".into()], app);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(out.findings[0].message.contains("EXACT_TS_TOOLS_DIR"));
        return None;
    }
    let tests = out.result["tests"].as_array().unwrap();
    let words = |test: &serde_json::Value| serde_json::from_value(test["failures"].clone());
    let failed: Vec<_> = tests.iter().map(|test| words(test).unwrap()).collect();
    assert_eq!(
        failed.len(),
        suite.matches("test \"").count(),
        "{:?}",
        out.findings
    );
    Some(failed)
}

fn passes(app: &Path, suite: &str) {
    if let Some(failed) = failures(app, suite) {
        assert!(failed.iter().all(Vec::is_empty), "{failed:#?}");
    }
}

const PAGE: &str = r#"type Total = { bytes: number, last: string }
component App:
  state room = "birds"
  state shown = true
  resource size = received(room) when shown as shape Total else empty()
  resource plain = label() as shape string else empty()
  mutation counted as shape number
  action move:
    room = "trees"
  action hide:
    shown = false
  action retry:
    refresh size
  action count:
    send counted = whole(room)
  view:
    column:
      text `${size.bytes} ${size.last}` testId="size"
      text (failed(size) ? "failed" : pending(size) ? "waiting" : "current") testId="status"
      text plain testId="plain"
      text (failed(counted) ? "failed" : pending(counted) ? "counting" : `${counted ?? 0}`) testId="counted"
      button "Trees" press=move testId="move"
      button "Hide" press=hide testId="hide"
      button "Retry" press=retry testId="retry"
      button "Count" press=count testId="count"
"#;

const MODULE: &str = "type Packet = { room: string, body: bytes }
module:
  stream packets(room: string): Packet lossless(8)
  async name(id: number) -> string
";

const SCRIPT: &str = r#"import { packets } from "local/link";

export async function* received(room: string) {
  let bytes = 0;
  for await (const packet of packets({ room })) {
    bytes += packet.body.length;
    yield { bytes, last: `${packet.room} ${packet.body.join(",")}` };
  }
}

export async function whole(room: string): Promise<number> {
  let bytes = 0;
  for await (const { body } of packets({ room })) bytes += body.length;
  return bytes;
}

export function label(): string {
  return "plain";
}
"#;

fn app(page: &str, script: &str, module: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("modules/link/rust")).unwrap();
    for (name, text) in [
        (
            "app.json",
            r#"{"app":{"id":"dev.exact.link","name":"Link"},"packages":["local/link"]}"#,
        ),
        ("modules/link/rust/lib.rs", ""),
        ("modules/link/module.contract", module),
        ("app.contract", page),
        ("app.ts", script),
    ] {
        fs::write(dir.path().join(name), text).unwrap();
    }
    dir
}

#[test]
fn a_page_shows_each_value_of_a_loop_at_its_time() {
    let dir = app(PAGE, SCRIPT, MODULE);
    passes(
        dir.path(),
        r#"test "Three packets":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}, at 100 {"room":"birds","body":"Aw=="}, at 200 {"room":"birds","body":""}]
  expect text "size" == "3 birds 0,1,2"
  expect text "status" == "current"
  expect text "plain" == "plain"
  clock +99
  expect text "size" == "3 birds 0,1,2"
  clock +1
  expect text "size" == "4 birds 3"
  clock +100
  expect text "size" == "4 birds "
  expect sent packets times == 1
  expect sent packets.0.room == "birds"
  expect no failures
test "The end keeps the last value":
  answer events "packets" with [at 5 {"room":"birds","body":"AAEC"}] close at 6
  expect text "status" == "waiting"
  clock +6
  expect text "size" == "3 birds 0,1,2"
  expect text "status" == "current"
  expect no failures
test "An error that the test gives":
  answer events "packets" with [at 0 {"room":"birds","body":"AA=="}] error at 10
  clock +10
  expect text "size" == "1 birds 0"
  expect text "status" == "failed"
  expect no failures
  answer events "packets" with [at 1 {"room":"birds","body":"AAEC"}]
  tap "retry"
  clock +1
  expect text "size" == "3 birds 0,1,2"
  expect sent packets times == 2
test "A new argument reads the stream again":
  answer events "packets" with [at 0 {"room":"any","body":"AA=="}, at 50 {"room":"any","body":"AA=="}]
  clock +49
  tap "move"
  expect sent packets.0.room == "trees"
  expect text "size" == "1 any 0"
  clock +49
  expect text "size" == "1 any 0"
  clock +1
  expect text "size" == "2 any 0"
  tap "hide"
  clock +1000
  expect sent packets times == 2
test "A function that answers once":
  answer events "packets" with [at 0 {"room":"birds","body":"AAEC"}, at 100 {"room":"birds","body":"Aw=="}] close at 200
  tap "count"
  clock +199
  expect text "counted" == "counting"
  clock +1
  expect text "counted" == "4"
  expect sent packets times == 2
"#,
    );
}

#[test]
fn the_guides_example_shows_three_packets() {
    let guide = include_str!("../../../modules/AUTHORING.md");
    let section = |heading: &str| guide.split_once(&format!("### {heading}\n")).unwrap().1;
    let block = |text: &str, language: &str| {
        let (_, rest) = text.split_once(&format!("```{language}\n")).unwrap();
        rest.split_once("```").unwrap().0.to_owned()
    };
    let example = section("Show each value while the loop runs");
    let dir = app(
        &block(example, "contract"),
        &block(example, "ts"),
        &block(section("Read a stream in `app.ts`"), "text"),
    );
    passes(dir.path(), &block(example, "contract-test"));
}

#[test]
fn a_loop_names_what_the_test_or_the_function_got_wrong() {
    let dir = app(
        PAGE,
        &SCRIPT.replace("let bytes = 0;\n  for await (const packet", "let bytes = 0;\n  while (room === \"trees\") yield { bytes, last: \"\" };\n  for await (const packet"),
        MODULE,
    );
    let suite = r#"test "a value of another type":
  answer events "packets" with [at 0 {"room":7,"body":"AA=="}]
  expect text "plain" == "plain"
test "a name of no stream":
  answer events "size" with []
  expect text "plain" == "plain"
test "a generator without a wait":
  tap "move"
  expect text "plain" == "plain"
"#;
    let Some(failed) = failures(dir.path(), suite) else {
        return;
    };
    for (failed, expected) in failed.iter().zip([
        "`answer events \"packets\"` gives",
        "the name of the stream that app.ts reads",
        "goes on without end while the clock stands still",
    ]) {
        assert!(
            failed.iter().any(|why| why.contains(expected)),
            "{failed:?}"
        );
    }
}

/// TypeScript refuses an iterator where the page could show no more than one answer.
#[test]
fn only_a_resource_of_the_page_takes_the_values_of_a_function() {
    let row = "component App:
  state rooms = [\"birds\", \"trees\"]
  view:
    column:
      for room in rooms key=room:
        Room(room)
component Room:
  props:
    room: string
  resource size = received(room) as shape number else empty()
  view:
    text `${size}`
";
    let sent = "component App:
  mutation size as shape number
  action count:
    send size = received(\"birds\")
  view:
    button \"Count\" press=count testId=\"count\"
";
    let once = "component App:
  resource size = received(\"birds\") as shape number else empty()
  view:
    text `${size}`
";
    let reads = r#"import { packets } from "local/link";
export async function* received(room: string) {
  for await (const { body } of packets({ room })) yield body.length;
}
"#;
    let alone = "export async function* received(room: string) { yield room.length; }\n";
    for (page, script, accepted) in [
        (once, reads, true),
        (once, alone, false),
        (row, reads, false),
        (sent, reads, false),
    ] {
        let dir = app(page, script, MODULE);
        let out = exact_cli::run(&["check".into(), "linux".into()], dir.path());
        if exact_js_ts_build::Tools::resolve().is_err() {
            return;
        }
        let refused = "an app.ts that reads a module's stream";
        let found = out.findings.iter().any(|f| f.message.contains(refused));
        assert_eq!(found, !accepted, "{page}{script}{:?}", out.findings);
    }
    // A cast hides the iterator from TypeScript.
    let cast = reads.replace("export async function* received", "async function* loop")
        + "export const received = (room: string) => loop(room) as unknown as Promise<number>;\n";
    let suite = "test \"one answer\":
  answer events \"packets\" with [at 0 {\"room\":\"birds\",\"body\":\"AA==\"}]
  tap \"count\"
  expect no failures
";
    let failed = failures(app(sent, &cast, MODULE).path(), suite).unwrap();
    assert!(
        failed[0][0].contains("Only a resource can show each value"),
        "{failed:?}"
    );
}
