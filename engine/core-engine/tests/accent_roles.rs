//! A colour role that follows `accent-color`, where the scene carries pairs (LLP 1172.023.000).

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::{native_tables::NativeTables, Links, StyleColumn};
use exact_engine_api::{Answered, Engine, Event, Question, StyledPlatform, Verdict, Viewport};
use exact_scene::{Acknowledgement, Metrics, Paint, Snapshot, TextColour};
use std::collections::BTreeSet;

struct Grid;
impl StyledPlatform for Grid {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40., 20., 15.)
    }
}

const APP: &str = r##"component App:
  state tint = "#8844cc"
  state title = "Board"
  action recolour:
    tint = "light-dark(#117733, #55dd88)"
  action reset:
    tint = "auto"
  action rename:
    title = "Boards"
  view:
    main:
      button "Colour" testId="recolour" press=recolour
      button "Reset" testId="reset" press=reset
      button "Rename" testId="rename" press=rename
      text "Outside" testId="outside" color="AccentColor"
      view testId="outside-fill" height=20 background-color="AccentColor"
      column accent-color=tint:
        text title testId="text" color="AccentColor"
        text "Linked" testId="link" color="LinkText"
        text "On" testId="ink" color="AccentColorText"
        view testId="fill" height=20 background-color="AccentColor"
        view testId="wash" height=20 background-color="Highlight"
        view testId="edge" height=20 border-width=2 border-style="solid" border-color="AccentColor"
        text "Edge" testId="current" color="AccentColor" border-bottom-width=1 border-bottom-style="solid"
        text "Red" testId="fixed" color="#ff0000"
        column color="AccentColor":
          text "Below" testId="inherited"
          column accent-color="#cc4411":
            text "Nested" testId="nested"
            view testId="nested-fill" height=20 background-color="AccentColor"
        column accent-color="auto":
          text "Auto" testId="auto" color="AccentColor"
"##;

const SYSTEM: [u32; 2] = [0x0088ffff, 0x0091ffff];
/// AppKit draws a link and a selection in system colours of their own, not in the tint.
const APPKIT: bool = cfg!(exact_host_appkit);

fn open(app: &str) -> (CoreEngine, Snapshot) {
    open_plan(contract::compile(app).unwrap())
}

fn open_plan(plan: exact_plan::Plan) -> (CoreEngine, Snapshot) {
    let inputs = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        platform: Box::new(Grid),
        column: if APPKIT {
            StyleColumn::Web
        } else {
            StyleColumn::Ios
        },
    };
    let links = if APPKIT {
        exact_core_link::appkit_development(true)
    } else {
        Links {
            native: Some(&NativeTables::UIKIT_TEST),
            ..exact_core_link::dynamic_images(StyleColumn::Ios)
        }
    };
    let mut engine = CoreEngine::product(plan, 1, inputs, links).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync(&mut engine, &mut scene);
    (engine, scene)
}

/// Applies the next revision and answers how many nodes it paints again.
fn sync(engine: &mut CoreEngine, scene: &mut Snapshot) -> usize {
    let revision = engine.take_revision().unwrap().unwrap();
    let header = &revision.header;
    let ack = Acknowledgement::new(header.session, header.revision, header.generation);
    scene.apply(&revision).unwrap();
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
    let texts = revision.colours.iter().map(|row| row.node);
    let boxes = revision.paints.iter().map(|row| row.node);
    texts.chain(boxes).collect::<BTreeSet<_>>().len()
}

fn node(engine: &mut CoreEngine, id: &str) -> u32 {
    let find = Question::Find { test_id: id.into() };
    match engine.sync(find).unwrap() {
        Answered::Node(Some(node)) => node,
        _ => panic!("no node has the test id {id}"),
    }
}

fn press(engine: &mut CoreEngine, scene: &mut Snapshot, id: &str) -> usize {
    let node = node(engine, id);
    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    sync(engine, scene)
}

fn text(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> [u32; 2] {
    let row = scene.row::<TextColour>(node(engine, id)).unwrap().0;
    [row.light, row.dark]
}

fn paint(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> Paint {
    scene.row::<Paint>(node(engine, id)).unwrap().0
}

fn fill(engine: &mut CoreEngine, scene: &Snapshot, id: &str) -> [u32; 2] {
    let row = paint(engine, scene, id);
    [row.background_light, row.background_dark]
}

/// Every paint that follows the accent of the outer scope, and those that must not.
fn check(engine: &mut CoreEngine, scene: &Snapshot, accent: [u32; 2], ink: [u32; 2]) {
    for id in ["text", "current", "inherited"] {
        assert_eq!(text(engine, scene, id), accent, "{id}");
    }
    let tint = if APPKIT { SYSTEM } else { accent };
    assert_eq!(text(engine, scene, "link"), tint);
    assert_eq!(text(engine, scene, "ink"), ink);
    assert_eq!(fill(engine, scene, "fill"), accent);
    let share = tint.map(|c| c & !255 | 51);
    assert_eq!(fill(engine, scene, "wash"), share);
    let edge = paint(engine, scene, "edge");
    for side in [
        [edge.top_light, edge.top_dark],
        [edge.right_light, edge.right_dark],
        [edge.bottom_light, edge.bottom_dark],
        [edge.left_light, edge.left_dark],
    ] {
        assert_eq!(side, accent);
    }
    let current = paint(engine, scene, "current");
    assert_eq!([current.bottom_light, current.bottom_dark], accent);
    assert_eq!(text(engine, scene, "fixed"), [0xff0000ff; 2]);
    assert_eq!(text(engine, scene, "nested"), [0xcc4411ff; 2]);
    assert_eq!(fill(engine, scene, "nested-fill"), [0xcc4411ff; 2]);
    for id in ["outside", "auto"] {
        assert_eq!(text(engine, scene, id), SYSTEM, "{id}");
    }
    assert_eq!(fill(engine, scene, "outside-fill"), SYSTEM);
}

#[test]
fn every_colour_in_an_accent_takes_it_and_follows_its_change() {
    let (mut engine, mut scene) = open(APP);
    let (black, white) = (0x000000ff, 0xffffffff);
    check(&mut engine, &scene, [0x8844ccff; 2], [white; 2]);
    // The paints that follow the scope, and no other.
    let named = press(&mut engine, &mut scene, "recolour");
    check(
        &mut engine,
        &scene,
        [0x117733ff, 0x55dd88ff],
        [white, black],
    );
    assert_eq!(named, if APPKIT { 6 } else { 8 });
    // A change of another property in the scope leaves the other rows alone.
    assert_eq!(press(&mut engine, &mut scene, "rename"), 0);
    check(
        &mut engine,
        &scene,
        [0x117733ff, 0x55dd88ff],
        [white, black],
    );
    press(&mut engine, &mut scene, "reset");
    check(&mut engine, &scene, SYSTEM, [white; 2]);
}

/// An app that sets no `accent-color` keeps the pairs of the platform.
#[test]
fn a_role_outside_every_accent_keeps_its_own_pair() {
    let app = APP
        .replace(" accent-color=tint", "")
        .replace(" accent-color=\"#cc4411\"", "")
        .replace(" accent-color=\"auto\"", "");
    let (mut engine, scene) = open(&app);
    for id in ["text", "link", "nested", "auto", "outside"] {
        assert_eq!(text(&mut engine, &scene, id), SYSTEM, "{id}");
    }
    assert_eq!(text(&mut engine, &scene, "ink"), [0xffffffff; 2]);
    assert_eq!(fill(&mut engine, &scene, "fill"), SYSTEM);
    let share = SYSTEM.map(|c| c & !255 | 51);
    assert_eq!(fill(&mut engine, &scene, "wash"), share);
}

/// An `accent-color` that names a token takes the token's colour in the mode in force.
#[test]
fn a_mode_changes_the_accent_around_a_role() {
    let dir = tempfile::tempdir().unwrap();
    let design = "forma modes\n\naxes\n  look = plain | warm\n\ntheme\n  brand = #112233\n    when look=warm: #cc5500\n";
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let app = dir.path().join("app.contract");
    let source = r#"component App:
  action warm:
    setMode("look", "warm")
  view:
    main:
      button "Warm" testId="warm" press=warm
      text "Outside" testId="outside" color="AccentColor"
      column accent-color="brand":
        text "Inside" testId="text" color="AccentColor"
        view testId="fill" height=20 background-color="AccentColor"
"#;
    std::fs::write(&app, source).unwrap();
    let (mut engine, mut scene) = open_plan(contract::compile_path(&app).unwrap());
    for (mode, accent) in [("plain", [0x112233ff; 2]), ("warm", [0xcc5500ff; 2])] {
        if mode == "warm" {
            press(&mut engine, &mut scene, "warm");
        }
        assert_eq!(text(&mut engine, &scene, "text"), accent, "{mode}");
        assert_eq!(fill(&mut engine, &scene, "fill"), accent, "{mode}");
        assert_eq!(text(&mut engine, &scene, "outside"), SYSTEM, "{mode}");
    }
}

/// The colour that a design gives `AccentColor` stands outside every scope, and a scope wins.
#[test]
fn the_accent_of_a_design_yields_to_a_scope() {
    let app = format!("theme:\n  AccentColor=\"#aa5500\"\n\n{APP}").replace(
        "\"Red\" testId=\"fixed\" color=\"#ff0000\"",
        "\"Own\" testId=\"fixed\" color=\"#aa5500ff\"",
    );
    let (mut engine, mut scene) = open(&app);
    let design = [0xaa5500ff; 2];
    for (id, colour) in [
        ("outside", design),
        ("text", [0x8844ccff; 2]),
        ("nested", [0xcc4411ff; 2]),
    ] {
        assert_eq!(text(&mut engine, &scene, id), colour, "{id}");
        let id = if id == "text" {
            "fill"
        } else {
            &format!("{id}-fill")
        };
        assert_eq!(fill(&mut engine, &scene, id), colour, "{id}");
    }
    assert_eq!(text(&mut engine, &scene, "auto"), design);
    press(&mut engine, &mut scene, "reset");
    assert_eq!(text(&mut engine, &scene, "text"), design);
    press(&mut engine, &mut scene, "recolour");
    assert_eq!(text(&mut engine, &scene, "text"), [0x117733ff, 0x55dd88ff]);
    // A colour that the app writes itself stays, though the design has the same one.
    assert_eq!(text(&mut engine, &scene, "fixed"), design);
}

/// Without an `accent-color` of its own, an element is in the accent around it again.
#[test]
fn a_cleared_accent_gives_the_outer_one_back() {
    let app = r##"component App:
  state on = true
  action turn:
    on = !on
  view:
    main accent-color="#117733":
      button "Turn" testId="turn" press=turn
      column accent-color=(on ? "#8844cc" : none):
        text "Inside" testId="text" color="AccentColor"
        view testId="fill" height=20 background-color="AccentColor"
"##;
    let (mut engine, mut scene) = open(app);
    for accent in [0x8844ccff, 0x117733ff, 0x8844ccff] {
        assert_eq!(text(&mut engine, &scene, "text"), [accent; 2]);
        assert_eq!(fill(&mut engine, &scene, "fill"), [accent; 2]);
        press(&mut engine, &mut scene, "turn");
    }
}

/// The app writes the colour that its design gives `AccentColor`, in each row of a list.
#[test]
fn a_row_keeps_a_colour_that_the_accent_of_a_design_has_too() {
    let app = r##"theme:
  AccentColor="light-dark(#aa5500, #ffaa33)"

component App:
  state rows = [1, 2]
  view:
    main accent-color="#8844cc":
      for row in rows key=row:
        column:
          text "Own" testId=`fixed-${row}` color="light-dark(#aa5500, #ffaa33)"
          text "Role" testId=`accent-${row}` color="AccentColor"
"##;
    let (mut engine, scene) = open(app);
    for row in [1, 2] {
        let fixed = text(&mut engine, &scene, &format!("fixed-{row}"));
        assert_eq!(fixed, [0xaa5500ff, 0xffaa33ff], "{row}");
        let accent = text(&mut engine, &scene, &format!("accent-{row}"));
        assert_eq!(accent, [0x8844ccff; 2], "{row}");
    }
}

#[cfg(exact_canvas_images)]
#[test]
fn a_symbol_draws_in_the_tint_of_its_view_and_a_picture_in_a_pair() {
    use exact_scene::ImageStyle;
    let app = r##"component App:
  view:
    main accent-color="#8844cc":
      image "symbol:sf/star" testId="symbol" color="AccentColor"
      image "symbol:sf/star" testId="link" color="LinkText"
      image "symbol:sf/star" testId="fixed" color="#cc4411"
"##;
    let (mut engine, scene) = open(app);
    let mut style = |id| {
        let node = node(&mut engine, id);
        let row = scene.row::<ImageStyle>(node).unwrap().0;
        (row.symbol_ink != 0, row.tint, row.light)
    };
    if APPKIT {
        assert_eq!(style("symbol"), (false, 1, 0x8844ccff));
        assert_eq!(style("link"), (false, 1, SYSTEM[0]));
    } else {
        assert_eq!(style("symbol"), (true, 0, 0));
        assert_eq!(style("link"), (false, 1, 0x8844ccff));
    }
    assert_eq!(style("fixed"), (false, 1, 0xcc4411ff));
}

#[cfg(exact_vectors)]
#[test]
fn a_drawing_takes_the_accent_in_its_own_and_its_inherited_paint() {
    use exact_scene::VectorPaint;
    let app = r##"component App:
  state tint = "#8844cc"
  action recolour:
    tint = "#117733"
  view:
    main:
      button "Colour" testId="recolour" press=recolour
      column accent-color=tint:
        svg width=24 height=24 viewBox="0 0 24 24" color="AccentColor" fill="AccentColor" testId="drawing":
          rect testId="own" x=0 y=0 width=8 height=8 fill="AccentColorText" stroke="currentColor"
          rect testId="inherited" x=8 y=0 width=8 height=8
          rect testId="fixed" x=16 y=0 width=8 height=8 fill="#cc4411"
"##;
    let (mut engine, mut scene) = open(app);
    for accent in [0x8844ccff_u32, 0x117733ff] {
        if accent == 0x117733ff {
            press(&mut engine, &mut scene, "recolour");
        }
        let mut row = |id| {
            let node = node(&mut engine, id);
            let row = scene.row::<VectorPaint>(node).unwrap().0;
            [
                (row.current, row.light),
                (row.fill, row.fill_light),
                (row.stroke, row.stroke_light),
            ]
        };
        assert_eq!(row("own"), [(1, accent), (1, 0xffffffff), (1, accent)]);
        assert_eq!(row("inherited")[1], (1, accent));
        assert_eq!(row("fixed")[1], (1, 0xcc4411ff));
    }
}
