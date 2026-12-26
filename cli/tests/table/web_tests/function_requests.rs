//! The requests that a function in `app.ts` makes with the browser's `fetch`.
use super::{run, wrong_lines};

const MANIFEST: &[u8] = br#"{"app":{"id":"example.test","name":"Test"},"modules":["app-sources"]}"#;

/// The messages of the errors that `exact test web` reports, each with its line.
fn errors(
    manifest: &[u8],
    app: &str,
    module: &str,
    read: &str,
    suite: &str,
) -> Vec<(usize, String)> {
    let files: super::super::Files = &[
        ("app.json", manifest),
        ("app.contract", app.as_bytes()),
        ("app.ts", module.as_bytes()),
        ("read.ts", read.as_bytes()),
        ("app.test.contract", suite.as_bytes()),
    ];
    let (out, _) = run("exact test web", files);
    (out.findings.into_iter())
        .filter(|f| f.severity == exact_diag::Severity::Error)
        .map(|f| (f.range.as_ref().unwrap().line, f.message))
        .collect()
}

const READ: &str = r#"
type Said = { words: string };
export const readIt = async (path: string): Promise<Said> =>
  (await (await fetch('https://api.test/' + path)).json()) as Said;
"#;

#[test]
#[ignore = "launches a browser"]
fn steps_answer_the_requests_of_a_function() {
    let app = r#"type Said = { words: string }
component App:
  resource said = readSaid() as shape Said
  resource pair = readPair() as shape Said
  mutation kept as shape Said
  mutation sent as shape Said
  action keep:
    send kept = keepWords("two words")
  action other:
    send sent = sendForms()
  view:
    column:
      text (failed(said) ? "lost" : pending(said) ? "asking" : said.words) testId="said"
      text (failed(pair) ? "lost" : pending(pair) ? "asking" : pair.words) testId="pair"
      text (failed(kept) ? "lost" : pending(kept) ? "sending" : match kept { case some(k) => k.words, case none => "" }) testId="kept"
      text (failed(sent) ? "lost" : match sent { case some(k) => k.words, case none => "" }) testId="sent"
      button "Keep" press=keep testId="keep"
      button "Other" press=other testId="other"
"#;
    let module = r#"
import { readIt } from './read.ts';
export const grants = 'net.fetch https://api.test';
type Said = { words: string };
const early = readIt('early');
export const readSaid = (): Promise<Said> => readIt('said');
export const readPair = async (): Promise<Said> => {
  const [a, b] = await Promise.all([readIt('pair'), readIt('pair')]);
  const last = await readIt('pair');
  return { words: [(await early).words, a.words, b.words, last.words].join(' ') };
};
export const keepWords = async (words: string): Promise<Said> => {
  const reply = await fetch('https://api.test/keep', {
    method: 'POST', headers: { 'X-Client': 'exact' }, body: JSON.stringify({ words }) });
  return { words: reply.status + ' ' + reply.headers.get('X-Kept') + ' ' + await reply.text() };
};
export const sendForms = async (): Promise<Said> => {
  const whole = new Request('https://api.test/whole', { method: 'PUT', body: '{"whole":1}' });
  const bytes = new TextEncoder().encode('{"bytes":2}');
  const replies = [await fetch(whole), await fetch(new URL('https://api.test/bytes'), { method: 'post', body: bytes }),
    await fetch('data:text/plain,inline')];
  return { words: (await Promise.all(replies.map(r => r.text()))).join(' ') };
};
"#;
    let suite = r#"answer fetch "https://api.test/early" with 200 {"words":"first"}
answer fetch "https://api.test/said" with 200 {"words":"hello"}
answer fetch "https://api.test/pair" with 200 {"words":"b"}
test "at the start":
  expect text "said" == "hello"
  expect text "pair" == "first b b b"
  expect fetch "https://api.test/pair" method GET times == 3
  expect text "said" == "x" // wrong
test "a send":
  answer fetch "https://api.test/keep" method POST with 201 header "X-Kept" "yes" {"kept":1}
  tap "keep"
  expect request POST "https://api.test/keep" {"words":"two words"}
  expect fetch "https://api.test/keep" has header "x-client"
  expect text "kept" == "201 yes {\"kept\":1}"
  tap "keep"
  expect request POST "https://api.test/keep" {"words":"other"} // wrong
test "every form of a request":
  answer fetch "https://api.test/whole" method PUT with 200 {"n":1}
  answer fetch "https://api.test/bytes" method POST with 200 {"n":2}
  tap "other"
  expect text "sent" == "{\"n\":1} {\"n\":2} inline"
  expect fetch "https://api.test/whole" times == 2 // wrong
test "one body":
  answer fetch "https://api.test/" with 200 {"n":1}
  defer fetch "https://api.test/whole"
  tap "other"
  expect request PUT "https://api.test/whole" {"whole":1}
  release fetch "https://api.test/whole"
  expect text "said" == "x" // wrong
test "a held reply":
  answer fetch "https://api.test/keep" with 200 {}
  defer fetch "https://api.test/keep"
  tap "keep"
  expect text "kept" == "sending"
  clock +300
  expect text "kept" == "sending"
  release fetch "https://api.test/keep"
  expect text "kept" == "200 null {}"
  expect text "kept" == "sending" // wrong
test "before data":
  before data
  expect text "said" == "asking"
  clock data
  expect text "said" == "hello"
  expect text "pair" == "asking" // wrong
test "a lost connection":
  fail fetch "https://api.test/said"
  fail fetch "https://api.test/keep" as timeout times 1
  expect text "said" == "lost"
  tap "keep"
  expect text "kept" == "lost"
  expect no failures
  expect text "kept" == "x" // wrong
test "a failure that no reply explains":
  answer fetch "https://api.test/said" with 200 "no JSON"
  expect text "said" == "lost"
  expect no failures // wrong
"#;
    let errors = errors(MANIFEST, app, module, READ, suite);
    let lines: Vec<_> = errors.iter().map(|(line, _)| *line).collect();
    let wrong: Vec<_> = wrong_lines(suite).into_iter().map(|w| w.1).collect();
    assert_eq!(lines, wrong, "{errors:#?}");
}

#[test]
#[ignore = "launches a browser"]
fn a_function_that_gets_no_reply_names_its_request() {
    let app = r#"type Said = { words: string }
component App:
  state told = false
  resource said = readSaid() as shape Said
  resource more = tell() when told as shape Said
  mutation worked as shape Said
  action ask:
    told = true
  action work:
    send worked = workLong()
  view:
    column:
      text (failed(said) ? "lost" : pending(said) ? "asking" : said.words) testId="said"
      text (pending(more) ? "asking" : told ? more.words : "") testId="more"
      text (match worked { case some(w) => w.words, case none => "" }) testId="worked"
      button "Ask" press=ask testId="ask"
      button "Work" press=work testId="work"
"#;
    let module = r#"
import { readIt } from './read.ts';
export const grants = 'net.fetch https://api.test';
type Said = { words: string };
const early = readIt('early');
early.catch(() => {});
export const readSaid = async (): Promise<Said> => {
  await early;
  return readIt('said');
};
// No function waits for this one, as for a sound that the page loads.
addEventListener('pointerdown', () => { void fetch('https://cdn.test/press').catch(() => {}); }, true);
export const workLong = async (): Promise<Said> => {
  for (let frame = 0; frame < 90; frame++) await new Promise(requestAnimationFrame);
  return { words: 'done' };
};
export const tell = async (): Promise<Said> => {
  const reply = await fetch('https://api.test/told', { headers: { Accept: 'text/event-stream' } });
  return (await reply.json()) as Said;
};
"#;
    let suite = r#"test "no step answers":
  answer fetch "https://api.test/early" with 200 {"words":"first"}
  expect text "said" == "lost"
test "while the module loads":
  expect text "said" == "lost"
test "a request of the page":
  answer fetch "https://api.test/" with 200 {"words":"hello"}
  tap "work"
  expect text "worked" == "done"
  expect no requests
  expect fetch "https://cdn.test/" times == 0
test "a step for a request of the page":
  answer fetch "https://" with 200 {"words":"hello"}
  tap "work"
  expect fetch "https://cdn.test/press" times == 1
test "a function that asks for events":
  answer fetch "https://api.test/" with 200 {"words":"hello"}
  expect text "said" == "hello"
  tap "ask"
  expect text "more" == "hello"
"#;
    let errors = errors(MANIFEST, app, module, READ, suite);
    let [(1, said), (4, early)] = &errors[..] else {
        panic!("{errors:#?}");
    };
    assert!(
        said.contains("No reply for GET https://api.test/said. Add `answer fetch`"),
        "{said}"
    );
    let end = "`readSaid` did not finish in 10 seconds. These requests have no reply: ";
    let (_, requests) = early.split_once(end).expect(early);
    assert!(requests.contains("GET https://api.test/early"), "{early}");
}

/// The build declares a stream. The format that a request accepts makes it none.
#[test]
#[ignore = "launches a browser"]
fn only_a_declared_stream_stays_open_without_a_reply() {
    let manifest = br#"{"app":{"id":"example.test","name":"Test"},"modules":["app-sources"],
"grants":["net.fetch https://api.test"],"event_streams":{"line":{"on_event":"heard"}}}"#;
    let app = r#"type Said = { words: string }
source follow() -> Said:
  url "https://api.test/follow"
  header "Accept" "application/x-ndjson"
source once() -> Said:
  url "https://api.test/once"
  header "Accept" "application/x-ndjson"
component App:
  state lines = 0
  resource line = follow() as shape Said?
  resource said = once() as shape Said
  resource told = tell() as shape Said
  action heard:
    lines = lines + 1
  view:
    column:
      text (pending(line) ? "open" : "over") testId="line"
      text (failed(said) ? "lost" : pending(said) ? "asking" : said.words) testId="said"
      text (failed(told) ? "lost" : pending(told) ? "asking" : told.words) testId="told"
      text `${lines}` testId="lines"
"#;
    let module = r#"
export const grants = 'net.fetch https://api.test';
type Said = { words: string };
export const tell = async (): Promise<Said> => {
  const reply = await fetch('https://api.test/told', { headers: { Accept: 'application/x-ndjson' } });
  return (await reply.json()) as Said;
};
"#;
    let suite = r#"test "every request":
  answer fetch "https://api.test/" with 200 {"words":"hello"}
  expect text "said" == "hello"
  expect text "told" == "hello"
  expect text "line" == "open"
  expect fetch "https://api.test/follow" times == 1
  expect text "lines" == "1" // wrong
"#;
    let errors = errors(manifest, app, module, READ, suite);
    let lines: Vec<_> = errors.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [7], "{errors:#?}");
}
