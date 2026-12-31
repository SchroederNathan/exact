//! What `exact.navigation` lists while a scene waits, a dialog is open or a pane is hidden.
use super::*;
use crate::failure_tests::test_host;
use exact_engine_api::DialogCommands;

/// The rows of the first resource, a list in a record.
fn panes(h: &Host) -> Vec<Value> {
    let Some(Value::Record(record)) = h.engine.session.as_ref().unwrap().resource_value(0) else {
        panic!("expected the panes")
    };
    let Value::List(list) = &record[0] else {
        panic!("expected a list")
    };
    list.to_vec()
}

const SCROLLED: &str = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  state narrow = false
  action turn:
    narrow = true
  view:
    scroll navigationKey=`${top(nav).id}` width="100%" height=100 overflow-y="auto" testId="pages":
      button "Turn" press=turn testId="turn"
      view height=160 flex-shrink=0
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=(narrow ? 200 : 240) height=60 flex-shrink=0:
          text "Page"
"#;

/// A list can move while the host still draws an earlier scene. The record changes when the
/// host accepts the waiting scene, and holds the place that the list has then.
#[test]
fn a_scroll_under_a_waiting_scene_counts_when_the_scene_is_accepted() {
    let (mut h, _) = host(&contract::compile(SCROLLED).unwrap());
    assert_eq!(panes(&h), []);
    h.apply(&Op::Press("turn"));
    assert!(h.apply(&Op::Take).starts_with("taken"));
    assert_eq!(h.apply(&Op::Scroll("pages")), "(Queued, Accepted)");
    assert_eq!(panes(&h), []);
    h.apply(&Op::Present);
    assert_eq!(panes(&h), [Value::record(vec![Value::Number(200.)])]);
}

const ASKED: &str = r#"type Pane = { interactive: bool }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
    settings "/settings" modal
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  action ask:
    showModal("ask")
  action open:
    nav = push(nav, "/settings")
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=240 height=60:
          text "Page"
      button "Ask" press=ask testId="ask-button"
      button "Open" press=open testId="open"
      dialog id="ask" testId="ask" aria-label="Remove?":
        button "Keep" commandfor="ask" command="close"
"#;

/// A modal dialog blocks each pane outside it, though no pane moves or changes.
#[test]
fn an_open_dialog_blocks_the_panes_behind_it() {
    let (mut h, _) = host(&contract::compile(ASKED).unwrap());
    let shown = |on: &[bool]| -> Vec<_> {
        let row = |&on| Value::record(vec![Value::Bool(on)]);
        on.iter().map(row).collect()
    };
    let ask = h.node("ask");
    assert_eq!(panes(&h), shown(&[true]));
    h.engine.set_presented_dialogs(&[ask]);
    assert_eq!(panes(&h), shown(&[false]));
    h.engine.set_presented_dialogs(&[]);
    assert_eq!(panes(&h), shown(&[true]));
    // The host reports the dialog between a scene and its receipt.
    h.apply(&Op::Press("open"));
    assert!(h.apply(&Op::Take).starts_with("taken"));
    h.engine.set_presented_dialogs(&[ask]);
    assert_eq!(panes(&h), shown(&[true]));
    let receipt = h.last.take().unwrap();
    assert_eq!(h.engine.acknowledge(receipt), Verdict::Accepted);
    assert_eq!(panes(&h), shown(&[false, false]));
    h.engine.set_presented_dialogs(&[]);
    assert_eq!(panes(&h), shown(&[false, true]));
}

/// A browser fills a field that it does not measure, and so does the engine.
#[test]
fn a_declared_shape_reads_as_it_does_in_a_browser() {
    let source = r#"type Pane = { SHAPE }
type Visible = { entries: Pane[], note: string }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    main navigationKey=`${top(nav).id}` width="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=240 height=60:
          text "Page"
"#;
    for (shape, row) in [
        (
            "width: number, extra: number",
            vec![Value::Number(240.), Value::Number(0.)],
        ),
        ("width: number?", vec![Value::some(Value::Number(240.))]),
        ("title: string?", vec![Value::NONE]),
    ] {
        let (h, _) = host(&contract::compile(&source.replace("SHAPE", shape)).unwrap());
        assert_eq!(panes(&h), [Value::record(row)], "{shape}");
    }
}

/// The Apple hosts refuse `visibility` on a pane and on the root around it, so the engine
/// has no hidden pane to leave out.
#[test]
fn a_pane_cannot_be_hidden_by_visibility() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    main navigationKey=`${top(nav).id}` width="100%" ROOT:
      text "Title" TITLE
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=240 height=60 PANE:
          text "Page"
"#;
    for (place, admitted) in [("TITLE", true), ("ROOT", false), ("PANE", false)] {
        let mut source = source.replace(place, r#"visibility="hidden""#);
        for rest in ["TITLE", "ROOT", "PANE"] {
            source = source.replace(rest, "");
        }
        let plan = contract::compile(&source).unwrap();
        let inputs = test_host(Viewport {
            width: 320.,
            height: 640.,
            font: 16.,
        });
        let mut links = exact_core_link::development(&plan, inputs.column, false);
        let columns = links.columns.unwrap().with_apple_visibility();
        links.columns = Some(Box::leak(Box::new(columns)));
        let engine = CoreEngine::selected(&plan, 7, inputs, links);
        let refused = engine.err().is_some_and(|e| e.contains("visibility"));
        assert_eq!(refused, !admitted, "{place}");
    }
}

#[test]
fn a_fixed_pane_crosses_the_window_edge_without_a_layout_change() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    main navigationKey=`${top(nav).id}` width=400 height=400:
      text `Count ${panes.entries.length}` testId="count"
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position="absolute" width=80 height=60 left=300:
          text "Page"
"#;
    let (mut h, _) = host(&contract::compile(source).unwrap());
    h.apply(&Op::Present);
    assert_eq!(panes(&h).len(), 1);
    for (width, count) in [(300., 0), (301., 1)] {
        h.apply(&Op::Resize(width));
        h.apply(&Op::Present);
        assert_eq!(panes(&h).len(), count);
        let node = h.node("count");
        assert_eq!(
            h.scene.row::<exact_scene::Text>(node).unwrap().1,
            format!("Count {count}")
        );
    }
}

#[test]
fn lists_inside_a_pane_keep_their_quiet_scroll_interval() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` width=320 height=400:
          list testId="list" virtualized=true width=320 height=200 estimated-item-height=40 listStyle="none":
            for i in range(100) key=i:
              row height=40:
                text `Row ${i}`
          scroll testId="plain" height=100 overflow-y="auto":
            view height=160 flex-shrink=0
"#;
    let intervals = |name| {
        let (mut h, _) =
            host(&contract::compile(&source.replace("exact.navigation", name)).unwrap());
        h.engine.prepare_list_viewports().unwrap();
        h.apply(&Op::Present);
        let list = h.node("list");
        assert!(h.engine.holds_window(list));
        assert_eq!(h.apply(&Op::Scroll("list")), "(Queued, Accepted)");
        h.apply(&Op::Present);
        ["list", "plain"].map(|id| {
            let node = h.node(id);
            h.engine.scroll_quiet_interval(node)
        })
    };
    let quiet = intervals("meter");
    assert!(quiet.iter().all(Option::is_some));
    assert_eq!(intervals("exact.navigation"), quiet);
}

#[test]
fn a_windowed_outlet_reports_a_pane_leaving_the_clip() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    list navigationKey=`${top(nav).id}` testId="pages" virtualized=true width=320 height=200 estimated-item-height=40 listStyle="none":
      for i in range(100) key=i:
        row navigationKey=`${i}` width=320 height=40:
          text "Page"
"#;
    let (mut h, _) = host(&contract::compile(source).unwrap());
    h.engine.prepare_list_viewports().unwrap();
    h.apply(&Op::Present);
    let node = h.node("pages");
    assert!(h.engine.holds_window(node));
    assert!(h.engine.scroll_quiet_interval(node).is_none());
    assert_eq!(panes(&h).len(), 1);
    for (offset, count) in [(40., 0), (39., 1)] {
        let event = Event::Scroll {
            node,
            motion: exact_engine_api::ScrollMotion::Offset(offset),
            position: None,
        };
        assert_eq!(h.engine.post(event), Verdict::Queued);
        assert_eq!(h.engine.run(), Verdict::Accepted);
        assert_eq!(panes(&h).len(), count);
    }
}
