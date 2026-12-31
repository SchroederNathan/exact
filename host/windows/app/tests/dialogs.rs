//! Dialogs in the painted window (LLP 1271.005 D2).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Display, Held, Input};
use exact_windows_app::Standard;
use support::*;

const ALERT: &str = r##"component App:
  state chosen = "none"
  state cancels = 0
  action keep:
    chosen = "keep"
  action closed:
    chosen = `${chosen}, closed`
  action block:
    cancels = cancels + 1
    preventDefault()
  view:
    column align-items="start":
      button commandfor="confirm" command="show-modal" testId="open":
        text "Open"
      button commandfor="guarded" command="show-modal" testId="open-guarded":
        text "Guarded"
      text chosen testId="told"
      text `${cancels}` testId="cancels"
      dialog id="confirm" role="alertdialog" aria-label="Remove item?" close=closed:
        text "This cannot be undone." testId="message"
        button commandfor="confirm" command="close" testId="cancel":
          text "Cancel"
        button commandfor="confirm" command="close" press=keep testId="keep":
          text "Keep"
      dialog id="guarded" aria-label="Guard" cancel=block:
        text "Closing is prevented."
        button commandfor="guarded" command="close" testId="done":
          text "Done"
"##;

fn key(display: &mut Display<Standard>, name: &'static str) {
    send(display, Input::Stroke(name, Held::default(), false));
    show(display);
}

#[test]
fn seeded_an_alert_is_a_titled_card_with_its_buttons_on_the_right() {
    let mut display = open(ALERT);
    click(&mut display, "open");
    let shown = display.host.presented().unwrap();
    let card = shown.card.unwrap();
    // The card is centred, and the page behind it is dimmed.
    assert_eq!((card.x * 2 + card.w, card.y * 2 + card.h), (400, 400));
    assert_eq!(pixel(&display, card.x + 12, card.y + 12), 0xffffff);
    assert_ne!(pixel(&display, card.x - 4, card.y + 12), 0xffffff);
    let at = |name| {
        let id = display.host.find(name).unwrap();
        shown.controls.iter().find(|c| c.node == id).unwrap().rect
    };
    let (cancel, keep) = (at("cancel"), at("keep"));
    assert_eq!(keep.x + keep.w, card.x + card.w - 24);
    assert_eq!(keep.x - cancel.x - cancel.w, 8);
    assert_eq!(cancel.y + cancel.h, card.y + card.h - 24);
    // Nothing behind the card takes input.
    assert_eq!(shown.controls.len(), 2);
    let title = colours(&display, [card.x + 24, card.y + 24, 200, 18]);
    let ink: usize = title.iter().filter(|c| c.0 != 0xffffff).map(|c| c.1).sum();
    assert!(ink > 60, "the title is missing");
}

#[test]
fn seeded_a_dialog_takes_the_focus_and_gives_it_back() {
    let mut display = open(ALERT);
    let id = |display: &Display<Standard>, name| display.host.find(name);
    click(&mut display, "open");
    assert_eq!(display.host.focus(), id(&display, "cancel"));
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), id(&display, "keep"));
    // The focus stays inside.
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), id(&display, "cancel"));
    key(&mut display, "Escape");
    assert_eq!(display.host.focus(), id(&display, "open"));
    assert_eq!(display.host.text("told").as_deref(), Some("none, closed"));
    assert!(display.host.presented().unwrap().card.is_none());
    click(&mut display, "open");
    click(&mut display, "keep");
    assert_eq!(display.host.text("told").as_deref(), Some("keep, closed"));
}

#[test]
fn seeded_cancel_can_keep_a_dialog_open_and_closedby_rules_the_rest() {
    let mut display = open(ALERT);
    let card = |display: &Display<Standard>| display.host.presented().unwrap().card;
    click(&mut display, "open-guarded");
    key(&mut display, "Escape");
    assert!(card(&display).is_some());
    assert_eq!(display.host.text("cancels").as_deref(), Some("1"));
    // A press outside does nothing unless the author asks for it.
    press(&mut display, 2, 2);
    assert!(card(&display).is_some());
    click(&mut display, "done");
    assert!(card(&display).is_none());

    let source = |rule: &str| ALERT.replace("aria-label=\"Guard\" cancel=block", rule);
    let mut display = open(&source("aria-label=\"Guard\" closedby=\"any\""));
    click(&mut display, "open-guarded");
    let (x, y) = middle(&display, "done");
    // A press that starts inside does not close it.
    send(&mut display, Input::Down(x, y + 30));
    send(&mut display, Input::Up(2, 2));
    show(&mut display);
    assert!(card(&display).is_some());
    press(&mut display, 2, 2);
    assert!(card(&display).is_none());

    let mut display = open(&source("aria-label=\"Guard\" closedby=\"none\""));
    click(&mut display, "open-guarded");
    key(&mut display, "Escape");
    assert!(card(&display).is_some());
    click(&mut display, "done");
    assert!(card(&display).is_none());
}

#[test]
fn seeded_a_backdrop_changes_scheme_around_the_same_draft() {
    use exact_windows_editor::draft::Draft;
    let mut display = open(
        r##"theme:
  veil="light-dark(#00000066, #00000099)"
style Editor:
  ::backdrop:
    background-color="veil"
component App:
  state draft = ""
  action edit(value: string):
    draft = value
  view:
    column background-color="#ffffff" height="100%":
      button "Open" commandfor="edit" command="show-modal" testId="open"
      dialog id="edit" class=Editor aria-label="Editor" width=200 height=100:
        input value=draft input=edit aria-label="Draft" autofocus testId="draft"
"##,
    );
    click(&mut display, "open");
    let field = display.host.find("draft").unwrap();
    let active = display.forms().active.unwrap();
    let mut draft = Draft::new(active.face.field, &active.published);
    let message = display.targets().draft(draft.edit(0..0, "River"));
    display.deliver(message, |frame, _| Ok(frame)).unwrap();
    for (dark, tint) in [(false, 0x999999), (true, 0x666666), (false, 0x999999)] {
        display.host.set_dark(dark);
        show(&mut display);
        assert_eq!(pixel(&display, 390, 390), tint);
        assert_eq!(display.host.focus(), Some(field));
        assert_eq!(display.host.field_text(field), "River");
    }
    key(&mut display, "Escape");
    assert_eq!(pixel(&display, 390, 390), 0xffffff);
    assert_eq!(display.host.focus(), display.host.find("open"));
}

#[test]
fn seeded_an_action_opens_and_closes_a_dialog() {
    let source = r##"component App:
  state name = ""
  action edit:
    showModal("sheet")
  action done:
    close("sheet")
  view:
    column align-items="start":
      button press=edit testId="edit":
        text "Edit"
      dialog id="sheet" aria-label="Edit item" background-color="#00ff00" width=200 height=120:
        input value=name aria-label="Name" testId="name" autofocus=true
        button press=done testId="done":
          text "Done"
"##;
    let mut display = open(source);
    click(&mut display, "edit");
    let host = &display.host;
    let card = host.presented().unwrap().card.unwrap();
    // The author drew this one, so it is as wide as it says.
    assert_eq!([card.x, card.y, card.w, card.h], [100, 140, 200, 120]);
    assert_eq!(pixel(&display, 290, 250), 0x00ff00);
    assert_eq!(host.focus(), host.find("name"));
    click(&mut display, "done");
    assert!(display.host.presented().unwrap().card.is_none());
}

#[test]
fn seeded_every_way_to_close_a_dialog_tells_the_app_once() {
    let source = r##"component App:
  state closes = 0
  action done:
    close("sheet")
  action closed:
    closes = closes + 1
  view:
    column align-items="start":
      button commandfor="sheet" command="show-modal" testId="edit":
        text "Edit"
      text `${closes}` testId="told"
      dialog id="sheet" aria-label="Edit item" close=closed:
        button press=done testId="action":
          text "Action"
        button commandfor="sheet" command="close" testId="command":
          text "Command"
"##;
    let mut display = open(source);
    for (count, way) in ["action", "command", "Escape"].into_iter().enumerate() {
        click(&mut display, "edit");
        match way {
            "Escape" => key(&mut display, way),
            name => click(&mut display, name),
        }
        let told = display.host.text("told");
        assert_eq!(told, Some((count + 1).to_string()), "{way}");
    }
}

const ENTERED: &str = r##"component App:
  action ask:
    showModal("ask")
    focus("second")
  action after:
    focus("other")
    showModal("ask")
  action leave:
    close("ask")
    focus("other")
  action inside:
    close("ask")
    focus("second")
  action behind:
    focus("other")
  action idle:
    showModal("ask")
    focus("idle")
  view:
    column align-items="start":
      button press=ask testId="open":
        text "Ask"
      button press=after testId="after":
        text "After"
      button id="other" testId="other":
        text "Other"
      button press=idle testId="none":
        text "None"
      dialog id="ask" aria-label="Ask":
        button commandfor="ask" command="close" testId="first":
          text "First"
        button commandfor="ask" command="close" id="second" testId="second":
          text "Second"
        button press=leave testId="leave":
          text "Leave"
        button press=inside testId="inside":
          text "Inside"
        button press=behind testId="behind":
          text "Behind"
        button id="idle" disabled=true:
          text "Idle"
"##;

#[test]
fn seeded_an_action_chooses_the_focus_in_the_dialog_it_opens() {
    let mut display = open(ENTERED);
    for (press, focused, back) in [
        ("open", "second", "open"),
        ("after", "first", "other"),
        ("none", "first", "none"),
    ] {
        click(&mut display, press);
        assert_eq!(display.host.focus(), display.host.find(focused), "{press}");
        key(&mut display, "Escape");
        assert_eq!(display.host.focus(), display.host.find(back), "{press}");
    }
    // An action can also close the dialog and choose the focus on the page.
    click(&mut display, "open");
    click(&mut display, "leave");
    assert_eq!(display.host.focus(), display.host.find("other"));
    // What is behind an open dialog, or in a closed one, cannot take the focus.
    click(&mut display, "open");
    click(&mut display, "behind");
    assert_eq!(display.host.focus(), display.host.find("behind"));
    click(&mut display, "inside");
    assert_eq!(display.host.focus(), display.host.find("open"));
}

#[test]
fn seeded_a_dialog_leaves_the_page_behind_it_where_it_was() {
    let mut display = open(
        r##"component App:
  action ask:
    showModal("ask")
    focus("ask")
  view:
    column align-items="start":
      button commandfor="ask" command="show-modal" testId="open" height=30:
        text "Open"
      button press=ask testId="again" height=30:
        text "Ask"
      scroll height=100 width=200:
        column:
          dialog id="ask" aria-label="Ask":
            button testId="first":
              text "First"
            button testId="second":
              text "Second"
          box height=290 flex-shrink=0
          button commandfor="ask" command="show-modal" testId="partly" height=30 flex-shrink=0:
            text "Partly shown"
          box height=600 flex-shrink=0
"##,
    );
    let offset =
        |display: &Display<Standard>| display.host.presented().unwrap().scrollers[0].offset;
    send(&mut display, Input::Wheel(100, 110, 300.));
    assert_eq!(offset(&display), 300.);
    click(&mut display, "open");
    assert_eq!(display.host.focus(), display.host.find("first"));
    key(&mut display, "Tab");
    assert_eq!(display.host.focus(), display.host.find("second"));
    key(&mut display, "Escape");
    click(&mut display, "again");
    key(&mut display, "Escape");
    assert_eq!(offset(&display), 300.);
    click(&mut display, "partly");
    assert_eq!(display.host.focus(), display.host.find("first"));
    key(&mut display, "Escape");
    assert_eq!(display.host.focus(), display.host.find("partly"));
    assert_eq!(offset(&display), 300.);
}

#[test]
fn seeded_a_dialog_shows_the_field_it_focuses() {
    let mut display = open(
        r##"component App:
  view:
    column align-items="start":
      button commandfor="form" command="show-modal" testId="open":
        text "Open"
      dialog id="form" aria-label="Form":
        scroll height=60 width=200:
          column:
            box height=300 flex-shrink=0
            input autofocus testId="name" aria-label="Name" width=100 height=30
"##,
    );
    click(&mut display, "open");
    assert_eq!(display.host.focus(), display.host.find("name"));
    let shown = display.host.presented().unwrap();
    assert_eq!(shown.scrollers[0].offset, 270.);
}

#[test]
fn seeded_a_dialog_keeps_its_choices_and_menu_items_when_its_page_locks() {
    let source = r##"component App:
  state locked = false
  state size = "s"
  action lock:
    locked = true
  action pick(v: string):
    size = v
  view:
    column inert=locked:
      button commandfor="draft" command="show-modal" testId="open":
        text "Open"
      dialog id="draft" aria-label="Draft":
        button press=lock testId="lock":
          text "Lock"
        select value=size change=pick aria-label="Size" testId="size":
          option "Small" value="s"
          option "Large" value="l"
          option "Huge" value="h" inert=true
        button -exact-menu="file" commandfor="draft" command="close" testId="done":
          text "Done"
"##;
    let mut display = open(source);
    click(&mut display, "open");
    click(&mut display, "lock");
    let select = display.host.find("size").unwrap();
    let choices = display.host.choices(select).unwrap();
    let enabled: Vec<_> = choices.options.iter().map(|c| c.enabled).collect();
    assert_eq!(enabled, [true, true, false]);
    display.host.choose(select, &choices.options[1]).unwrap();
    show(&mut display);
    assert_eq!(display.host.choices(select).unwrap().selected, Some(1));
    let done = display.host.bar()[0].row.clone();
    assert!(done.enabled);
    display
        .host
        .press_placed(done.node, done.generation)
        .unwrap();
    show(&mut display);
    assert!(display.host.presented().unwrap().card.is_none());
}

#[test]
fn a_dialog_that_opens_over_an_inert_page_has_its_menu_item_and_a_usable_focus() {
    let source = r##"component App:
  view:
    column:
      button commandfor="draft" command="show-modal" testId="open":
        text "Open"
      column inert=true:
        dialog id="draft" aria-label="Draft":
          column inert=true:
            button "Locked" commandfor="draft" command="close"
          button "Close" commandfor="draft" command="close" testId="close"
          button -exact-menu="file" commandfor="draft" command="close" testId="done":
            text "Done"
"##;
    let mut display = open(source);
    for _ in 0..2 {
        assert!(display.host.bar().is_empty());
        click(&mut display, "open");
        assert_eq!(display.host.focus(), display.host.find("close"));
        assert!(display.host.bar()[0].row.enabled);
        click(&mut display, "close");
    }
}

const ORDERS: &str = r##"component App:
  state orders: string[8] = ["A12", "B34"]
  state pending: string? = none
  state confirmed = false
  state follows = false
  state kept = false
  state closes = ""
  derive target = match pending { case some(id) => id, case none => "" }
  action ask(id: string):
    pending = some(id)
    confirmed = false
  action confirm:
    confirmed = true
  action other:
    pending = some("B34")
  action follow:
    follows = true
  action keep:
    if kept:
      kept = false
      preventDefault()
  action hold:
    kept = true
  action arrive:
    orders = orders.filter(id => id != "A12")
  action dismiss:
    pending = none
  action finish:
    closes = `${closes}${target};`
    if confirmed && orders.includes(target):
      orders = orders.filter(id => id != target)
    confirmed = false
    if follows:
      follows = false
      pending = some("B34")
  view:
    column align-items="start":
      row:
        for id in orders key=id:
          button press=ask(id) testId=`ask-${id}`:
            text id
      text `${orders.length}` testId="left"
      text closes testId="closes"
      dialog id="remove" bind=pending close=finish cancel=keep aria-label="Remove":
        text target testId="target"
        button press=other testId="other":
          text "Other"
        button press=follow testId="follow":
          text "Follow"
        button press=hold testId="hold":
          text "Hold"
        button press=arrive testId="arrive":
          text "Arrive"
        button press=dismiss testId="dismiss":
          text "Dismiss"
        button commandfor="remove" command="close" testId="cancel":
          text "Cancel"
        button commandfor="remove" command="close" press=confirm testId="confirm":
          text "Remove"
"##;

fn told(display: &Display<Standard>, open: bool, target: &str, closes: &str, left: &str) {
    let text = |name| display.host.text(name).unwrap_or_default();
    let card = display.host.presented().unwrap().card.is_some();
    let seen = (card, text("target"), text("closes"), text("left"));
    assert_eq!(seen, (open, target.into(), closes.into(), left.into()));
}

#[test]
fn seeded_only_a_cancel_button_or_escape_runs_the_cancel_action() {
    let mut display = open(
        r#"component App:
  state log = ""
  action save:
    log = `${log}S`
  action leave:
    log = `${log}C`
  action finish:
    close("edit")
  view:
    column:
      text log testId="log"
      button "Open" commandfor="edit" command="show-modal" testId="open"
      dialog id="edit" role="alertdialog" aria-label="Rename":
        input aria-label="Name" submit=finish autofocus
        button "Save" press=save commandfor="edit" command="close" testId="save"
        button "Keep name" press=leave -exact-button-role="cancel" commandfor="edit" command="close" testId="keep"
"#,
    );
    for (action, expected) in [
        ("keep", "C"),
        ("Escape", "CC"),
        ("save", "CCS"),
        ("submit", "CCS"),
    ] {
        click(&mut display, "open");
        match action {
            "Escape" => key(&mut display, action),
            "submit" => {
                let field = display.forms().active.unwrap().face.field;
                display.host.submit(field.node).unwrap();
                show(&mut display);
            }
            _ => click(&mut display, action),
        }
        assert_eq!(
            display.host.text("log").as_deref(),
            Some(expected),
            "{action}"
        );
        assert_eq!(display.host.focus(), display.host.find("open"), "{action}");
    }
}

#[test]
fn seeded_an_item_opens_its_dialog_and_every_close_clears_it_once() {
    let mut display = open(ORDERS);
    click(&mut display, "ask-A12");
    told(&display, true, "A12", "", "2");
    click(&mut display, "hold");
    key(&mut display, "Escape");
    told(&display, true, "A12", "", "2");
    key(&mut display, "Escape");
    told(&display, false, "", "A12;", "2");
    click(&mut display, "ask-A12");
    click(&mut display, "dismiss");
    told(&display, false, "", "A12;", "2");
    // The order goes while its question is open.
    click(&mut display, "ask-A12");
    click(&mut display, "arrive");
    click(&mut display, "confirm");
    told(&display, false, "", "A12;A12;", "1");
    click(&mut display, "ask-B34");
    click(&mut display, "confirm");
    told(&display, false, "", "A12;A12;B34;", "0");
}

#[test]
fn seeded_another_item_opens_the_dialog_anew() {
    let mut display = open(ORDERS);
    click(&mut display, "ask-A12");
    let first = display.host.focus();
    click(&mut display, "other");
    // The focus does not stay where the last question left it.
    told(&display, true, "B34", "", "2");
    assert_eq!(display.host.focus(), first);
    click(&mut display, "cancel");
    told(&display, false, "", "B34;", "2");
    assert_eq!(display.host.focus(), display.host.find("ask-A12"));

    // The close action asks the next question.
    click(&mut display, "ask-A12");
    click(&mut display, "follow");
    click(&mut display, "confirm");
    told(&display, true, "B34", "B34;A12;", "1");
    assert_eq!(display.host.focus(), first);
    click(&mut display, "cancel");
    told(&display, false, "", "B34;A12;B34;", "1");
}

/// What has the focus, by its label or text.
fn focused(display: &Display<Standard>) -> String {
    let host = &display.host;
    let name = host.focus().and_then(|node| host.snapshot().name(node));
    name.unwrap_or_else(|| "nothing".into())
}

fn walk(display: &mut Display<Standard>, steps: &[(&'static str, &str)]) {
    for (at, &(chord, name)) in steps.iter().enumerate() {
        let key = chord.strip_prefix("shift+");
        let held = Held {
            shift: key.is_some(),
            ..Held::default()
        };
        send(display, Input::Stroke(key.unwrap_or(chord), held, false));
        show(display);
        assert_eq!(focused(display), name, "step {at}: {chord}");
    }
}

const ROWS: &str = r##"component App:
  state rows = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
  state pending: number? = none
  state held = false
  derive target = match pending { case some(row) => row, case none => 0 }
  action ask(row: number):
    pending = some(row)
  action remove:
    rows = rows.filter(row => row != target)
    close("confirm")
  action early:
    rows = rows.filter(row => row != target && row != 4)
  action hold:
    held = true
  view:
    column align-items="start":
      for row in rows key=row:
        row:
          text `Row ${row}`
          button `Delete ${row}` press=ask(row) disabled=(held && row == 2)
      dialog id="confirm" bind=pending aria-label="Delete the row?":
        button "Remove" press=remove
        button "Early" press=early
        button "Hold" press=hold
"##;

#[test]
fn seeded_tab_goes_on_from_a_row_that_its_dialog_deleted() {
    let mut display = open(ROWS);
    let reach = |display: &mut Display<Standard>, name: &str| {
        for _ in 0..10 {
            key(display, "Tab");
            if focused(display) == name {
                return;
            }
        }
        panic!("Tab does not reach {name}");
    };
    reach(&mut display, "Delete 5");
    walk(
        &mut display,
        &[
            ("Enter", "Remove"),
            ("Enter", "nothing"),
            ("Tab", "Delete 6"),
            // The row before it goes too, while the dialog is open.
            ("Enter", "Remove"),
            ("Tab", "Early"),
            ("Enter", "Early"),
            ("Escape", "nothing"),
            ("shift+Tab", "Delete 3"),
            ("shift+Tab", "Delete 2"),
            ("shift+Tab", "Delete 1"),
            ("shift+Tab", "Delete 10"),
            ("Enter", "Remove"),
            ("Enter", "nothing"),
            // Nothing follows the last row, so Tab goes around.
            ("Tab", "Delete 1"),
            // An opener that is off cannot take the focus back, and keeps its place.
            ("Tab", "Delete 2"),
            ("Enter", "Remove"),
            ("shift+Tab", "Hold"),
            ("Enter", "Hold"),
            ("Escape", "nothing"),
            ("Tab", "Delete 3"),
        ],
    );
}

#[test]
fn seeded_a_control_that_cannot_keep_the_focus_leaves_its_place_to_tab() {
    let mut display = open(
        r##"component App:
  state off = ""
  action turn(name: string):
    off = name
  view:
    column align-items="start":
      button "First"
      box inert=(off == "inert"):
        button "Inert" press=turn("inert")
      button "Second"
      button "Disabled" press=turn("disabled") disabled=(off == "disabled")
      button "Third"
      column display=(off == "gone" ? "none" : "flex"):
        button "Gone" press=turn("gone")
      button "Last"
"##,
    );
    walk(
        &mut display,
        &[
            ("Tab", "First"),
            ("Tab", "Inert"),
            ("Enter", "nothing"),
            ("Tab", "Second"),
            ("Tab", "Disabled"),
            ("Enter", "nothing"),
            ("shift+Tab", "Second"),
            ("Tab", "Third"),
            ("Tab", "Gone"),
            ("Enter", "nothing"),
            ("Tab", "Last"),
        ],
    );
    // A press on the page itself starts Tab at the top again.
    walk(&mut display, &[("shift+Tab", "Third")]);
    press(&mut display, 390, 390);
    walk(&mut display, &[("Tab", "First")]);
}

#[test]
fn seeded_a_toolbar_button_that_its_dialog_removes_gives_its_neighbour_the_focus() {
    let mut display = open(
        r##"component App:
  state tools: string[4] = ["Bold", "Italic", "Underline", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action remove:
    tools = tools.filter(tool => some(tool) != pending)
    close("confirm")
  view:
    column:
      row role="toolbar" aria-label="Formatting":
        for tool in tools key=tool:
          button tool press=ask(tool)
      dialog id="confirm" bind=pending aria-label="Remove this tool?":
        button "Remove" press=remove
        button "Keep" commandfor="confirm" command="close"
"##,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Bold"),
            ("ArrowRight", "Italic"),
            ("Enter", "Remove"),
            ("Enter", "Underline"),
            ("ArrowRight", "Code"),
            ("Enter", "Remove"),
            ("Enter", "Underline"),
        ],
    );
}

#[test]
fn seeded_another_page_starts_tab_at_its_top() {
    let mut display = open(
        r##"routes nav:
  home "/" Home:
    item "/item/:id" Item
component App:
  view:
    column align-items="start":
      button "Menu"
      button "Search"
      outlet
component Home:
  action enter:
    nav = push(nav, "/item/1")
  view:
    button "Open" press=enter
component Item(id: string):
  state off = false
  action turn:
    off = true
  action next:
    nav = replace(nav, "/item/2")
  view:
    column align-items="start":
      text id
      button "Off" press=turn disabled=off
      button "Next" press=next
      button "Below"
"##,
    );
    walk(
        &mut display,
        &[
            ("Tab", "Menu"),
            ("Tab", "Search"),
            ("Tab", "Open"),
            // The page below keeps the focus, and its button has no name there.
            ("Enter", ""),
            ("Tab", "Off"),
            // The same page goes on from the place.
            ("Enter", "nothing"),
            ("Tab", "Next"),
            ("Enter", "nothing"),
            ("Tab", "Menu"),
            ("Tab", "Search"),
            ("Tab", "Off"),
            ("Enter", "nothing"),
            ("Tab", "Next"),
            ("BrowserBack", "nothing"),
            ("Tab", "Menu"),
        ],
    );
}

const DRAWER: &str = r##"component App:
  view:
    column background-color="#fff" height="100%":
      view width=200 height=80 background-color="#000"
      button "Open" command="show-modal" commandfor="drawer" testId="open"
      dialog id="drawer" aria-label="Drawer" background-color="#fff" padding=24 width=200 height=100 closedby="any":
        ::backdrop:
          background-color="#00000066"
          backdrop-filter="blur(8px)"
        text "Hello"
"##;

#[cfg(windows)]
#[test]
#[ignore = "requires desktop composition and transparency effects, with battery saver off"]
fn directwrite_blurs_the_page_under_the_tint() {
    check_blur(painted(DRAWER, 96));
}

#[test]
fn seeded_blur_softens_the_page_before_the_dialog_is_drawn() {
    #[cfg(not(windows))]
    check_blur(open(DRAWER));
    let mut flat = open(&DRAWER.replace("8px", "0px"));
    click(&mut flat, "open");
    assert_eq!(pixel(&flat, 199, 40), 0);
    assert_eq!(pixel(&flat, 200, 40), 0x999999);
}

fn check_blur(mut display: Display<Standard>) {
    click(&mut display, "open");
    let red = |x| pixel(&display, x, 40) >> 16;
    assert_eq!((red(100), red(300)), (0, 153));
    let edge = (red(199), red(200));
    eprintln!("Red across the tinted edge {edge:?}");
    assert!(edge.0 > 50 && edge.0 < edge.1 && edge.1 < 103, "{edge:?}");
    let card = display.host.presented().unwrap().card.unwrap();
    assert_eq!(pixel(&display, card.x + 12, card.y + 12), 0xffffff);
    press(&mut display, 2, 2);
    assert_eq!(pixel(&display, 200, 40), 0xffffff);
}

#[test]
fn only_a_positive_backdrop_blur_needs_the_standard_runner() {
    use exact_windows_api::{admit, App, Runner};
    let runner =
        |source: &str| admit(&contract::compile(source).unwrap(), &App::default()).unwrap();
    assert_eq!(runner(DRAWER), Runner::Standard);
    assert_eq!(runner(&DRAWER.replace("8px", "0px")), Runner::Plain);
    assert_eq!(
        runner(&DRAWER.replace(r#"backdrop-filter="blur(8px)""#, "")),
        Runner::Plain
    );
}

#[test]
fn effects_changes_repaint_only_an_open_blurred_dialog() {
    fn frames(display: &mut Display<Standard>) -> usize {
        let mut count = 0;
        let message = display.targets().capture(Input::EffectsChanged);
        display
            .deliver(message, |frame, _| {
                count += 1;
                Ok(frame)
            })
            .unwrap();
        count
    }
    let mut display = open(&format!(
        r#"{DRAWER}
      button "Flat" command="show-modal" commandfor="flat" testId="flat"
      dialog id="flat" aria-label="Flat":
        ::backdrop:
          background-color="red"
          backdrop-filter="blur(0px)"
        text "Flat"
"#
    ));
    assert_eq!(frames(&mut display), 0);
    click(&mut display, "open");
    assert_eq!(frames(&mut display), 1);
    key(&mut display, "Escape");
    assert_eq!(frames(&mut display), 0);

    click(&mut display, "flat");
    assert_eq!(frames(&mut display), 0);
}

#[test]
fn an_alert_button_reports_the_mouse_and_lock_keys() {
    let source = ALERT.replace("action keep:", "action keep(e: MouseEvent):").replace(
        r#"chosen = "keep""#,
        r#"chosen = `${e.pointerType} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")}`"#,
    );
    let mut display = open(&source);
    click(&mut display, "open");
    let (x, y) = middle(&display, "keep");
    let held = Held {
        locks: exact_core_plan::CAPS_LOCK | exact_core_plan::NUM_LOCK,
        ..Held::NONE
    };
    send(&mut display, Input::MouseDown(x, y, held));
    send(&mut display, Input::MouseUp(x, y, held));
    assert_eq!(
        display.host.text("told").unwrap(),
        "mouse true true, closed"
    );
}
