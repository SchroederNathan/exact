use super::*;

const BARS: &str = r#"routes nav
  home "/"
    detail "/detail"
  notfound
component App
  state reply = "a"
  state heading = "Inbox"
  state feed = true
  state off = false
  action open
    nav = push(nav, "/detail")
  action close
    nav = back(nav)
  action type
    reply = `${reply}b`
  action rename
    heading = `${heading}!`
  action unname
    feed = !feed
  action disable
    off = !off
  view
    main navigationBack="back"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` navigationBar="auto" navigationScroll="feed"
          header
            button id="back" press=close
              text "Back"
            text heading role="heading" aria-level=1
            button press=type disabled=off
              text "Send"
          list id=(feed ? "feed" : "other") height=300
            for n in range(ROWS) key=n
              text `Note ${n}`
            text reply
          button "Open" press=open disabled=(reply != "a") testId=`open-${e.name}`
          button "Type" press=type testId=`type-${e.name}`
          button "Rename" press=rename testId=`rename-${e.name}`
          button "Unname" press=unname testId=`unname-${e.name}`
          button "Disable" press=disable testId=`disable-${e.name}`
"#;

// The next bar reads the properties that this edit left behind.
fn assert_navigation_nodes(delta: &Host, whole: &Host) {
    let [edited, rebuilt] = [delta, whole].map(|host| {
        let projection = host.engine.view.last.as_ref().unwrap();
        &projection.nav.as_ref().unwrap().nodes
    });
    assert!(edited == rebuilt);
}

/// An edit in place reads the bars' own rows: it publishes its row alone, whatever the length
/// of the page, unless a bar shows it.
#[test]
fn an_edit_beside_native_bars_costs_the_same_in_a_page_of_any_length() {
    let work = [40, 400].map(|rows| {
        let plan = contract::compile(&BARS.replace("ROWS", &rows.to_string())).unwrap();
        let (mut delta, mut whole) = (booted(&plan), booted(&plan));
        whole.engine.tests.seed = Seed::FullProjection;
        compare(&mut delta, &mut whole, "open-home");
        let mut bars = delta.scene.tables().sides.chrome.clone();
        for step in ["rename-detail", "unname-detail", "unname-detail"] {
            compare(&mut delta, &mut whole, step);
            let now = delta.scene.tables().sides.chrome.clone();
            assert_ne!(now, bars, "{step}");
            bars = now;
        }
        let items = delta.scene.tables().sides.chrome_items.clone();
        compare(&mut delta, &mut whole, "disable-detail");
        assert_ne!(delta.scene.tables().sides.chrome_items, items);
        let work = compare(&mut delta, &mut whole, "type-detail");
        assert_eq!(delta.scene.tables().sides.chrome, bars);
        assert_navigation_nodes(&delta, &whole);
        work
    });
    assert_eq!(work[0], work[1], "projected, copied, compared and read");
    // A release build counts nothing.
    assert!(work[0][0] > 0 || !cfg!(debug_assertions));
}

/// A bar edit stages a copy of the navigation tree. The copy shares every node that the
/// edit leaves alone with the tree it was made from.
#[test]
fn a_bar_edit_copies_only_the_navigation_nodes_it_changes() {
    use std::rc::Rc;
    let copied = [40, 400].map(|rows| {
        let plan = contract::compile(&BARS.replace("ROWS", &rows.to_string())).unwrap();
        let (mut delta, mut whole) = (booted(&plan), booted(&plan));
        whole.engine.tests.seed = Seed::FullProjection;
        compare(&mut delta, &mut whole, "open-home");
        let nodes = |h: &Host| {
            let nav = h.engine.view.last.as_ref().unwrap().nav.as_ref().unwrap();
            nav.nodes.clone()
        };
        let before = nodes(&delta);
        compare(&mut delta, &mut whole, "rename-detail");
        let after = nodes(&delta);
        assert!(before.len() == after.len() && after.len() > rows);
        after
            .iter()
            .filter(|(id, node)| !Rc::ptr_eq(node, &before[id]))
            .count()
    });
    assert_eq!(copied[0], copied[1]);
    assert!((1..8).contains(&copied[0]), "{copied:?}");
}

fn preview() -> String {
    BARS.replace(
        "          button \"Open\"",
        "          column\n            if reply != \"a\"\n              text \"Preview\"\n          button \"Open\"",
    )
}

#[test]
fn a_nested_insertion_resizes_the_page_without_copying_its_history() {
    let source = preview();
    let work = [40, 400].map(|rows| {
        let plan = contract::compile(&source.replace("ROWS", &rows.to_string())).unwrap();
        let (mut delta, mut whole) = (booted(&plan), booted(&plan));
        whole.engine.tests.seed = Seed::FullProjection;
        let work = compare(&mut delta, &mut whole, "type-home");
        assert_navigation_nodes(&delta, &whole);
        work
    });
    assert_eq!(work[0], work[1]);

    let inside = source
        .replace("ROWS", "40")
        .replace("disabled=off", r#"disabled=(reply != "a")"#);
    let plan = contract::compile(&inside).unwrap();
    let (mut delta, mut whole) = (booted(&plan), booted(&plan));
    whole.engine.tests.seed = Seed::FullProjection;
    let items = delta.scene.tables().sides.chrome_items.clone();
    compare(&mut delta, &mut whole, "type-home");
    assert_ne!(delta.scene.tables().sides.chrome_items, items);
}

fn insert_on_detail(source: &str) -> (exact_scene::Sides, exact_scene::Sides) {
    let plan = contract::compile(&source.replace("ROWS", "2")).unwrap();
    let (mut delta, mut whole) = (booted(&plan), booted(&plan));
    whole.engine.tests.seed = Seed::FullProjection;
    compare(&mut delta, &mut whole, "open-home");
    let before = delta.scene.tables().sides.clone();
    compare(&mut delta, &mut whole, "type-detail");
    (before, delta.scene.tables().sides.clone())
}

#[test]
fn a_nested_insertion_updates_the_back_title() {
    let source = preview().replace(
        "navigationBar=",
        r#"navigationBackDisplay=(reply == "a" ? "automatic" : "text") navigationBar="#,
    );
    let (before, after) = insert_on_detail(&source);
    assert_ne!(before.chrome_items, after.chrome_items);
}

#[test]
fn a_nested_insertion_updates_the_watched_scroll_name() {
    let source = preview().replace("feed ?", r#"reply == "a" ?"#);
    let (before, after) = insert_on_detail(&source);
    assert_ne!(before.chrome, after.chrome);
}
