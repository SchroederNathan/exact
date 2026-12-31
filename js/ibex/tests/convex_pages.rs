//! `convexPages` and `convexUpload` in the guide's apps.
use super::*;
use exact_service_http::upload::{self, AppFile};
use std::collections::BTreeSet;
use std::os::unix::fs::FileExt;

pub(super) fn declare(plan: &mut PlanBuilder, kind: App) {
    let text = plan.primitive(TypeKind::String);
    let number = plan.primitive(TypeKind::Number);
    if kind == App::Files {
        plan.source("attach", &[text, text], text);
        plan.source("sent", &[], number);
        return;
    }
    let bool = plan.primitive(TypeKind::Bool);
    let row = plan.record("Message", &[("id", text), ("body", text)]);
    let rows = plan.list(row);
    let list = plan.record("Messages", &[("results", rows), ("status", text)]);
    plan.source("messages", &[text], list);
    plan.source("older", &[text], bool);
}

/// The messages of a channel, by a number that grows. Convex pages them from the newest one.
/// A cursor is the number of the last row before it, and 0 at the end of the list.
#[derive(Default)]
pub(super) struct List {
    rows: BTreeSet<u64>,
    /// The end that a query has fixed on a connection, as Convex keeps it in a query's journal.
    ends: BTreeMap<(u64, u64), u64>,
    /// The first page to hold more rows than this gives only this many and asks for a split.
    reads: Option<usize>,
    /// The queries whose cursors a new deployment made void.
    void: BTreeSet<(u64, u64)>,
    /// The query throws.
    throws: bool,
    /// Leave the second half of a split without an answer.
    holds_half: bool,
}

impl List {
    pub(super) fn update(&mut self, connection: u64, add: &Json) -> Option<Json> {
        let options = &add["args"][0]["paginationOpts"];
        let cursor = |value: &Json| value.as_str().map(|text| text.parse::<u64>().unwrap());
        if self.holds_half && options["cursor"].is_string() && options["endCursor"].is_string() {
            return None;
        }
        let query = add["queryId"].as_u64().unwrap();
        let journal = cursor(&add["journal"]);
        let fixed = self.ends.get(&(connection, query)).copied().or(journal);
        if self.throws {
            return Some(
                json!({"type":"QueryFailed","queryId":query,"errorMessage":"Server Error","logLines":[],"journal":null}),
            );
        }
        if self.void.contains(&(connection, query)) {
            return Some(
                json!({"type":"QueryFailed","queryId":query,"errorMessage":"InvalidCursor: the query changed","logLines":[],"journal":null}),
            );
        }
        let start = cursor(&options["cursor"]).unwrap_or(u64::MAX);
        let count = options["numItems"].as_u64().unwrap() as usize;
        let after = || self.rows.range(..start).rev().copied();
        let end = cursor(&options["endCursor"]).or(fixed).unwrap_or_else(|| {
            // A page that reaches the end of the list includes what is added there.
            after()
                .nth(count)
                .map_or(0, |_| after().nth(count - 1).unwrap())
        });
        self.ends.insert((connection, query), end);
        let mut page: Vec<_> = after().take_while(|&row| row >= end.max(1)).collect();
        let split = (page.len() > 1).then(|| page[page.len() / 2 - 1].to_string());
        let mut status = Json::Null;
        if let Some(reads) = self.reads.filter(|&reads| page.len() > reads) {
            page.truncate(reads);
            status = json!("SplitRequired");
        }
        let rows = page.iter().map(|n| json!({"_id":format!("m{n}"),"_creationTime":n,"channel":"general","body":format!("body {n}")}));
        Some(
            json!({"type":"QueryUpdated","queryId":query,"logLines":[],"journal":end.to_string(),"value":{
                "page": rows.collect::<Vec<_>>(), "isDone": end == 0, "continueCursor": end.to_string(),
                "splitCursor": split, "pageStatus": status,
            }}),
        )
    }
}

/// The upload URLs of a deployment. Each takes one file.
#[derive(Default)]
pub(super) struct Storage {
    issued: Mutex<usize>,
    refuses: Mutex<bool>,
    /// The media type and the bytes of each file.
    stored: Mutex<Vec<(Option<String>, Vec<u8>)>>,
}

/// Every byte tells its position, and no text encoding keeps them.
fn picture() -> Vec<u8> {
    (0..70_000u32).map(|i| (i * 7 % 251) as u8).collect()
}

impl Storage {
    pub(super) fn issue(&self) -> String {
        let mut issued = self.issued.lock().unwrap();
        *issued += 1;
        format!("https://a.example.test/api/storage/upload?token=T{issued}")
    }

    pub(super) fn open(&self, path: &str) -> Result<AppFile, String> {
        assert_eq!(path, "app:/tmp/picked/0");
        let name = format!("exact-convex-{}-{:p}", std::process::id(), self);
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, picture()).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        upload::whole(file)
    }

    pub(super) fn take(
        &self,
        request: &HttpRequest,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        assert_eq!(request.method.as_str(), "POST");
        let token = format!("token=T{}", self.issued.lock().unwrap());
        assert!(request.url.ends_with(&token), "{}", request.url);
        let part = request.file.as_ref().unwrap();
        let mut body = vec![0; part.len as usize];
        part.file.read_exact_at(&mut body, part.start).unwrap();
        part.progress.record(part.len);
        let (status, body) = match *self.refuses.lock().unwrap() {
            true => (
                403,
                json!({"code":"StorageUploadExpired","message":"The URL expired"}),
            ),
            false => {
                let named =
                    |(name, _): &&(String, String)| name.eq_ignore_ascii_case("content-type");
                let kind = request.headers.iter().find(named).map(|(_, v)| v.clone());
                self.stored.lock().unwrap().push((kind, body));
                (200, json!({"storageId": "kg2picture"}))
            }
        };
        Ok(HttpResponse {
            status,
            headers: vec![],
            body: Box::new(std::io::Cursor::new(body.to_string())),
        })
    }
}

impl World {
    fn of_pages(rows: u64) -> (Self, u64) {
        let mut w = Self::of(App::Pages);
        w.list.rows = (1..=rows).map(|n| n * 10).collect();
        w.start("messages", &["general"]);
        let [id] = w.live().try_into().unwrap();
        (w, id)
    }

    fn older(&mut self) -> bool {
        self.start("older", &["general"]);
        let answer = |seen: &String| match seen.as_str() {
            "Ok(Bool(true))" => Some(true),
            "Ok(Bool(false))" => Some(false),
            _ => None,
        };
        let at = self.seen.iter().position(|s| answer(s).is_some()).unwrap();
        answer(&self.seen.remove(at)).unwrap()
    }

    /// The numbers of the rows and the status that the app received last. No value that it
    /// received since the last question has a row twice or in the wrong place.
    fn shown(&mut self) -> (Vec<u64>, String) {
        self.settle();
        let seen = std::mem::take(&mut self.seen);
        let lists = seen.iter().map(|value| {
            let rows: Vec<u64> = (value.split("Str(\"m").skip(1))
                .map(|row| row.split('"').next().unwrap().parse().unwrap())
                .collect();
            assert!(rows.windows(2).all(|two| two[0] > two[1]), "{value}");
            let status = value.rsplit('"').nth(1).unwrap().to_owned();
            (rows, status)
        });
        lists.last().expect("the app received a list")
    }

    fn queries(&self, connection: u64) -> i64 {
        let heard = &self.connections[&connection].heard;
        let changes = heard.iter().filter_map(|m| m["modifications"].as_array());
        let step = |change: &Json| if change["type"] == "Add" { 1 } else { -1 };
        changes.flatten().map(step).sum()
    }
}

fn down(from: u64, to: u64) -> Vec<u64> {
    (to..=from).rev().map(|n| n * 10).collect()
}

fn status(name: &str) -> String {
    name.into()
}

#[test]
#[ignore = "needs the guide's app at CONVEX_PAGES"]
fn convex_pages_stay_live_and_give_each_row_once() {
    let (mut w, id) = World::of_pages(50);
    assert_eq!(w.shown(), (down(50, 31), status("CanLoadMore")));

    // A row arrives between the first page and the second.
    w.list.rows.insert(505);
    w.transition(id, None, None);
    assert!(w.older());
    let mut rows = down(50, 11);
    rows.insert(0, 505);
    assert_eq!(w.shown(), (rows.clone(), status("CanLoadMore")));

    // Each loaded page is live: a new row, one inside the second page and a deleted one.
    w.list.rows.extend([506, 255]);
    w.list.rows.remove(&400);
    w.transition(id, None, None);
    rows.insert(0, 506);
    rows.retain(|&n| n != 400);
    rows.insert(rows.iter().position(|&n| n < 255).unwrap(), 255);
    assert_eq!(w.shown(), (rows.clone(), status("CanLoadMore")));

    // The pages keep their ends across a dropped connection.
    w.close(id, 1006, "");
    w.list.rows.insert(507);
    rows.insert(0, 507);
    w.advance(2000.);
    let [next] = w.live().try_into().unwrap();
    assert_eq!(w.shown(), (rows.clone(), status("CanLoadMore")));

    assert!(w.older());
    rows.extend(down(10, 1));
    assert_eq!(w.shown(), (rows, status("Exhausted")));
    assert_eq!(w.queries(next), 3);
    assert!(!w.older(), "the list has ended");
    assert_eq!(w.queries(next), 3);
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_PAGES"]
fn a_long_convex_page_splits_without_a_gap() {
    let (mut w, id) = World::of_pages(50);
    assert!(w.older());
    w.shown();
    // The first page grows from 20 rows to 45. It stays until both halves take its place.
    w.list.holds_half = true;
    w.list.rows.extend((51..=75).map(|n| n * 10));
    w.transition(id, None, None);
    assert_eq!(w.shown(), (down(75, 11), status("CanLoadMore")));
    assert_eq!(w.queries(id), 4);
    w.list.holds_half = false;
    w.transition(id, None, None);
    assert_eq!(w.shown(), (down(75, 11), status("CanLoadMore")));
    assert_eq!(w.queries(id), 3);

    // Halves that are too long split in turn, while the client goes through its queries.
    w.list.rows.extend((76..=235).map(|n| n * 10));
    w.transition(id, None, None);
    assert_eq!(w.shown(), (down(235, 11), status("CanLoadMore")));
    assert_eq!(w.queries(id), 10);

    // The server cannot read a whole page. The list ends before it until the halves arrive.
    let (mut w, id) = World::of_pages(50);
    w.shown();
    w.list.reads = Some(12);
    w.list.holds_half = true;
    w.transition(id, None, None);
    assert_eq!(w.shown(), (vec![], status("LoadingMore")));
    assert!(!w.older());
    w.list.holds_half = false;
    w.transition(id, None, None);
    assert_eq!(w.shown(), (down(50, 31), status("CanLoadMore")));
    assert_eq!(w.queries(id), 2);
    assert_eq!(w.actor.take_diagnostics(), []);
}

#[test]
#[ignore = "needs the guide's app at CONVEX_PAGES"]
fn a_convex_list_starts_again_when_its_cursors_are_void() {
    let (mut w, id) = World::of_pages(50);
    // Two screens show the list.
    w.start("messages", &["general"]);
    assert!(w.older());
    w.shown();
    assert_eq!(w.queries(id), 4);
    w.list.void = w.list.ends.keys().copied().collect();
    w.transition(id, None, None);
    w.advance(1000.);
    assert!(!w.seen.join(" ").contains("InvalidCursor"), "{:?}", w.seen);
    assert_eq!(w.shown(), (down(50, 31), status("CanLoadMore")));
    assert_eq!(w.queries(id), 2);
    assert!(w.older());
    assert_eq!(w.shown(), (down(50, 11), status("CanLoadMore")));
    assert_eq!(w.actor.take_diagnostics(), []);

    // Another error reaches the app. Asking again starts at the first page.
    w.list.throws = true;
    w.transition(id, None, None);
    assert!(w.saw("Server Error"));
    assert_eq!(w.queries(id), 0);
    w.list.throws = false;
    assert!(!w.older());
    w.start("messages", &["general"]);
    assert_eq!(w.shown(), (down(50, 31), status("CanLoadMore")));
}

#[test]
#[ignore = "needs the guide's app at CONVEX_FILES"]
fn a_file_reaches_convex_byte_for_byte_and_a_refusal_fails() {
    let mut w = World::of(App::Files);
    w.holds_requests = true;
    w.start("sent", &[]);
    assert!(w.saw("Ok(Number(0.0))"));
    w.start("attach", &["app:/tmp/picked/0", "image/png"]);
    let request = w.actor.take_fetch().unwrap();
    let reply = request.send(w.http.clone());
    w.start("sent", &[]);
    assert!(w.saw("Ok(Number(100.0))"));
    assert_eq!(w.rows, ["one"]);
    w.actor.complete_fetch(reply);
    assert!(w.saw(r#"Ok(Str("ok"))"#));
    let stored = std::mem::take(&mut *w.http.storage.stored.lock().unwrap());
    assert!(stored == [(Some("image/png".into()), picture())]);
    let saved = |w: &World| {
        let heard = w.connections.values().flat_map(|c| &c.heard);
        let mut saves = heard.filter(|m| m["udfPath"] == "files:save");
        (saves.next_back()).map(|m| m["args"][0]["storageId"].clone())
    };
    assert_eq!(saved(&w), Some(json!("kg2picture")));
    assert_eq!(w.rows, ["one", "saved"]);

    // A refused file is an error with the server's words, and nothing keeps its ID.
    w.holds_requests = false;
    *w.http.storage.refuses.lock().unwrap() = true;
    w.start("attach", &["app:/tmp/picked/0", ""]);
    let seen = w.seen.join(" ");
    assert!(
        seen.contains("status 403") && seen.contains("The URL expired"),
        "{seen}"
    );
    assert_eq!(w.rows, ["one", "saved"]);

    *w.http.storage.refuses.lock().unwrap() = false;
    w.start("attach", &["app:/tmp/picked/0", ""]);
    let (kind, _) = w.http.storage.stored.lock().unwrap().pop().unwrap();
    assert_eq!(kind, None);
    assert_eq!(*w.http.storage.issued.lock().unwrap(), 3);
    assert_eq!(w.actor.take_diagnostics(), []);
}
