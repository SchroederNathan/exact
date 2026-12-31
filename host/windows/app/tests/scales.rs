//! Boxes that transforms draw away from their layout, without motion (LLP 1271.005 D5).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{Button, Held, Input::*};
use exact_windows_app::Standard;
use support::{click, open, pixel, send};

type Display = exact_windows::Display<Standard>;

const RED: u32 = 0xff0000;
const NONE: Held = Held::NONE;

/// The rectangle that holds every red pixel: left, top, right and bottom.
fn red(display: &Display) -> Option<[i32; 4]> {
    let mut found: Option<[i32; 4]> = None;
    for (x, y) in
        (0..support::SIZE.1 as i32).flat_map(|y| (0..support::SIZE.0 as i32).map(move |x| (x, y)))
    {
        if pixel(display, x, y) == RED {
            let [l, t, r, b] = found.unwrap_or([x, y, x + 1, y + 1]);
            found = Some([l.min(x), t.min(y), r.max(x + 1), b.max(y + 1)]);
        }
    }
    found
}

fn press(display: &mut Display, x: i32, y: i32) {
    send(display, MouseDown(x, y, NONE));
    send(display, MouseUp(x, y, NONE));
}

/// A box from (100, 50) to (140, 70), and a page that logs what it hears.
fn page(style: &str) -> String {
    format!(
        r##"component App:
  state log = ""
  state n = 2
  action clear:
    log = ""
  action down(e: PointerEvent):
    log = `${{log}}down ${{e.offsetX}},${{e.offsetY}} at ${{e.clientX}},${{e.clientY}} `
  action go(e: MouseEvent):
    log = `${{log}}press ${{e.offsetX}},${{e.offsetY}} `
  action over(on: bool):
    log = `${{log}}${{on ? "in" : "out"}} `
  action set(value: number):
    n = value
  view:
    column width=400 height=400:
      button testId="box" aria-label="Box" press=go pointerdown=down hover=over position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" {style}
      text log testId="log" position="absolute" top=200 left=0
      button press=clear testId="clear" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
      for value in [0, 1, 2] key=value:
        button press=set(value) testId=`set-${{value}}` position="absolute" top=340 left=(value * 50) width=40 height=20:
          text "n"
"##
    )
}

fn heard(display: &mut Display) -> String {
    let log = display.host.text("log").unwrap_or_default();
    click(display, "clear");
    log.trim_end().to_owned()
}

#[test]
fn a_box_grows_on_one_axis_and_takes_the_pointer_where_it_shows() {
    let mut display = open(&page("scale=\"2 1\""));
    assert_eq!(red(&display), Some([80, 50, 160, 70]));
    // The half that the scale added. The offset is in the box's own units.
    // Only a mouse move enters the box. Repeat the position to test hover without a drag.
    send(&mut display, MouseDown(84, 60, NONE));
    send(&mut display, MouseMove(84, 60, NONE, Button::Down));
    send(&mut display, MouseUp(84, 60, NONE));
    assert_eq!(heard(&mut display), "down 2,10 at 84,60 in press 2,10");
    // The height is that of the layout.
    press(&mut display, 84, 48);
    press(&mut display, 84, 72);
    assert_eq!(heard(&mut display), "");
    send(&mut display, MouseMove(70, 60, NONE, Button::Up));
    send(&mut display, MouseMove(158, 60, NONE, Button::Up));
    send(&mut display, MouseMove(162, 60, NONE, Button::Up));
    assert_eq!(heard(&mut display), "in out");
}

#[test]
fn a_scale_that_follows_state_moves_the_pixels_and_the_targets() {
    let mut display = open(&page("scale=`${n} 1`"));
    let watch = display.targets().watch();
    for (n, shown) in [
        (1, Some([100, 50, 140, 70])),
        (2, Some([80, 50, 160, 70])),
        (0, None),
        (2, Some([80, 50, 160, 70])),
    ] {
        click(&mut display, &format!("set-{n}"));
        assert_eq!(red(&display), shown, "scale {n}");
        let tree = watch.tree();
        let bounds = tree
            .items
            .iter()
            .find(|e| e.name == "Box")
            .map(|e| e.bounds);
        let visible = bounds
            .filter(|r| !r.is_empty())
            .map(|r| [r.x, r.y, r.x + r.w, r.y + r.h]);
        assert_eq!(visible, shown, "reader at scale {n}");
        press(&mut display, 84, 60);
        assert_eq!(heard(&mut display).is_empty(), n != 2, "scale {n}");
        press(&mut display, 120, 60);
        assert_eq!(heard(&mut display).is_empty(), n == 0, "scale {n}");
    }
}

#[test]
fn scales_multiply_and_keep_the_offsets_of_the_inner_box() {
    let mut display = open(
        r##"component App:
  state log = ""
  action down(e: PointerEvent):
    log = `${e.offsetX},${e.offsetY}`
  view:
    column width=400 height=400:
      column testId="a" position="absolute" left=100 top=100 width=40 height=40 scale="2 1":
        column testId="b" pointerdown=down position="absolute" left=0 top=10 width=20 height=20 background-color="#ff0000" scale="1 2"
      text log testId="log" position="absolute" top=300 left=0
"##,
    );
    assert_eq!(red(&display), Some([80, 100, 120, 140]));
    press(&mut display, 90, 110);
    assert_eq!(display.host.text("log").unwrap(), "5,5");
}

#[test]
fn a_label_in_a_scaled_box_still_sets_its_checkbox() {
    let mut display = open(
        r##"component App:
  state on = false
  action flip(value: bool):
    on = value
  view:
    column width=400 height=400:
      label position="absolute" left=100 top=100 width=100 height=30 scale="3 1":
        input type="checkbox" checked=on change=flip width=16 height=16
        text "Ready"
      text `${on}` testId="on" position="absolute" top=300 left=0
"##,
    );
    press(&mut display, 290, 126);
    assert_eq!(display.host.text("on").unwrap(), "true");
}

#[test]
fn a_scaled_box_covers_the_editor_of_a_field_where_it_shows() {
    let page = |scale| {
        format!(
            r##"component App:
  view:
    column width=400 height=400:
      input testId="field" aria-label="Name" position="absolute" left=0 top=50 width=90 height=20
      column position="absolute" left=100 top=50 width=40 height=20 background-color="#ff0000" scale={scale}
"##
        )
    };
    let above = |scale| {
        let mut display = open(&page(scale));
        let field = display.host.find("field").unwrap();
        display.host.set_focus(Some(field));
        send(&mut display, Tick);
        let shown = display.host.presented().unwrap();
        let above = &shown.covers.as_ref().unwrap().above;
        above
            .iter()
            .map(|r| [r.x, r.y, r.w, r.h])
            .collect::<Vec<_>>()
    };
    assert_eq!(above("1"), [[0; 4]; 0]);
    // The blend at the edge of the box can reach one pixel further.
    assert_eq!(above("\"2 1\""), [[79, 50, 11, 20]]);
}

#[test]
fn a_transition_of_none_changes_the_box_at_once() {
    let mut display = open(
        r##"component App:
  state on = false
  action turn:
    on = !on
  view:
    column width=400 height=400:
      column transition="none" position="absolute" left=100 top=50 width=40 height=20 background-color=(on ? "#ff0000" : "#0000ff") scale=(on ? 2 : 1)
      button press=turn testId="turn" position="absolute" top=300 left=0 width=40 height=20:
        text "x"
"##,
    );
    assert_eq!(red(&display), None);
    click(&mut display, "turn");
    assert_eq!(red(&display), Some([80, 40, 160, 80]));
}

#[test]
fn a_drawing_fills_its_scaled_box() {
    for (scale, left, right) in [(1.25, 105, 145), (1.5, 102, 150), (2., 96, 160)] {
        let display = open(&format!(
            r##"component App:
  view:
    column width=400 height=400:
      svg viewBox="0 0 40 20" position="absolute" left=100 top=50 width=40 height=20 scale="{scale} 1":
        rect x=8 width=32 height=20 fill="#ff0000"
"##,
        ));
        assert_eq!(red(&display), Some([left, 50, right, 70]), "scale {scale}");
    }
}

#[test]
fn a_picture_fills_its_scaled_box() {
    let page = |scale| {
        let display = open(&format!(
            r##"component App:
  view:
    column width=400 height=400:
      image "assets/sample.png" alt="Sample" position="absolute" left=100 top=50 width=40 height=20 object-fit="fill" scale={scale}
"##
        ));
        let painted = |x: i32| pixel(&display, x, 60) != 0xffffff;
        let shown = || (0..400).filter(|&x| painted(x));
        (shown().min().unwrap(), shown().max().unwrap())
    };
    assert_eq!(page("1"), (100, 139));
    assert_eq!(page("\"2 1\""), (80, 159));
}

#[test]
fn the_awning_hangs_from_its_top_edge() {
    let mut display = open(
        r##"component App:
  state log = ""
  action go:
    log = "hit"
  view:
    column width=400 height=400:
      box position="absolute" left=100 top=50 width=200 height=80 transform="skewX(-3deg) scaleY(1.06)" transform-origin="50% 0" overflow="hidden":
        button aria-label="Awning" width=240 height=80 flex-shrink=0 background-color="#ff0000" press=go
      text log testId="log" position="absolute" top=250
"##,
    );
    // The lower corners move 4.44 pixels left. The clip cuts off the extra 40 pixels.
    for (y, left, right) in [(52, 100, 300), (132, 96, 296)] {
        for x in [left + 1, right - 2] {
            assert_eq!(pixel(&display, x, y), RED, "{x},{y}");
        }
        for x in [left - 2, right + 1] {
            assert_ne!(pixel(&display, x, y), RED, "{x},{y}");
        }
    }
    assert_ne!(pixel(&display, 150, 136), RED);
    press(&mut display, 298, 132);
    assert_eq!(display.host.text("log").unwrap_or_default(), "");
    press(&mut display, 97, 132);
    assert_eq!(display.host.text("log").unwrap(), "hit");
}

#[test]
fn a_turn_moves_the_reader_bounds_and_hover_target() {
    let source = page(r#"rotate=90 translate="30px 0""#);
    let mut display = open(&source);
    assert_eq!(red(&display), Some([140, 40, 160, 80]));
    let watch = display.targets().watch();
    send(&mut display, Expose);
    let tree = watch.tree();
    let r = tree.items.iter().find(|e| e.name == "Box").unwrap().bounds;
    assert_eq!([r.x, r.y, r.w, r.h], [140, 40, 20, 40]);
    send(&mut display, MouseMove(150, 45, NONE, Button::Up));
    send(&mut display, MouseMove(120, 60, NONE, Button::Up));
    assert_eq!(heard(&mut display), "in out");
}

#[test]
fn the_same_matrix_moves_a_label_picture_and_drawing() {
    const SOURCE: &str = r##"component App:
  state shown = true
  view:
    column width=400 height=400 background-color="white":
      column width=100 height=100 transform=(shown ? "matrix(1, 0, 0, 1, 120, 40)" : "none"):
        text "Ink" width=100 height=30 color="black"
        image "assets/sample.png" alt="Sample" width=100 height=30 object-fit="fill"
        svg width=100 height=30 viewBox="0 0 100 30":
          rect width=100 height=30 fill="#ff0000"
"##;
    check(open(SOURCE));
    #[cfg(windows)]
    check(support::painted(SOURCE, 96));
}

fn check(display: Display) {
    let ink =
        |x, y| (y..y + 30).any(|row| (x..x + 100).any(|col| pixel(&display, col, row) != 0xffffff));
    for y in [0, 30, 60] {
        assert!(!ink(0, y), "row {y}");
        assert!(ink(120, y + 40), "row {y}");
    }
    assert_eq!(pixel(&display, 170, 115), RED);
}

#[test]
fn a_turned_button_leaves_its_empty_corner_to_the_button_below() {
    let source = page("rotate=45").replace(
        "      button testId=\"box\"",
        r#"      button "Below" press=go pointerdown=down position="absolute" left=90 top=30 width=60 height=60
      button testId="box""#,
    );
    let mut display = open(&source);
    assert_ne!(pixel(&display, 102, 76), RED);
    send(&mut display, MouseMove(102, 76, NONE, Button::Up));
    press(&mut display, 102, 76);
    assert_eq!(heard(&mut display), "down 12,46 at 102,76 press 12,46");
    send(&mut display, MouseDown(120, 60, NONE));
    send(&mut display, MouseMove(120, 60, NONE, Button::Down));
    send(&mut display, MouseUp(120, 60, NONE));
    assert_eq!(heard(&mut display), "down 20,10 at 120,60 in press 20,10");
}

#[test]
fn a_turned_label_toggles_only_inside_its_edges() {
    let mut display = open(
        r#"component App:
  state on = false
  action flip(value: bool):
    on = value
  view:
    column width=400 height=400:
      label position="absolute" left=100 top=100 width=100 height=30 rotate=45:
        input type="checkbox" checked=on change=flip width=16 height=16
        text "Ready"
      text `${on}` testId="on" position="absolute" top=300 left=0
"#,
    );
    press(&mut display, 110, 150);
    assert_eq!(display.host.text("on").unwrap(), "false");
    press(&mut display, 165, 130);
    assert_eq!(display.host.text("on").unwrap(), "true");
}

#[test]
fn a_turn_bounds_only_the_visible_part_of_each_button() {
    let mut display = open(
        r#"component App:
  view:
    column width=400 height=400:
      box position="absolute" left=100 top=100 width=100 height=100 overflow="hidden" rotate=45:
        button aria-label="Half" position="absolute" left=60 top=0 width=80 height=40
        button aria-label="Gone" position="absolute" left=105 top=0 width=80 height=40 testId="gone"
"#,
    );
    let watch = display.targets().watch();
    send(&mut display, Expose);
    let tree = watch.tree();
    let bounds = |name| tree.items.iter().find(|e| e.name == name).unwrap().bounds;
    let r = bounds("Half");
    assert_eq!([r.x, r.y, r.w, r.h], [164, 121, 57, 58]);
    let r = bounds("Gone");
    assert!(r.w == 0 || r.h == 0, "{r:?}");
    let id = display.host.find("gone").unwrap();
    let c = display
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|c| c.node == id)
        .unwrap();
    assert!(c.rect.intersect(c.clip).is_empty());
}

#[test]
fn reversing_a_turn_retires_queued_presses_in_the_same_bounds() {
    let mut display = open(&page("rotate=(n == 2 ? 45 : -45)"));
    let down = display.targets().capture(MouseDown(120, 60, NONE));
    click(&mut display, "set-1");
    display.deliver(down, |frame, _| Ok(frame)).unwrap();
    send(&mut display, MouseUp(120, 60, NONE));
    assert!(!heard(&mut display).contains("press"));
}

#[test]
fn a_choice_of_origins_moves_the_hinge() {
    let mut display = open(&page(
        r#"rotate=90 transform-origin=(n == 2 ? "50% 0" : "50% 50%")"#,
    ));
    assert_eq!(red(&display), Some([100, 30, 120, 70]));
    click(&mut display, "set-1");
    assert_eq!(red(&display), Some([110, 40, 130, 80]));
}

#[test]
fn a_turned_link_reports_offsets_from_the_line_pressed() {
    let source = |angle| {
        format!(
            r#"component App:
  state log = ""
  action go(e: MouseEvent):
    log = `${{e.offsetY}}`
  view:
    column width=400 height=400:
      box position="absolute" left=150 top=50 width=110 height=200 rotate={angle} transform-origin="0 0":
        text width=110:
          text "one two three four five six seven eight" press=go role="button" testId="link"
      text log testId="log" position="absolute" top=300
"#
        )
    };
    let flat = open(&source(0));
    let id = flat.host.find("link").unwrap();
    let lines: Vec<_> = flat
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .filter(|c| c.node == id)
        .map(|c| c.rect)
        .collect();
    let line = lines[1];
    let mut display = open(&source(45));
    let x = (line.x + line.w / 2 - 150) as f32;
    let y = (line.y + line.h / 2 - 50) as f32;
    let turn = |n: f32| (n * std::f32::consts::FRAC_1_SQRT_2).round() as i32;
    press(&mut display, 150 + turn(x - y), 50 + turn(x + y));
    let offset: f32 = display.host.text("log").unwrap().parse().unwrap();
    assert!(
        (offset - (line.h / 2) as f32).abs() < 1.,
        "{offset} {lines:?}"
    );
}

#[test]
fn opposite_turns_restore_the_reader_bounds() {
    let mut display = open(
        r#"component App:
  view:
    box width=100 height=100 rotate=45:
      button aria-label="Box" position="absolute" left=30 top=40 width=40 height=20 rotate=-45
"#,
    );
    let watch = display.targets().watch();
    send(&mut display, Expose);
    let tree = watch.tree();
    let r = tree.items.iter().find(|e| e.name == "Box").unwrap().bounds;
    assert_eq!([r.x, r.y, r.w, r.h], [30, 40, 40, 20]);
}

#[test]
fn a_rounded_clip_leaves_the_corner_to_the_button_below() {
    let source = page("").replace("      button testId=\"box\"", r#"      button "Below" press=go position="absolute" left=80 top=30 width=80 height=60
      box position="absolute" left=100 top=50 width=40 height=20 rotate=90 overflow="hidden" border-radius=10:
        button testId="box""#).replace("hover=over position=\"absolute\" left=100 top=50","hover=over");
    let mut display = open(&source);
    assert_ne!(pixel(&display, 111, 41), RED);
    press(&mut display, 111, 41);
    assert_eq!(heard(&mut display), "press 31,11");
    press(&mut display, 120, 60);
    assert!(heard(&mut display).contains("down"));
}

#[test]
fn a_literal_calculation_follows_the_window_size() {
    let mut display = open(&page(r#"translate="0 min(50vh, 320px)""#));
    assert_eq!(pixel(&display, 120, 260), RED);
    send(&mut display, Size(400, 200));
    assert_eq!(pixel(&display, 120, 160), RED);
}

#[test]
fn a_pointer_names_the_child_where_the_transform_draws_it() {
    let mut display = open(
        r#"component App:
  state log = ""
  action down(e: PointerEvent):
    log = `${log}${e.target} ${e.offsetX};`
  action clicked(e: MouseEvent):
    log = `${log}${e.target};`
  view:
    column:
      button id="rail" aria-label="Rail" width=300 height=60 padding=0 border-width=0 align-items="start" justify-content="start" pointerdown=down press=clicked:
        box id="thumb" width=40 height=60 translate="100px 0px" scale="2 1":
          box id="tip" width=10 height=60
      text log testId="log"
"#,
    );
    press(&mut display, 90, 20);
    press(&mut display, 110, 20);
    press(&mut display, 10, 20);
    assert_eq!(
        display.host.text("log").unwrap(),
        "tip 90;tip;thumb 110;thumb;rail 10;rail;"
    );
}
