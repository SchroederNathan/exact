//! Dashes that follow a bound outline or a bound offset, and `pathLength`.
use exact_vector::{
    bake, bake_android, bake_appkit, bake_uikit, has_live_dashes,
    lower::{lower_plan, Lowered, Refusal},
    record::{validate_runtime_wire, Dynamic},
};

/// The report's stroke: `d`, and how much of it is drawn, come from data.
const STROKES: &str = r##"type Stroke = { id: number, d: string }

component App:
  state strokes: Stroke[8] = [Stroke(id=0, d="M 10 10 L 90 90")]
  state progress = 0.5
  view:
    column width=100 height=100 position="relative":
      for s in strokes key=s.id:
        svg position="absolute" inset=0 width=100 height=100 viewBox="0 0 100 100" fill="none" stroke="#000" stroke-width=4:
          path d=s.d pathLength=1 stroke-dasharray="1" stroke-dashoffset=(1 - progress)
"##;

fn drawing(shapes: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        "component App:\n  state d = \"M0 0H50\"\n  state p = 0.5\n  state r = 3\n  view:\n    svg width=24 height=24 viewBox=\"0 0 100 100\" fill=\"none\" stroke=\"#000\":\n      {shapes}\n"
    ))
    .unwrap_or_else(|e| panic!("{shapes}: {e:?}"))
}

fn lowered(plan: &exact_plan::Plan) -> Lowered {
    let (mut drawings, refusals) = lower_plan(plan, None);
    assert!(refusals.is_empty(), "{refusals:?}");
    drawings.remove(0)
}

fn rows(drawing: &Lowered) -> Vec<Dynamic> {
    drawing.record.rows.iter().map(|r| r.what).collect()
}

fn refusals(plan: &exact_plan::Plan) -> Vec<Refusal> {
    let (drawings, refusals) = lower_plan(plan, None);
    assert_eq!(drawings.is_empty(), !refusals.is_empty());
    refusals
}

#[test]
fn a_path_from_data_draws_itself() {
    let plan = contract::compile(STROKES).unwrap();
    let drawing = lowered(&plan);
    assert_eq!(rows(&drawing), [Dynamic::DashOffset(0), Dynamic::Path(0)]);
    assert_eq!(drawing.record.nodes[0].shape.as_ref().unwrap().dashes, [1.0, 1.0]);
    assert_eq!(drawing.path_lengths, [(0, 1.0)]);
    assert!(has_live_dashes(&plan));
    let bytes = bake_uikit(&plan).unwrap();
    assert_eq!(bytes, bake_appkit(&plan).unwrap());
    // The table comes last. A streamed drawing has no rows, so it cannot carry one.
    assert_eq!(bytes[12] & 128, 128);
    assert_eq!(bytes[bytes.len() - 8..], [1, 0, 0, 0, 0, 0, 128, 63]);
    assert!(validate_runtime_wire(&bytes[12..]).is_err());
}

#[test]
fn a_literal_shape_bakes_its_dashes_in_user_units() {
    for (measured, plain) in [
        (
            r#"path d="M0 0H100M0 9H100" pathLength=100 stroke-dasharray="25 5" stroke-dashoffset=-10"#,
            r#"path d="M0 0H100M0 9H100" stroke-dasharray="50 10" stroke-dashoffset=-20"#,
        ),
        ("rect width=30 height=20 pathLength=1 stroke-dasharray=0.5", "rect width=30 height=20 stroke-dasharray=50"),
        (
            "line x1=0 y1=0 x2=30 y2=40 pathLength=5 stroke-dasharray=1",
            "line x1=0 y1=0 x2=30 y2=40 stroke-dasharray=10",
        ),
        // No length to divide: SVG 2 draws dashes of length zero as a solid stroke.
        (r#"path d="M5 5H5" pathLength=1 stroke-dasharray=1"#, r#"path d="M5 5H5""#),
        (r#"path d="M5 5H9" pathLength=1"#, r#"path d="M5 5H9""#),
    ] {
        let (measured, plain) = (drawing(measured), drawing(plain));
        assert_eq!(bake_uikit(&measured).unwrap(), bake_uikit(&plain).unwrap());
        assert!(!has_live_dashes(&measured));
    }
    let circle = lowered(&drawing("circle cx=9 cy=9 r=8 pathLength=1 stroke-dasharray=0.25"));
    let quarter = circle.record.nodes[0].shape.as_ref().unwrap().dashes[0];
    assert!((quarter - 4.0 * std::f32::consts::PI).abs() < 0.005, "{quarter}");
}

#[test]
fn every_bound_value_moves_the_dashes_of_its_own_shape() {
    use Dynamic::{DashOffset, Dashes, Path, Radius, StrokeWidth};
    for (shape, expected, units) in [
        ("path d=d stroke-dasharray=\"4 2\"", &[Path(0)][..], None),
        ("line x2=p y2=9 stroke-dasharray=4 stroke-dashoffset=p", &[DashOffset(0), Path(0)], None),
        ("circle r=r pathLength=8 stroke-dasharray=\"4 2\"", &[Radius(0)], Some(8.0)),
        ("circle r=9 pathLength=8 stroke-dasharray=4 stroke-dashoffset=p", &[DashOffset(0)], Some(8.0)),
        ("rect width=9 height=9 stroke-width=r stroke-dasharray=4", &[StrokeWidth(0)], None),
        ("circle r=9 pathLength=100 stroke-dasharray=`${p} 100`", &[Dashes(0)], Some(100.0)),
        (
            "path d=d stroke-dasharray=(p > 0 ? \"4 2\" : \"none\") stroke-dashoffset=p",
            &[Dashes(0), DashOffset(0), Path(0)],
            None,
        ),
        ("rect width=9 height=9 fill=\"red\" stroke-dasharray=p", &[Dashes(0)], None),
        ("rect width=9 height=9 fill=\"red\" stroke=\"none\" stroke-dasharray=p", &[], None),
        // An offset without dashes has nothing to move.
        ("path d=\"M0 0H9\" stroke-dashoffset=p", &[], None),
    ] {
        let plan = drawing(shape);
        let drawing = lowered(&plan);
        assert_eq!(rows(&drawing), expected, "{shape}");
        assert_eq!(drawing.path_lengths, Vec::from_iter(units.map(|n| (0, n))), "{shape}");
        let moves = expected.iter().any(|row| !matches!(row, StrokeWidth(_)));
        assert_eq!(has_live_dashes(&plan), moves, "{shape}");
    }
    assert!(!has_live_dashes(&drawing("path d=d")));
}

#[test]
fn what_no_apple_host_draws_is_refused_by_name() {
    for (shape, what, fix) in [
        ("path d=d pathLength=p stroke-dasharray=1", "a dynamic pathLength", "literal number above 0"),
        ("path d=d pathLength=0 stroke-dasharray=1", "pathLength Num(0.0)", "literal number above 0"),
        ("path d=d pathLength=1 stroke-dasharray=0.0009", "maximum 1,000 computed dashes", "larger dash period"),
        ("path d=d stroke-dasharray=0.1", "minimum 0.25 user units", "larger dash period"),
        ("g stroke-dashoffset=p:\n        path d=d stroke-dasharray=4", "a dynamic stroke-dashoffset", "on each shape"),
        (
            "g stroke-dasharray=`${p} 9`:\n        path d=d",
            "a dynamic stroke-dasharray",
            "Write a literal list here, or bind it on each shape",
        ),
        (
            "path d=d pathLength=1 stroke-dasharray=1 transition=\"d 1s\"",
            "bound geometry on <path> that moves with pathLength",
            "in user units without pathLength",
        ),
    ] {
        let all = refusals(&drawing(shape));
        assert!(all.iter().any(|r| r.what.contains(what) && r.fix.contains(fix)), "{shape}: {all:?}");
    }
    let keyframes = "keyframes draw:\n  from stroke-dashoffset=1\n  to stroke-dashoffset=0\n\ncomponent App:\n  view:\n    svg width=9 height=9 stroke=\"red\":\n      path d=\"M0 0H9\" pathLength=1 stroke-dasharray=1 animation=\"draw 1s linear\"\n";
    let all = refusals(&contract::compile(keyframes).unwrap());
    assert!(all[0].what.contains("animation Str(\"draw 1s linear\") on <path>"), "{all:?}");
}

#[test]
fn android_says_what_it_draws() {
    let refusal = bake_android(&contract::compile(STROKES).unwrap()).unwrap_err();
    for part in [
        "dashes on a bound outline; Use a solid stroke or a literal outline",
        "pathLength on <path>; Write stroke-dasharray and stroke-dashoffset as literals in user units",
        "a dynamic stroke-dashoffset; Write a literal number",
    ] {
        assert!(refusal.contains(part), "{part}: {refusal}");
    }
    let refusal = bake_android(&drawing("circle r=9 stroke-dasharray=`${p} 100`")).unwrap_err();
    assert!(refusal.contains("a dynamic stroke-dasharray; Write a literal list"), "{refusal}");
    bake_android(&drawing(r#"path d="M0 0H50" stroke-dasharray="4 2" stroke-dashoffset=1"#)).unwrap();
    // Android scales the stroke of its dashes, which stay as they are.
    bake_android(&drawing("rect width=9 height=9 stroke-width=r stroke-dasharray=4")).unwrap();
    bake_android(&drawing("g fill=\"red\" stroke-dasharray=4:\n        circle r=r stroke=\"none\"")).unwrap();
    let group = bake_android(&drawing("g stroke-width=p stroke-dashoffset=p:\n        path d=d")).unwrap_err();
    for part in [
        "stroke-width; Write a literal number here, or bind it on each shape",
        "stroke-dashoffset; Write a literal number",
    ] {
        assert!(group.contains(part), "{group}");
    }
}

/// A desktop host cuts a dash list as it draws, so one shape keeps its fill and its dashes.
#[test]
fn a_desktop_draws_the_shapes_of_apple_and_no_transition() {
    bake(&contract::compile(STROKES).unwrap()).unwrap();
    let literal = drawing(r#"rect width=9 height=9 fill="blue" stroke-dasharray=4"#);
    assert_eq!(bake(&literal).unwrap(), bake_android(&literal).unwrap());
    assert_ne!(bake(&literal).unwrap(), bake_uikit(&literal).unwrap());
    let refusal = bake(&drawing("circle r=p transition=\"r 1s\"")).unwrap_err();
    assert!(refusal.contains("a transition of r on <circle>; Remove it, or target iOS"), "{refusal}");
}
