//! A `let` of the view that a child's reply, task or request reads. None of these runs inside
//! the view, so each takes the value of the `let` with it.
use super::*;

const API: &str = r#"type Reply = { ok: bool }
api store:
  url "https://example.invalid"
  source save(title: string) -> Reply:
    post "/notes"
    body json
  source look(id: number) -> Reply:
    get "/look/{id}"
"#;

fn reply(status: u16) -> Outcome {
    Outcome::Response(Response {
        status,
        headers: vec![],
        body: br#"{"ok":true}"#.to_vec(),
    })
}

#[test]
fn a_reply_in_a_row_reads_the_bindings_around_its_call() {
    let source = format!(
        r#"{API}
component App:
  state base = 10
  action raise:
    base = base + 100
  view:
    column:
      button "Raise" press=raise testId="raise"
      let start = base * 2
      for group in [1, 2] key=group:
        let tens = start + group * 10
        for item, at in [7, 8] key=item:
          Editor(value=tens + at, id=`${{group}}-${{item}}`)
component Editor(value: number, id: string):
  state note = ""
  mutation saved as shape Reply then done
    on failed(e):
      note = `failed ${{value}} ${{e.code}}`
  action done:
    note = `done ${{value}}`
  action save:
    send saved = store.save("a")
  view:
    column:
      button "Save" press=save testId=`save-${{id}}`
      text note testId=`note-${{id}}`
"#
    );
    let mut r = boot(&source);
    let save = |r: &mut Runner<Items>, id: &str, status| {
        press(r, &format!("save-{id}")).unwrap();
        let requests = r.take_requests();
        r.fulfill(requests[0].ticket, reply(status)).unwrap();
        text(r, &format!("note-{id}"))
    };
    assert_eq!(save(&mut r, "1-7", 200), "done 30");
    assert_eq!(save(&mut r, "2-8", 200), "done 41");
    assert_eq!(save(&mut r, "2-7", 500), "failed 40 error");
    press(&mut r, "raise").unwrap();
    assert_eq!(save(&mut r, "2-8", 500), "failed 241 error");
}

#[test]
fn a_task_reads_the_bindings_around_its_call() {
    let source = r#"component App:
  state base = 1
  action raise:
    base = base + 1
  view:
    column:
      button "Raise" press=raise testId="raise"
      let twice = base * 2
      let shown = twice > 2
      if shown:
        Clock(step=twice)
component Clock(step: number):
  state note = ""
  task later when step < 6 key=step:
    after(step * 100, go)
  action go:
    note = `${note}${step},`
  view:
    text note testId="note"
"#;
    let mut r = boot(source);
    r.advance_timed(1_000.0);
    assert!(texts(&r, "note").is_empty());
    press(&mut r, "raise").unwrap();
    r.advance_timed(1_399.0);
    assert_eq!(text(&r, "note"), "");
    r.advance_timed(1_400.0);
    assert_eq!(text(&r, "note"), "4,");
    press(&mut r, "raise").unwrap();
    r.advance_timed(9_000.0);
    assert_eq!(text(&r, "note"), "4,");
}

#[test]
fn a_request_reads_the_bindings_around_its_call() {
    let source = format!(
        r#"{API}
component App:
  state base = 1
  action raise:
    base = base + 1
  view:
    column:
      button "Raise" press=raise testId="raise"
      let twice = base * 2
      let ids = [twice, twice + 1]
      if twice > 2:
        Reader(id=twice)
      for id in ids key=id:
        let row = id * 100
        Reader(id=row)
component Reader(id: number):
  resource seen = store.look(id) as shape Reply
  view:
    text `${{seen.ok}}`
"#
    );
    let mut r = boot(&source);
    let asked = |r: &mut Runner<Items>| {
        let urls = r.take_requests().into_iter().map(|q| q.request.url);
        let mut ids: Vec<_> = urls
            .map(|url| url.rsplit('/').next().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(asked(&mut r), ["200", "300"]);
    press(&mut r, "raise").unwrap();
    assert_eq!(asked(&mut r), ["4", "400", "500"]);

    // The inner name cannot change the list that owns the requests.
    let shadow = source
        .replace("let row = id * 100", "let ids = id * 100")
        .replace("Reader(id=row)", "Reader(id=id)");
    assert_eq!(
        contract::compile(&shadow).unwrap_err().id,
        "type-let-shadow"
    );
}

/// The request of a screen belongs to its visit, whose parameters the `let` reads.
#[test]
fn a_request_of_a_visit_reads_the_bindings_around_its_call() {
    let source = format!(
        r#"{API}
routes nav:
  board "/" Board
  item "/item/:id" Item
  notfound
component App:
  view:
    main navigationKey="root":
      outlet
component Board:
  view:
    text "Board"
component Item(id: string):
  view:
    column:
      let size = id.length * 10
      Reader(id=size)
component Reader(id: number):
  resource seen = store.look(id) as shape Reply
  view:
    text `${{seen.ok}}`
"#
    );
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e:?}"));
    let kernel = Kernel::with_monospace();
    let mut r = Runner::boot(plan, Items, kernel, Default::default(), "/item/abc").unwrap();
    let requests = r.take_requests();
    assert_eq!(requests[0].request.url, "https://example.invalid/look/30");
}

/// The type of an argument that a call binds to a callback comes from the view too.
#[test]
fn a_reply_calls_back_with_a_binding() {
    let source = format!(
        r#"{API}
component App:
  state total = 1
  action add(n: number):
    total = total + n
  view:
    column:
      let more = total + 1
      Editor(saves=add(more))
      text `${{total}}` testId="total"
component Editor(saves: action):
  mutation saved as shape Reply then done
    on failed(e):
      saves()
  action done:
    saves()
  action save:
    send saved = store.save("a")
  view:
    button "Save" press=save testId="save"
"#
    );
    let mut r = boot(&source);
    for (status, total) in [(200, "3"), (500, "7")] {
        press(&mut r, "save").unwrap();
        let requests = r.take_requests();
        r.fulfill(requests[0].ticket, reply(status)).unwrap();
        assert_eq!(text(&r, "total"), total);
    }
}

#[test]
fn a_row_task_checks_the_inputs_behind_a_callback_binding() {
    let clock = "performanceNow()";
    let gate = "analyze-task-gate-clock";
    let delay = "analyze-task-delay-clock";
    for (value, trigger, timer, refusal) in [
        ("base * 2", "key=step", "change(go)", "analyze-change-cycle"),
        (clock, "when step > 0", "after(10, go)", gate),
        (clock, "key=step", "after(10, go)", gate),
        (clock, "mount", "after(step, go)", delay),
        (clock, "when true", "after(step, go)", delay),
    ] {
        let source = format!(
            r#"component App:
  state base = 1
  action bump(n: number):
    base = base + n
  view:
    column:
      for id in [1, 2] key=id:
        let amount = {value}
        Clock(step=amount, run=bump(amount))
component Clock(step: number, run: action):
  state ready = true
  task later {trigger}:
    {timer}
  action go:
    run()
  view:
    button "Go" press=go
"#
        );
        let error = contract::compile(&source).err().expect(&source);
        assert_eq!(error.id, refusal, "{error}");
    }
}
