//! An app runs without a host whatever it uses that only a host shows or performs.
use super::*;

const COLD: &str = "test \"starts\":\n  expect text \"out\" == \"cold\"\n";

/// An app with these lines in its view, and with these top-level and component declarations.
fn app([top, declarations, view]: [&str; 3]) -> String {
    let lines = view.lines().map(|line| format!("      {line}\n"));
    format!(
        "{top}component App:\n  state hot = false\n  state value = \"\"\n  action flip:\n    hot = !hot\n{declarations}  view:\n    column:\n{}      text (hot ? \"hot\" : \"cold\") testId=\"out\"\n",
        String::from_iter(lines)
    )
}

fn passes(source: &str, tests: &str) {
    let outcome = run_fixture(source, tests);
    let count = tests.matches("test \"").count();
    let all = format!("{count} tests, 0 failed");
    assert_eq!(outcome.text, all, "{source}\n{:#}", outcome.result["tests"]);
}

fn unknown(source: &str, tests: &str) -> String {
    let outcome = run_fixture(source, tests);
    let said = outcome.result["tests"][0]["unknown"].as_str();
    said.unwrap_or_else(|| panic!("{:#}", outcome.result))
        .to_owned()
}

fn pressed(body: &str) -> [String; 2] {
    let declarations = format!("  action act:\n    {body}\n    hot = true\n");
    let view = "button \"Act\" press=act testId=\"act\"\ninput id=\"file\" type=\"file\" aria-label=\"File\"\ntextarea id=\"field\" value=\"abc\" aria-label=\"Field\"";
    [declarations, view.into()]
}

const FILTER: &str = r##"svg width=9 height=9:
  defs:
    filter id="s" x="-60%" y="-60%" color-interpolation-filters="sRGB":
      feFlood flood-color="#ff0000" flood-opacity=0.5
  path d="M0 0h9v9z" filter="url(#s)""##;

/// Declarations and view lines that an app writes and only a host answers.
const SHOWN: [[&str; 3]; 15] = [
    ["", "", "column visibility=(hot ? \"hidden\" : \"visible\"):\n  text \"x\""],
    ["", "", "textarea value=\"\" aria-label=\"Note\" field-sizing=\"content\""],
    ["", "", FILTER],
    ["", "", "column popover=\"auto\" toggle=flip:\n  text \"x\""],
    ["", "", "input value=value aria-label=\"Name\" beforeinput=flip"],
    ["", "", "audio \"https://a.test/a.mp3\" playing=flip"],
    ["", "", "audio \"https://a.test/b.mp3\" waiting=flip"],
    ["", "", "column drop=flip:\n  text \"x\""],
    ["", "", "column position=\"absolute\" top=\"50%\":\n  text \"x\""],
    ["", "", "column flex=1:\n  column height=\"50%\":\n    text \"x\""],
    ["", "  state n = 3\n  derive wide = `${n * 10}px`\n", "if !hot:\n  column width=wide display=\"grid\" grid-template-columns=`${wide} 1fr`:\n    text \"x\""],
    ["atom rank link=\"rank:\"\n", "  derive faces = [AtomFace(source=\"[1](rank:key)\", label=\"1\", icon=\"\", title=\"\", color=\"\", backgroundColor=\"\", direction=\"\", ariaLabel=\"\")]\n", "text \"Food [1](rank:key)\" markup=\"markdown\" atoms=\"rank\" atomFaces=faces"],
    ["", "  derive ids = [\"a\", \"b\"]\n", "list virtualized=true height=200 estimated-item-height=20 keep-mounted=[\"a\"]:\n  for id in ids key=id:\n    text id"],
    ["style Calm:\n  opacity=1\n  when env.reducedMotion:\n    opacity=0.5\n\n", "", "column style=Calm:\n  text \"x\""],
    ["", "", "column position=\"absolute\" position-try-fallbacks=\"flip-block\" id=\"p\" popover=\"auto\" position-area=\"bottom\":\n  text \"x\""],
];

/// Commands that ask a host for something.
const ASKED: [&str; 4] = [
    "showPicker(\"file\")",
    "saveFile(\"n\", text=\"t\", suggestedName=\"a.md\")",
    "startTrace_EXPERIMENTAL()\n    stopTrace_EXPERIMENTAL()",
    "let at = rangeFrame(\"field\", 0, 1)",
];

#[test]
fn an_app_starts_with_each_construct_that_only_a_host_answers() {
    for parts in SHOWN {
        passes(&app(parts), COLD);
    }
    for body in ASKED {
        let [declarations, view] = pressed(body);
        let tests = "test \"runs the action\":\n  tap \"act\"\n  expect text \"out\" == \"hot\"\n";
        passes(&app(["", &declarations, &view]), tests);
    }
}

/// An app without state takes a shorter way to its first screen.
#[test]
fn an_app_without_state_starts_beside_a_style_that_only_a_host_applies() {
    let source =
        "component App:\n  view:\n    column break-inside=\"avoid\":\n      text \"Ready\"\n";
    passes(source, "test \"starts\":\n  expect no failures\n");
}

/// The core reads the style but not this value of it.
#[test]
fn a_value_that_only_a_host_reads_leaves_the_style_at_its_initial_value() {
    for style in [
        "align-self=\"self-start\"",
        "row-gap=\"10vw\"",
        "grid-column=\"side\"",
    ] {
        let column = format!("column {style} testId=\"box\":");
        for view in [
            format!("{column}\n  text \"x\""),
            format!("if !hot:\n  {column}\n    text \"x\""),
            format!("for id in ids key=id:\n  {column}\n    text id"),
        ] {
            let source = app(["", "  derive ids = [\"a\"]\n", &view]);
            passes(&source, COLD);
            let name = style.split('=').next().unwrap();
            let tests = "test \"measures\":\n  expect layout \"box\" height == 1\n";
            let said = unknown(&source, tests);
            assert!(
                said.contains(&format!("`{name}` (app.contract:")),
                "{view}: {said}"
            );
        }
    }
}

/// The value comes from state, so only the running app shows whether the core can read it.
#[test]
fn a_value_from_state_that_the_core_cannot_read_stops_neither_the_launch_nor_a_press() {
    for (style, good, bad) in [
        ("row-gap", "4px", "10vw"),
        ("background-color", "#ff0000", "none of these"),
        ("rotate", "20deg", "none of these"),
    ] {
        let column = format!("column {style}=now testId=\"box\":");
        for view in [
            format!("{column}\n  text \"x\""),
            format!("if value == \"\":\n  {column}\n    text \"x\""),
            format!("for id in ids key=id:\n  {column}\n    text id"),
        ] {
            for first in [good, bad] {
                let declarations = format!("  state head = \"\"\n  state tail = \"{first}\"\n  derive now = `${{head}}${{tail}}`\n  derive ids = [\"a\"]\n  action good:\n    tail = \"{good}\"\n    hot = false\n  action bad:\n    tail = \"{bad}\"\n    hot = true\n");
                let buttons = "button \"Good\" press=good\nbutton \"Bad\" press=bad\n";
                let source = app(["", &declarations, &format!("{buttons}{view}")]);
                let read = "  tap \"Good\"\n  expect text \"out\" == \"cold\"\n  expect layout \"box\" width == 390\n";
                let unread = "  tap \"Bad\"\n  expect text \"out\" == \"hot\"\n";
                passes(&source, &format!("test \"runs\":\n{unread}{read}"));
                let measured =
                    format!("test \"measures\":\n{unread}  expect layout \"box\" width == 390\n");
                if style == "row-gap" {
                    let said = unknown(&source, &measured);
                    assert!(said.contains("`row-gap` (app.contract:"), "{view}: {said}");
                    assert!(said.contains("cannot read its value"), "{view}: {said}");
                } else {
                    passes(&source, &measured);
                }
            }
        }
    }
}

#[test]
fn an_app_starts_with_all_of_them_together() {
    let mut whole = [String::new(), String::new(), String::new()];
    for part in SHOWN {
        for (all, one) in whole.iter_mut().zip(part) {
            all.push_str(one);
        }
        whole[2].push('\n');
    }
    let [declarations, view] = pressed(&ASKED.join("\n    "));
    whole[1] += &declarations;
    whole[2] += &view;
    let tests = "test \"runs the action\":\n  tap \"act\"\n  expect text \"out\" == \"hot\"\n";
    passes(&app([&whole[0], &whole[1], &whole[2]]), tests);
}

#[test]
fn a_mode_of_the_design_is_asked_for_and_left_to_the_host() {
    let dir = Dir::fresh().unwrap();
    let [declarations, view] = pressed("setMode(\"density\", \"compact\")");
    let files = [
        ("app.forma", "forma app\n\naxes\n  density = default | compact\n\ntheme\n  surface.page = #ffffff\n    when density = compact: #eeeeee\n".to_owned()),
        ("app.contract", app(["", &declarations, &view])),
        ("app.test.contract", "test \"runs the action\":\n  tap \"act\"\n  expect text \"out\" == \"hot\"\n".to_owned()),
    ];
    for (name, text) in files {
        std::fs::write(dir.0.join(name), text).unwrap();
    }
    let outcome = exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
}

/// `visibility` inherits, and a visible child of a hidden parent shows.
#[test]
fn a_hidden_control_takes_no_press_or_focus_and_gives_no_name() {
    let view = r#"column visibility=(hot ? "visible" : "hidden"):
  button "Save" press=flip testId="save"
  input value=value aria-label="Name" focus=flip testId="name"
  column visibility="visible":
    button "Help" press=flip testId="help"
button testId="mixed" press=flip:
  text "Send"
  text "now" visibility=(hot ? "visible" : "hidden")"#;
    let source = app(["", "", view]);
    let shown = r#"test "a visible child shows":
  tap "Help"
  expect text "out" == "hot"
  tap "Save"
  expect text "out" == "cold"

test "a hidden part is not in the name":
  expect name "mixed" == "Send"
  tap "help"
  expect name "mixed" == "Send now"
"#;
    passes(&source, shown);
    for (step, said) in [
        ("tap \"Save\"", "Save"),
        ("tap \"save\"", "refused"),
        ("tap \"name\"", "refused"),
        ("type \"name\" \"Ada\"", "refused"),
        ("expect name \"save\" == \"Save\"", "save"),
    ] {
        let tests = format!("test \"refuses\":\n  {step}\n");
        let outcome = run_fixture(&source, &tests);
        let rows = failures(&outcome);
        assert!(
            outcome.text == "1 tests, 1 failed" && format!("{rows:?}").contains(said),
            "{step}: {} {rows:?}",
            outcome.text
        );
    }
}

#[test]
fn a_handler_that_stops_an_event_keeps_it_from_the_elements_around_it() {
    let source = r#"component App:
  state log = ""
  action outer(e: FocusEvent):
    log = `${log}outer:${e.target};`
  action inner(e: FocusEvent):
    stopPropagation()
    log = `${log}inner:${e.target};`
  action key(name: string, e: KeyboardEvent):
    log = `${log}outer:${name};`
  action stop(name: string, e: KeyboardEvent):
    stopPropagation()
    log = `${log}inner:${name};`
  view:
    column focusin=outer keydown=key:
      input id="free" value="" aria-label="Free" testId="free"
      column focusin=inner keydown=stop:
        input id="held" value="" aria-label="Held" testId="held"
      text log testId="log"
"#;
    let tests = r#"test "an event reaches the outer element":
  tap "free"
  type "free" key "a"
  expect text "log" == "outer:free;outer:a;"

test "a stopped event does not":
  tap "held"
  type "held" key "a"
  expect text "log" == "inner:held;inner:a;"
"#;
    passes(source, tests);
}

#[test]
fn a_handler_that_stops_focusout_keeps_it_from_the_elements_around_it() {
    let source = r#"component App:
  state log = ""
  action outer(e: FocusEvent):
    log = `${log}outer:${e.target};`
  action inner(e: FocusEvent):
    stopPropagation()
    log = `${log}inner:${e.target};`
  view:
    column focusout=outer:
      input id="free" value="" aria-label="Free" testId="free"
      column focusout=inner:
        input id="held" value="" aria-label="Held" testId="held"
      text log testId="log"
"#;
    let tests = r#"test "leaves both fields":
  tap "free"
  tap "held"
  expect text "log" == "outer:free;"
  tap "free"
  expect text "log" == "outer:free;inner:held;"
"#;
    passes(source, tests);
}

#[test]
fn a_focus_event_names_the_other_element_and_whether_it_is_inside() {
    let source = r#"component App:
  state log = ""
  action left(e: FocusEvent):
    log = `${log}-${e.target}>${e.relatedTarget ?? "none"}${e.within ? "+" : ""};`
  action entered(e: FocusEvent):
    log = `${log}+${e.target}<${e.relatedTarget ?? "none"}${e.within ? "+" : ""};`
  view:
    column:
      column focusin=entered focusout=left:
        input id="a" value="" aria-label="A" testId="a"
        input id="b" value="" aria-label="B" testId="b"
      input id="c" value="" aria-label="C" testId="c"
      text log testId="log"
"#;
    let tests = r#"test "moves inside the group and out of it":
  tap "a"
  expect text "log" == "+a<none;"
  tap "b"
  expect text "log" == "+a<none;-a>b+;+b<a+;"
  tap "c"
  expect text "log" == "+a<none;-a>b+;+b<a+;-b>c;"
"#;
    passes(source, tests);
}

/// A handler that takes only the key's name ends the route, as on iOS and macOS.
#[test]
fn a_key_goes_in_through_keycapture_and_out_through_keydown() {
    let source = r#"component App:
  state log = ""
  action first(key: string):
    log = `${log}first;`
  action second(key: string):
    log = `${log}second;`
    if key == "Escape":
      stopPropagation()
  action outer(key: string):
    log = `${log}outer;`
  action passes(key: string, e: KeyboardEvent):
    log = `${log}passes;`
  action owns(key: string):
    log = `${log}owns;`
  view:
    column keycapture=first keydown=outer:
      column keycapture=second:
        input value="" aria-label="A" keydown=passes testId="passes"
        input value="" aria-label="B" keydown=owns testId="owns"
      text log testId="log"
"#;
    let tests = r#"test "a detailed handler lets the key go on":
  tap "passes"
  type "passes" key "a"
  expect text "log" == "first;second;passes;outer;"

test "a handler of the name alone owns the key":
  tap "owns"
  type "owns" key "a"
  expect text "log" == "first;second;owns;"

test "capture can stop the key":
  tap "passes"
  type "passes" key "Escape"
  expect text "log" == "first;second;"
"#;
    passes(source, tests);
}

/// On iOS and macOS a key goes no further once its element is gone or takes no input.
#[test]
fn a_key_stops_when_its_element_is_removed_or_disabled() {
    for field in [
        "if on:\n          input value=\"\" aria-label=\"A\" keydown=off testId=\"a\"",
        "input value=\"\" aria-label=\"A\" keydown=off disabled=(!on) testId=\"a\"",
        "input value=\"\" aria-label=\"A\" keydown=off inert=(!on) testId=\"a\"",
    ] {
        let source = format!("component App:\n  state on = true\n  state log = \"\"\n  action off(key: string, e: KeyboardEvent):\n    on = key != \"x\"\n    log = `${{log}}inner;`\n  action outer(key: string):\n    log = `${{log}}outer;`\n  view:\n    column:\n      column keydown=outer:\n        {field}\n      text log testId=\"log\"\n");
        passes(&source, "test \"goes on\":\n  tap \"a\"\n  type \"a\" key \"b\"\n  expect text \"log\" == \"inner;outer;\"\n\ntest \"stops\":\n  tap \"a\"\n  type \"a\" key \"x\"\n  expect text \"log\" == \"inner;\"\n");
    }
}

/// The event names both states. Opening an open popover sends none.
#[test]
fn a_popover_sends_toggle_when_the_test_opens_and_closes_it() {
    let source = r#"component App:
  state log = ""
  action menu(e: ToggleEvent):
    log = `${log}menu:${e.oldState}-${e.newState};`
  action panel(e: ToggleEvent):
    log = `${log}panel:${e.oldState}-${e.newState};`
  action open:
    showPopover("panel")
  action shut:
    hidePopover("panel")
  view:
    column:
      button "Menu" popovertarget="menu" testId="menu-button"
      column id="menu" role="menu" popover="auto" toggle=menu:
        button "Pick" press=shut
      button "Panel" popovertarget="panel" testId="panel-button"
      button "Close" popovertarget="panel" popovertargetaction="hide" testId="close"
      button "Open" press=open testId="open"
      button "Shut" press=shut testId="shut"
      column id="panel" popover="auto" toggle=panel:
        text "x"
      text log testId="log"
"#;
    let tests = r#"test "a button switches its menu":
  tap "menu-button"
  expect text "log" == "menu:closed-open;"
  tap "menu-button"
  expect text "log" == "menu:closed-open;menu:open-closed;"

test "opening a panel closes the menu":
  tap "menu-button"
  tap "panel-button"
  expect text "log" == "menu:closed-open;menu:open-closed;panel:closed-open;"
  tap "close"
  tap "close"
  expect text "log" == "menu:closed-open;menu:open-closed;panel:closed-open;panel:open-closed;"

test "a command opens and closes a panel once":
  tap "open"
  tap "open"
  tap "shut"
  tap "shut"
  expect text "log" == "panel:closed-open;panel:open-closed;"
"#;
    passes(source, tests);
}

/// The press that would open a popover can remove it or the button, and an inert popover
/// takes no command.
#[test]
fn a_button_opens_only_a_popover_that_it_still_has() {
    for button in [
        "popovertarget=\"p\"",
        "commandfor=\"p\" command=\"show-popover\"",
    ] {
        let source = |popover: &str, view: &str| {
            format!("component App:\n  state log = \"none\"\n  state shows = true\n  state again = false\n  action note(e: ToggleEvent):\n    log = e.newState\n  action drop:\n    shows = false\n    again = true\n  view:\n    column:\n      text log testId=\"log\"\n      column id=\"p\" popover=\"auto\" toggle=note {popover}:\n        text \"x\"\n{view}")
        };
        let bare = format!("      button \"Open\" {button}\n");
        let quiet = "test \"opens nothing\":\n  tap \"Open\"\n  expect text \"log\" == \"none\"\n";
        passes(
            &source("", &bare),
            "test \"opens\":\n  tap \"Open\"\n  expect text \"log\" == \"open\"\n",
        );
        let outcome = run_fixture(&source("inert=true", &bare), quiet);
        assert_eq!(outcome.text, "1 tests, 1 failed", "{:#}", outcome.result);
        let gone = format!("      if shows:\n        button \"Open\" {button} press=drop\n");
        passes(&source("", &gone), quiet);
    }
}

/// The words of a hidden element are hidden, also when an element inside it shows.
#[test]
fn a_hidden_wrapper_gives_a_name_only_from_its_visible_child() {
    for wrapper in [
        "column role=\"group\" aria-label=\"Secret\"",
        "text \"Secret\"",
    ] {
        let source = format!("component App:\n  state hot = false\n  action flip:\n    hot = !hot\n  view:\n    button testId=\"b\" press=flip:\n      {wrapper} visibility=\"hidden\":\n        text \"Shown\" visibility=\"visible\"\n");
        passes(
            &source,
            "test \"named\":\n  expect name \"b\" == \"Shown\"\n",
        );
    }
}

/// The step says which style it cannot measure around. A box that the style cannot move
/// is measured as before.
#[test]
fn a_box_that_an_ignored_style_can_move_has_no_known_layout() {
    let source = r#"component App:
  view:
    column width=300 align-items="flex-start":
      column width=200 height=100 overflow="hidden":
        textarea value="long" aria-label="Note" field-sizing="content" testId="note"
        text "under" testId="under"
      column width=50 height=20 testId="after"
"#;
    let tests = |target: &str, value: &str| {
        format!("test \"measures\":\n  expect layout \"{target}\" {value}\n")
    };
    passes(source, &tests("after", "y == 100"));
    for (target, value, named) in [
        ("note", "height == 1", "note"),
        ("under", "height == 1", "under"),
        ("after", "top == layout \"under\" bottom", "under"),
    ] {
        let said = unknown(source, &tests(target, value));
        let wanted = format!("line 2: `field-sizing` (app.contract:5) can change this layout, and only a host applies it. Measure {named:?} in a browser");
        assert!(said.starts_with(&wanted), "{target}: {said}");
    }
}

/// A box that a test remembers is measured like any other.
#[test]
fn a_box_that_an_ignored_style_can_move_cannot_be_remembered() {
    let source = r#"component App:
  view:
    column width=300 align-items="flex-start":
      textarea value="long" aria-label="Note" field-sizing="content" testId="note"
"#;
    let tests = "test \"remembers\":\n  remember layout \"note\" as before\n";
    let said = unknown(source, tests);
    assert!(
        said.starts_with("line 2: `field-sizing` (app.contract:4)"),
        "{said}"
    );
}

/// Only a box with a fixed size, and nothing else that decides its size, bounds the effect.
#[test]
fn a_box_bounds_an_ignored_style_only_when_its_size_is_fixed() {
    let source = |styles: &str| {
        format!("component App:\n  view:\n    column width=300 align-items=\"flex-start\":\n      column {styles} testId=\"edge\":\n        textarea value=\"long\" aria-label=\"Note\" field-sizing=\"content\"\n      column width=50 height=20 testId=\"after\"\n")
    };
    let fixed = "width=200 height=100";
    for overflow in ["hidden", "auto"] {
        let source = source(&format!("{fixed} overflow=\"{overflow}\""));
        passes(
            &source,
            "test \"measures\":\n  expect layout \"edge\" height == 100\n",
        );
        passes(
            &source,
            "test \"measures\":\n  expect layout \"after\" y == 100\n",
        );
    }
    for styles in [
        "width=200 overflow=\"hidden\"".to_owned(),
        fixed.to_owned(),
        format!("{fixed} overflow=\"clip\""),
        format!("{fixed} overflow-y=\"hidden\" overflow-x=\"clip\""),
        format!("{fixed} overflow=\"hidden\" min-height=\"min-content\""),
        format!("{fixed} overflow=\"hidden\" max-width=250"),
        format!("{fixed} overflow=\"hidden\" flex-shrink=0"),
        format!("{fixed} overflow=\"hidden\" flex-grow=1"),
        format!("{fixed} overflow=\"hidden\" align-self=\"center\""),
        format!("{fixed} overflow=\"hidden\" position=\"relative\""),
        // The box has the ignored style itself.
        format!("{fixed} overflow=\"hidden\" row-gap=\"10vw\""),
    ] {
        let said = unknown(
            &source(&styles),
            "test \"measures\":\n  expect layout \"edge\" height == 1\n",
        );
        assert!(said.contains("can change this layout"), "{styles}: {said}");
    }
    let beside = source(&format!("{fixed} overflow=\"hidden\""))
        .replace("align-items=\"flex-start\"", "align-items=\"baseline\"");
    let said = unknown(
        &beside,
        "test \"measures\":\n  expect layout \"after\" y == 1\n",
    );
    assert!(said.contains("`field-sizing`"), "{said}");
}

/// A drag starts from a point of the box, so it needs the box's place.
#[test]
fn a_drag_on_a_box_that_an_ignored_style_can_move_is_unknown() {
    let source = r#"component App:
  state moved = false
  action move(e: PointerEvent):
    moved = true
  view:
    column width=300:
      view width=50 height=20 pointermove=move testId="above"
      textarea value="long" aria-label="Note" field-sizing="content"
      view width=50 height=20 pointermove=move testId="under"
"#;
    let said = unknown(source, "test \"drags\":\n  tap \"under\" drag 0 10\n");
    assert!(
        said.contains("`field-sizing` (app.contract:8)") && said.contains("Measure \"under\""),
        "{said}"
    );
}

#[test]
fn a_refusal_gives_both_models_reasons_and_every_line() {
    let source = r#"component App:
  derive ids = ["a"]
  view:
    column:
      list virtualized=true height=200 estimated-item-height=20:
        for id in ids key=id:
          list virtualized=true height=100 estimated-item-height=20:
            for other in ids key=other:
              text other
"#;
    let outcome = run_fixture(source, "test \"starts\":\n  expect text \"out\" == \"\"\n");
    let rows = format!("{:?}", failures(&outcome));
    for said in ["With the web's rules", "With iOS's rules", "exact test web"] {
        assert!(rows.contains(said), "{said}: {rows}");
    }
    let named =
        "A test cannot run `list` (app.contract:7). Use an eager list inside a windowed row.";
    assert_eq!(rows.matches(named).count(), 2, "{rows}");
}

#[test]
fn plain_drags_scroll_the_named_port_and_deliver_its_actions() {
    let source = r#"component App:
  state top = 0
  state stops = 0
  derive ns = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11"]
  action moved(x: number, y: number):
    top = y
  action stop:
    stops = stops + 1
  view:
    column:
      scroll width=200 height=80 scroll=moved scrollend=stop testId="port":
        column width=200 height=300 flex-shrink=0
      list width=200 height=80 virtualized=true estimated-item-height=40 scrollend=stop testId="rows":
        for n in ns key=n:
          text n height=40 testId=`row-${n}`
      scroll width=100 height=60 overflow-x="auto" overflow-y="hidden" testId="strip":
        row:
          column width=200 height=50 flex-shrink=0 testId="tile"
      scroll width=100 height=60 overflow-x="auto" overflow-y="hidden" direction="rtl" testId="left":
        row:
          column width=200 height=50 flex-shrink=0 testId="end"
"#;
    passes(
        source,
        r#"test "move, clamp and return":
  clock settle
  tap "port" drag 0 -120
  expect state top == 120
  expect state stops == 1
  tap "port" drag 0 300
  expect state top == 0
  expect state stops == 2
  tap "rows" drag 0 -60
  expect state stops == 3
  expect layout "row-2" top == layout "rows" top + 20
  tap "strip" drag -40 0
  expect layout "tile" left == layout "strip" left - 40
  expect layout "end" left == layout "left" left - 100
  tap "left" drag 40 0
  expect layout "end" left == layout "left" left - 60
"#,
    );
    assert!(
        unknown(source, "test \"across\":\n  tap \"port\" drag 30 0\n").contains("needs a host")
    );
}

const TILE: &str = "  column width=200 height=300 flex-shrink=0";

fn dragged(view: &str, by: &str) -> serde_json::Value {
    let actions = "  state top = 0\n  action moved(x: number, y: number):\n    top = y\n  action panned(x: number, y: number):\n    hot = true\n";
    let test = format!("test \"drag\":\n  tap \"port\" drag {by}\n  expect state top == 60\n");
    let outcome = run_fixture(&app(["", actions, view]), &test);
    outcome.result["tests"][0].clone()
}

fn port(attributes: &str) -> String {
    format!("scroll width=200 height=80 scroll=moved {attributes} testId=\"port\":")
}

fn inside(parent: &str, view: &str) -> String {
    format!("{parent}:\n  {}", view.replace('\n', "\n  "))
}

fn needs_host(view: &str, by: &str) {
    let test = dragged(view, by);
    let said = test["unknown"].as_str().unwrap_or_default();
    assert!(said.contains("needs a host"), "{by}\n{view}\n{test:#}");
}

#[test]
fn a_drag_that_does_more_or_less_than_scroll_needs_a_host() {
    for attributes in [
        "refresh=flip",
        "scrolldragstart=flip",
        "scrolldragend=flip",
        "scrollsnapchange=flip",
        "scroll-snap-type=\"y mandatory\"",
        "overflow=\"hidden\"",
        "overflow=\"clip\"",
        "overflow=\"visible\"",
        "overflow-y=\"visible\"",
        "pointer-events=\"none\"",
        "touch-action=\"none\"",
        "pan=panned",
        "keyboardDismissMode=\"on-drag\"",
    ] {
        needs_host(&format!("{}\n{TILE}", port(attributes)), "0 -60");
    }
    let across = port("overflow-x=\"auto\" gesture=\"swipe(left)\" swipeleft=flip");
    needs_host(
        &format!("{across}\n  column width=400 height=50 flex-shrink=0"),
        "-60 0",
    );
    let plain = format!("{}\n{TILE}", port(""));
    for by in [
        "0 0",
        "0 -60 from 10 10",
        "0 -60 press 10",
        "0 -60 over 10",
        "0 -60 hold 10",
    ] {
        needs_host(&plain, by);
    }
}

#[test]
fn a_drag_that_something_else_under_the_finger_takes_needs_a_host() {
    let plain = format!("{}\n{TILE}", port(""));
    for child in ["touch-action=\"none\"", "pan=panned", "pointermove=flip"] {
        needs_host(&format!("{plain} {child}"), "0 -60");
    }
    let nested = "  scroll width=200 height=80:\n    column width=200 height=300 flex-shrink=0";
    needs_host(&format!("{}\n{nested}\n{TILE}", port("")), "0 -60");
    for parent in ["column pan=panned", "column pointerdown=flip"] {
        needs_host(&inside(parent, &plain), "0 -60");
    }
    let cover = |style: &str| {
        let boxes =
            format!("{plain}\nbox position=\"absolute\" top=0 left=0 width=200 height=80{style}");
        inside("box width=200 height=80 position=\"relative\"", &boxes)
    };
    needs_host(&cover(""), "0 -60");

    // These do not hold the finger, as in a browser.
    let strip = "  scroll width=200 height=80 overflow-x=\"auto\" overflow-y=\"hidden\":\n    row:\n      column width=400 height=50 flex-shrink=0";
    for view in [
        cover(" pointer-events=\"none\""),
        inside("column touch-action=\"none\"", &plain),
        format!("{}\n{strip}\n{TILE}", port("")),
        format!("{plain} gesture=\"swipe(left)\" swipeleft=flip"),
        format!(
            "{}\n  button \"Act\" press=flip width=200 height=80\n{TILE}",
            port("")
        ),
        format!(
            "{}\n{TILE}",
            port("overflow-x=\"hidden\" overflow-y=\"visible\"")
        ),
    ] {
        let test = dragged(&view, "0 -60");
        let ran =
            test.get("unknown").is_none() && test["failures"].as_array().is_some_and(Vec::is_empty);
        assert!(ran, "{view}\n{test:#}");
    }
}
