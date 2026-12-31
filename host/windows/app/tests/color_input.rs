//! Drive the painted colour button and replace only the system dialog (LLP 1271.002 D5).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    tree::{Action, Element, Kind, Watch},
    Display, Held, Input,
};
use exact_windows_app::Standard;
use support::*;

const PAGE: &str = r##"component App:
  state tint = "#336699"
  state other = false
  state log = ""
  action preview(value: string):
    tint = value
    log = log + " input " + value
  action save(value: string):
    log = log + " change " + value
  action write:
    tint = "#00FF00"
  action replace:
    other = !other
  view:
    column:
      if !other:
        input type="color" value=tint input=preview change=save aria-label="Accent" aria-keyshortcuts="F6" testId="tint"
      button "Write" press=write testId="write"
      button "Replace" press=replace testId="replace"
"##;

fn button(watch: &Watch, name: &str) -> Element {
    let tree = watch.tree();
    let found = tree.items.iter().find(|e| e.name == name);
    found.unwrap_or_else(|| panic!("no {name}")).clone()
}

fn asked(page: &mut Display<Standard>) -> String {
    page.host.take_colour().expect("a dialog to open").1
}

/// What the window sends when the person confirms a colour.
fn confirm(page: &mut Display<Standard>, element: &Element, value: &str) {
    let action = Action::Colour(value.into());
    let message = page.targets().act(element.id, action);
    assert!(page.deliver(message, |frame, _| Ok(frame)).unwrap());
    show(page);
}

#[test]
fn a_colour_button_opens_the_dialog_and_shows_and_reports_the_choice() {
    let mut page = open(PAGE);
    let watch = page.targets().watch();
    show(&mut page);
    let tint = button(&watch, "Accent");
    assert_eq!((tint.kind, &*tint.description), (Kind::Button, "#336699"));
    assert_eq!(tint.value, None);
    let (x, y) = middle(&page, "tint");
    assert_eq!(pixel(&page, x, y), 0x336699);

    click(&mut page, "tint");
    assert_eq!(asked(&mut page), "#336699");
    assert_eq!(page.host.focused_field(), None, "no text editor opens");
    confirm(&mut page, &tint, "#cc3366");
    let log = " input #cc3366 change #cc3366";
    assert_eq!(page.host.root_string("log"), Some(log));
    assert_eq!(pixel(&page, x, y), 0xcc3366);
    assert_eq!(button(&watch, "Accent").description, "#cc3366");

    for key in ["Enter", " ", "F6"] {
        send(&mut page, Input::Stroke(key, Held::default(), false));
        asked(&mut page);
        confirm(&mut page, &tint, "#cc3366");
    }
    let press = page.targets().act(tint.id, Action::Press);
    assert!(page.deliver(press, |frame, _| Ok(frame)).unwrap());
    asked(&mut page);
    assert_eq!(page.host.root_string("log"), Some(log), "the same colour");
}

#[test]
fn a_choice_survives_a_write_of_the_app_but_not_the_removal_of_its_button() {
    let mut page = open(PAGE);
    let watch = page.targets().watch();
    show(&mut page);
    let tint = button(&watch, "Accent");
    let (x, y) = middle(&page, "tint");
    click(&mut page, "tint");
    asked(&mut page);
    click(&mut page, "write");
    assert_eq!(pixel(&page, x, y), 0x00ff00);
    confirm(&mut page, &tint, "#cc3366");
    let log = " input #cc3366 change #cc3366";
    assert_eq!(page.host.root_string("log"), Some(log));

    click(&mut page, "tint");
    asked(&mut page);
    click(&mut page, "replace");
    click(&mut page, "replace");
    confirm(&mut page, &tint, "#112233");
    assert_eq!(page.host.root_string("log"), Some(log));
}

#[test]
fn a_choice_that_the_app_ignores_leaves_its_value() {
    let mut page = open(
        r##"component App:
  state tint = "#336699"
  state locked = true
  action save(value: string):
    if !locked:
      tint = value
  view:
    column:
      input type="color" value=tint change=save aria-label="Accent" testId="tint"
"##,
    );
    let watch = page.targets().watch();
    show(&mut page);
    let tint = button(&watch, "Accent");
    let (x, y) = middle(&page, "tint");
    confirm(&mut page, &tint, "#cc3366");
    assert_eq!(pixel(&page, x, y), 0x336699);
    assert_eq!(button(&watch, "Accent").description, "#336699");
    click(&mut page, "tint");
    assert_eq!(asked(&mut page), "#336699");
}

#[test]
fn a_choice_is_dropped_when_its_button_is_disabled_or_hidden() {
    for change in [
        "disabled=off",
        "inert=off",
        "display=(off ? \"none\" : \"flex\")",
    ] {
        let mut page = open(&format!(
            r##"component App:
  state off = false
  state log = ""
  action turn:
    off = !off
  action save(value: string):
    log = log + value
  view:
    column:
      input type="color" value="#336699" change=save aria-label="Accent" testId="tint" {change}
      button "Turn" press=turn testId="turn"
"##
        ));
        let watch = page.targets().watch();
        show(&mut page);
        let tint = button(&watch, "Accent");
        click(&mut page, "tint");
        asked(&mut page);
        click(&mut page, "turn");
        confirm(&mut page, &tint, "#cc3366");
        assert_eq!(page.host.root_string("log"), Some(""), "{change}");
        click(&mut page, "turn");
        confirm(&mut page, &tint, "#cc3366");
        assert_eq!(page.host.root_string("log"), Some("#cc3366"), "{change}");
    }
}

#[test]
fn a_colour_button_shows_black_for_a_malformed_value_and_opens_only_when_enabled() {
    let mut page = open(
        r#"component App:
  state label = ""
  state tint = "red"
  action save(value: string):
    tint = value
  view:
    column:
      input type="color" value=tint change=save readonly=true aria-label=label testId="odd"
      input type="color" disabled=true aria-label="Locked" testId="locked"
"#,
    );
    let watch = page.targets().watch();
    show(&mut page);
    let odd = button(&watch, "Choose color");
    assert_eq!(odd.description, "#000000");
    let (x, y) = middle(&page, "odd");
    assert_eq!(pixel(&page, x, y), 0);
    click(&mut page, "locked");
    assert_eq!(page.host.take_colour(), None);

    // In HTML, `readonly` does not apply to a colour.
    click(&mut page, "odd");
    asked(&mut page);
    confirm(&mut page, &odd, "#cc3366");
    assert_eq!(pixel(&page, x, y), 0xcc3366);
}

#[test]
fn the_first_control_with_autofocus_takes_the_first_focus() {
    let colour =
        r##"input type="color" value="#336699" autofocus=true aria-label="Accent" testId="tint""##;
    let field = r#"input autofocus=true aria-label="Name" testId="name""#;
    let page = |rows: &[&str]| {
        let mut page = open(&format!(
            "component App:\n  state count = 0\n  action add:\n    count = count + 1\n  view:\n    column:\n      button \"Add\" press=add testId=\"add\"\n      {}\n      text count.toString()\n",
            rows.join("\n      ")
        ));
        show(&mut page);
        page
    };
    let focus = |page: &Display<Standard>, name: &str| {
        assert!(page.host.focus().is_some());
        assert_eq!(page.host.focus(), page.host.find(name));
    };
    let mut only = page(&[colour]);
    focus(&only, "tint");
    send(&mut only, Input::Stroke("Enter", Held::default(), false));
    asked(&mut only);
    // A page that changes leaves the focus where the person put it.
    send(
        &mut only,
        Input::Stroke(
            "Tab",
            Held {
                shift: true,
                ..Held::default()
            },
            false,
        ),
    );
    focus(&only, "add");
    send(&mut only, Input::Stroke("Enter", Held::default(), false));
    focus(&only, "add");

    focus(&page(&[colour, field]), "tint");
    focus(&page(&[field, colour]), "name");
    for no in ["disabled=true", "display=\"none\"", "inert=true"] {
        let passed = colour.replace("autofocus=true", &format!("autofocus=true {no}"));
        focus(&page(&[&passed, field]), "name");
    }
    let mut late = page(&["if count > 0:", &format!("  {colour}")]);
    assert_eq!(late.host.focus(), None);
    let add = late.host.find("add").unwrap();
    late.host.press(add).unwrap();
    show(&mut late);
    focus(&late, "tint");
    late.host.set_focus(None);
    late.host.press(add).unwrap();
    show(&mut late);
    assert_eq!(late.host.focus(), None, "the same mount gets one request");
}
