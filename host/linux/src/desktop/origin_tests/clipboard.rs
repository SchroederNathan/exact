//! The window of a collection copies and learns what the clipboard holds (LLP 1231.000 D29).
use super::{linked::Notes, *};
use crate::providers::{tests::clipboard_provider, Notice, Package, Presentation, Services};
use exact_module_schema::local::clipboard::{CHANGES, READ_TEXT, WRITE_HTML, WRITE_URL};
use exact_plan::Plan;
use serde_json::json;

impl Notes {
    /// `modules/packages/clipboard/tests/notes`, as its linked program runs it.
    pub fn open(connect: impl FnOnce(&Plan, &mut Services)) -> Self {
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/packages/clipboard/tests/notes");
        Self::open_in(&app, None, connect)
    }

    /// Opens the app in the folder `app`, with the bytecode of its app.ts.
    fn open_in(
        app: &std::path::Path,
        module: Option<Vec<u8>>,
        connect: impl FnOnce(&Plan, &mut Services),
    ) -> Self {
        Self::linked(app, module, |plan| {
            let (schema, grants) = clipboard_provider(app, plan);
            let package = Package::clipboard_reader(&schema).unwrap();
            let target = exact_module_schema::Target::Linux;
            let mut calls = Services::start(plan, vec![package], grants, None, target).unwrap();
            connect(plan, &mut calls);
            calls
        })
    }
}

/// What the window sends to the clipboard.
pub(in crate::desktop) struct Sent(mpsc::Receiver<Notice>);

impl Sent {
    pub fn connect(calls: &mut Services) -> Self {
        let (tell, notices) = mpsc::channel();
        calls.connect(Box::new(move |notice| tell.send(notice).is_ok()));
        calls.foreground.set(true);
        Self(notices)
    }

    #[track_caller]
    pub fn text(&self) -> String {
        let Notice::Write(_, text) = self.0.recv_timeout(LIMIT).unwrap() else {
            panic!("expected a text")
        };
        text
    }

    pub fn none(&self) -> bool {
        self.0.try_recv().is_err()
    }

    #[track_caller]
    pub fn call(&self, operation: &str) -> Presentation {
        let Notice::Read(request) = self.0.recv_timeout(LIMIT).unwrap() else {
            panic!("expected {operation}")
        };
        assert_eq!(request.operation, operation);
        request
    }
}

#[test]
fn a_collection_copies_in_the_order_of_its_press_and_follows_the_kinds() {
    let mut sent = None;
    let mut notes = Notes::open(|_, calls| sent = Some(Sent::connect(calls)));
    let sent = sent.unwrap();
    let mut follows = sent.call(CHANGES);
    let page = follows.sender().unwrap();
    let kinds = |text, url, html| json!({"text": text, "url": url, "html": html, "image": false});
    let _ = page.send(kinds(false, false, false));
    notes.wait("nothing");

    // The engine hands over a `writeText` apart from the other calls.
    notes.press("Copy a message");
    assert_eq!(sent.text(), "replaced by the HTML");
    sent.call(WRITE_HTML)
        .finish(Ok(json!("<b>Tea</b> at four")));
    let _ = page.send(kinds(true, false, true));
    notes.wait("<b>Tea</b> at four");
    notes.wait("text html");

    notes.press("Copy a link");
    sent.call(WRITE_URL).finish(Ok(json!(null)));
    let _ = page.send(kinds(true, true, true));
    notes.wait("text url html");
}

#[test]
fn only_a_press_reads_the_clipboard_or_writes_a_text_in_a_collection() {
    let mut sent = None;
    let mut notes = Notes::open(|_, calls| sent = Some(Sent::connect(calls)));
    refuses_the_timer_and_reads_for_a_press(&mut notes, &sent.unwrap());
}

#[test]
fn enter_in_a_field_copies_in_a_collection() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/notes");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::copy(fixture.join("app.json"), app.join("app.json")).unwrap();
    let button = "      button \"Copy the text\"";
    let field = "      input value=\"\" submit=plain aria-label=\"Words\"\n";
    let source = std::fs::read_to_string(fixture.join("app.contract")).unwrap();
    let source = source.replacen(button, &format!("{field}{button}"), 1);
    std::fs::write(app.join("app.contract"), source).unwrap();
    let mut sent = None;
    let connect = |_: &Plan, calls: &mut Services| sent = Some(Sent::connect(calls));
    let mut notes = Notes::open_in(app, None, connect);
    let sent = sent.unwrap();
    let _follows = sent.call(CHANGES);
    let field = notes.wait("Words");
    let send = |action| notes.input.send(action).unwrap();
    send(Action::Editor(field, 1, true, None));
    send(Action::Submit(field, 1));
    assert_eq!(sent.text(), "Tea at five");
}

fn refuses_the_timer_and_reads_for_a_press(notes: &mut Notes, sent: &Sent) {
    let _follows = sent.call(CHANGES);
    // The timer that this press starts writes a text and reads.
    notes.press("Paste later");
    notes.wait("Refused");
    assert!(sent.none());

    notes.press("Paste");
    let held = json!({"text": "Tea at noon"});
    sent.call(READ_TEXT).finish(Ok(held));
    notes.wait("Tea at noon");
}

/// What the build makes of [`share`].
#[cfg(feature = "script")]
const BUNDLE: &str = r#"
const pending = new Map();
export function share(title) {
    const args = JSON.stringify({ html: `<b>${title}</b>`, text: title });
    return new Promise((resolve, reject) => {
        pending.set(__exact_turn_host("{scope}/clipboard#writeHtml", args), [resolve, reject]);
    });
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    const [, id, kind, body] = /^(\d+):(.)(.*)$/.exec(text);
    const [resolve, reject] = pending.get(id);
    kind === "+" ? resolve(JSON.parse(body)) : reject(new Error(body));
    return true;
}
"#;

/// An app.ts whose `share` calls `writeHtml`, and its bundle.
#[cfg(feature = "script")]
pub(in crate::desktop) fn share() -> (String, String) {
    let script = r#"import { writeHtml } from "{scope}/clipboard";
export const share = (title: string): Promise<string> => writeHtml({ html: `<b>${title}</b>`, text: title });
"#;
    let named = |text: &str| text.replace("{scope}", "@exact");
    (named(script), named(BUNDLE))
}

#[cfg(feature = "script")]
#[test]
fn app_ts_copies_beside_the_calls_of_its_collection() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/notes");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    std::fs::copy(fixture.join("app.json"), app.join("app.json")).unwrap();
    let source = std::fs::read_to_string(fixture.join("app.contract")).unwrap();
    let call = r#"writeHtml(html="<b>Tea</b> at four", text="*Tea* at four")"#;
    assert!(source.contains(call));
    let source = source.replace(call, r#"share("Tea")"#);
    std::fs::write(app.join("app.contract"), source.replace("writeHtml, ", "")).unwrap();
    let (script, bundle) = share();
    std::fs::write(app.join("app.ts"), script).unwrap();
    let module = exact_js_ibex_compile::compile_module("app.ts", &bundle).unwrap();
    let mut sent = None;
    let connect = |_: &Plan, calls: &mut Services| sent = Some(Sent::connect(calls));
    let mut notes = Notes::open_in(app, Some(module.bytes), connect);
    let sent = sent.unwrap();
    refuses_the_timer_and_reads_for_a_press(&mut notes, &sent);

    notes.press("Copy a message");
    assert_eq!(sent.text(), "replaced by the HTML");
    let request = sent.call(WRITE_HTML);
    assert_eq!(request.arguments["html"], "<b>Tea</b>");
    request.finish(Ok(json!("<b>Tea</b> from app.ts")));
    notes.wait("<b>Tea</b> from app.ts");
}
