#![cfg(exact_native)]

use super::*;
use exact_scene::NativeEvent::{self, *};

const DUE: &str = r#"routes nav
  home "/"
    edit "/edit" modal detents="medium"
component App
  state trace = "!"
  state blocked = false
  state hidden = false
  action act
    trace = trace + "A"
  action typed(key: string)
    trace = trace + "K"
  action check(on: bool)
    trace = trace + "K"
  action left
    trace = trace + "B"
  action cancel
    trace = trace + "C"
  action disable
    trace = trace + "T"
    blocked = true
  action edit
    trace = trace + "T"
    nav = push(nav, "/edit")
  action fail
    nav = go(nav, "/edit?a=1&a=2")
  action veil
    trace = trace + "T"
    hidden = true
  task alarm mount
    after(5, DUE)
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}`
          if e.name == "home"
            button "Act" press=act testId="act"
            button "Due" press=DUE testId="due"
            button "Off" press=act disabled=true testId="off"
            column inert=hidden
              input type="search" aria-label="Field" blur=left focus=act keydown=typed cancel=cancel disabled=blocked testId="field"
              input type="checkbox" aria-label="Check" change=check testId="check"
              input submit=act aria-label="Name" testId="name"
              dialog id="ask" close=left testId="ask"
                text "Ask"
            text trace testId="trace"
"#;

fn host(work: &str) -> Host {
    let mut h = Host::new(&contract::compile(&DUE.replace("DUE", work)).unwrap());
    h.engine.install_field_submit();
    h.engine.install_key_receiver();
    h.engine.set_captured_mode(true, true);
    h.engine.open("/").unwrap();
    h.apply(&Op::Present);
    h
}

fn trace<const D: bool, const E: bool, const R: bool, const S: u32>(
    engine: &CoreEngine<D, E, R, S>,
) -> String {
    let trace = engine.session.as_ref().unwrap().slot_by_name("trace");
    trace.unwrap().as_str().unwrap().into()
}

/// Posts an input at `at`, with work due at 5 and the live clock at 10. `queued` posts the same
/// work as an earlier press instead. Returns the input's verdict and the trace of what ran.
fn deliver(
    work: &str,
    name: &str,
    input: impl FnOnce(Target) -> Event,
    at: f64,
    queued: bool,
) -> (Verdict, String) {
    let mut h = host(work);
    let (node, due) = (h.node(name), h.node("due"));
    let target = Target::new(
        h.scene.header.revision,
        node,
        h.scene.item(node).unwrap().node.generation,
    );
    let shown = h.engine.shown_identity();
    if queued {
        let press = Event::Press { node: due };
        assert_eq!(h.engine.post_at(press, 1.), Verdict::Queued);
    } else {
        h.engine.live_clock(Box::new(|| 10.));
        assert_eq!(h.engine.armed_deadline().unwrap().time.at_ms, 5.);
    }
    let input = input(target);
    let posted = h
        .engine
        .post_shown_at(shown, target.revision, target.generation, input, at);
    assert_eq!(posted, Verdict::Queued);
    if queued {
        h.engine.run();
    }
    let verdict = h.engine.run();
    (verdict, trace(&h.engine))
}

fn native(kind: NativeEvent) -> impl FnOnce(Target) -> Event {
    let value = match kind {
        Key => "a\na\nfalse\nfalse",
        ControlChange => "true",
        _ => "",
    };
    move |target| Event::Native {
        target,
        kind,
        request: 0,
        value: value.into(),
    }
}

#[test]
fn an_input_is_judged_after_the_work_due_before_it() {
    use Verdict::{Accepted, Dropped};
    for queued in [false, true] {
        for (work, name, kind, verdict, trace) in [
            // The page that the work opens covers the control.
            ("edit", "act", Activate, Dropped, "!T"),
            ("edit", "field", Key, Dropped, "!T"),
            ("edit", "check", ControlChange, Dropped, "!T"),
            ("disable", "field", Focus, Dropped, "!T"),
            // The control was live when the person left it, cancelled the search or closed it.
            ("disable", "field", Blur, Accepted, "!TB"),
            ("disable", "field", RequestClose, Accepted, "!TC"),
            ("edit", "field", Blur, Accepted, "!TB"),
            ("edit", "field", RequestClose, Accepted, "!TC"),
            ("edit", "ask", Close, Accepted, "!TB"),
            // An inert field reports nothing. A modal dialog leaves its inert region.
            ("veil", "field", Blur, Dropped, "!T"),
            ("veil", "field", RequestClose, Dropped, "!T"),
            ("veil", "ask", Close, Accepted, "!TB"),
        ] {
            let seen = deliver(work, name, native(kind), 6., queued);
            let case = format!("{work} {name} {kind:?} queued={queued}");
            assert_eq!(seen, (verdict, trace.into()), "{case}");
        }
        let submit = |target| Event::Submit { target };
        let seen = deliver("edit", "name", submit, 6., queued);
        assert_eq!(seen, (Dropped, "!T".into()), "submit queued={queued}");
    }
    // Work due after the input's arrival does not judge it.
    let before = deliver("edit", "act", native(Activate), 4., false);
    assert_eq!(before, (Accepted, "!A".into()));
}

#[test]
fn a_dropped_input_reports_the_failure_of_the_work_due_before_it() {
    let failed = (Verdict::CommitRefused, "!".to_string());
    let press = |target: Target| Event::Press { node: target.node };
    assert_eq!(deliver("fail", "off", native(Activate), 6., false), failed);
    assert_eq!(deliver("fail", "off", press, 6., false), failed);
}

#[test]
fn a_blur_posted_before_the_host_refuses_a_revision_is_dropped_during_recovery() {
    let mut h = host("act");
    let (node, act) = (h.node("field"), h.node("act"));
    let generation = h.scene.item(node).unwrap().node.generation;
    let target = Target::new(h.scene.header.revision, node, generation);
    h.engine.post(Event::Press { node: act });
    assert_eq!(h.engine.run(), Verdict::Accepted);
    let frame = h.engine.take_revision().unwrap().unwrap().header;
    let shown = h.engine.shown_identity();
    let blur = native(Blur)(target);
    let posted = h
        .engine
        .post_shown(shown, target.revision, generation, blur);
    assert_eq!(posted, Verdict::Queued);
    let refused = Acknowledgement::new(frame.session, frame.revision, frame.generation);
    assert_eq!(h.engine.refuse(refused), Verdict::Accepted);
    assert_eq!(h.engine.run(), Verdict::Dropped);
    assert_eq!(trace(&h.engine), "!A");
}

#[cfg(all(exact_canvas_draw, feature = "canvas-draw"))]
#[test]
fn a_blur_on_a_drawing_is_judged_at_its_translated_revision() {
    use exact_engine_api::{DrawList, DrawSession, Draws, Reply};
    let source = DUE.replace("DUE", "disable").replace(
        "            text trace",
        "            canvas surface=chart(1) width=120 height=80\n            text trace",
    );
    for (ahead, verdict, seen) in [(0, Verdict::Accepted, "!TB"), (1, Verdict::Dropped, "!T")] {
        let core = Host::new(&contract::compile(&source).unwrap()).engine;
        let draws = DrawSession::new(7).advance();
        let mut e = CoreDrawing::new(core, draws, &["chart"], 1.).unwrap();
        e.set_captured_mode(true, true);
        e.open("/").unwrap();
        let present = |e: &mut CoreDrawing| {
            let frame = e.take_canvas_revision().unwrap().unwrap();
            e.acknowledge_canvas(&frame.acknowledgement);
            frame.scene.header.revision
        };
        present(&mut e);
        let draw = e.take_draws().unwrap().pop().unwrap();
        let reply = Reply::Drawn(Ok(DrawList {
            lists: vec![],
            wants_frame: false,
        }));
        assert_eq!(e.deliver(&draw.capability, reply), Verdict::Accepted);
        let outer = present(&mut e);
        let mut find = |id: &str| match e.sync(Question::Find { test_id: id.into() }) {
            Ok(Answered::Node(Some(node))) => node,
            _ => panic!("missing {id}"),
        };
        let (node, due) = (find("field"), find("due"));
        let scene = e.view.scene.snapshot();
        assert!(outer > scene.header.revision);
        let generation = scene.item(node).unwrap().node.generation;
        let shown = e.shown_identity();
        assert_eq!(e.post(Event::Press { node: due }), Verdict::Queued);
        let revision = outer + ahead;
        let blur = native(Blur)(Target::new(revision, node, generation));
        let posted = e.post_shown(shown, revision, generation, blur);
        assert_eq!(posted, Verdict::Queued);
        assert_eq!(e.run(), Verdict::Accepted);
        assert_eq!(e.run(), verdict, "ahead={ahead}");
        assert_eq!(trace(&e), seen, "ahead={ahead}");
    }
}
