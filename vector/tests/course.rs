//! What a drawing shows while its values move.
use exact_vector::{
    course::{Course, Mover},
    lower::path_wire,
    record::*,
    shapes::{Drawing, Element, Now, ShapeValues},
};

/// The first drawing of an app with this in its `svg`, as an iOS app has it.
fn drawing(shapes: &str) -> Drawing {
    let states = "  state n = 0\n  state d = \"M0 0H9\"\n  state ids: string[] = [\"a\", \"b\"]\n";
    let source = format!("component App:\n{states}  view:\n    svg width=100 height=100:\n{shapes}");
    let bytes = exact_vector::bake_uikit(&contract::compile(&source).unwrap()).unwrap();
    Drawing::read_catalogue(&bytes).unwrap().remove(0).1
}

fn numbers(metrics: [f32; 4]) -> ShapeValues {
    ShapeValues { metrics: metrics.map(f32::to_bits), ..Default::default() }
}

/// What the only bound shape of a drawing shows with these values at a time.
fn shown(drawing: &Drawing, course: &mut Course, at: f64, shape: &ShapeValues) -> Shape {
    course.seek(at, false);
    sought(drawing, course, shape)
}

fn sought(drawing: &Drawing, course: &mut Course, shape: &ShapeValues) -> Shape {
    let site = drawing.rows()[0].site;
    let elements = [Element { node: 7, parent: None, site, shape }];
    let Now { record, .. } = drawing.on_course(&elements, course);
    record.nodes[0].shape.clone().unwrap()
}

fn radius(shape: &Shape) -> f32 {
    match shape.geometry {
        Geometry::Ellipse { rx, .. } => rx,
        _ => 0.,
    }
}

#[test]
fn a_radius_grows_from_nothing_and_turns_back_in_the_time_that_it_took() {
    let circle = drawing("      circle cx=50 cy=50 r=n transition=\"r 1s linear 500ms\"\n");
    let (small, large) = (numbers([0.; 4]), numbers([40., 0., 0., 0.]));
    let course = &mut Course::default();
    let mut radius = |at, shape| (radius(&shown(&circle, course, at, shape)), course.moves());
    // The first value has none to start from.
    assert_eq!(radius(1., &small), (0., false));
    assert_eq!(radius(2., &large), (0., true), "the delay");
    assert_eq!(radius(2.75, &large), (10., true));
    // A quarter of the way takes a quarter of the time, after the delay.
    assert_eq!(radius(2.75, &small), (10., true));
    assert_eq!(radius(3.375, &small), (5., true));
    assert_eq!(radius(3.5, &small), (0., false));
}

#[test]
fn a_still_page_and_another_node_show_the_end_at_once() {
    let circle = drawing("      circle cx=50 cy=50 r=n transition=\"r 1s linear\"\n");
    let (small, large) = (numbers([10.; 4]), numbers([40.; 4]));
    let course = &mut Course::default();
    shown(&circle, course, 0., &small);
    let mut still = |at, shape| {
        course.seek(at, true);
        (radius(&sought(&circle, course, shape)), course.moves())
    };
    assert_eq!(still(0., &large), (40., false));

    assert_eq!(course.nodes().collect::<Vec<_>>(), [7]);
    course.retain(|node| node != 7);
    assert_eq!(radius(&shown(&circle, course, 0., &small)), 10.);
}

#[test]
fn a_value_that_is_on_its_way_goes_on_in_a_still_page() {
    let circle = drawing("      circle cx=50 cy=50 r=n transition=\"r 1s linear\"\n");
    let (small, large) = (numbers([10.; 4]), numbers([40.; 4]));
    let course = &mut Course::default();
    shown(&circle, course, 0., &small);
    shown(&circle, course, 0., &large);
    for (at, shape, radius_then) in [(0.5, &large, (25., true)), (0.75, &small, (10., false))] {
        course.seek(at, true);
        assert_eq!((radius(&sought(&circle, course, shape)), course.moves()), radius_then);
    }
}

#[test]
fn an_outline_moves_to_one_with_the_same_commands() {
    let path = drawing("      path d=d transition=\"d 1s linear\"\n");
    let outline = |d: &str| ShapeValues { outline: path_wire(d).unwrap(), ..Default::default() };
    let course = &mut Course::default();
    let mut segments = |at, d: &str| match shown(&path, course, at, &outline(d)).geometry {
        Geometry::Path(segments) => segments,
        other => panic!("{other:?}"),
    };
    segments(0., "M0 0L8 0");
    segments(0., "M4 4L8 8");
    assert_eq!(segments(0.5, "M4 4L8 8"), [Seg::Move(2., 2.), Seg::Line(8., 4.)]);
    let other = [Seg::Move(1., 1.), Seg::Line(2., 2.), Seg::Close];
    assert_eq!(segments(0.5, "M1 1L2 2Z"), other);
}

#[test]
fn a_dash_offset_moves_by_a_spring() {
    let dashes = "stroke=\"red\" stroke-dasharray=\"4 2\" stroke-dashoffset=n";
    let moves = "transition=\"stroke-dashoffset -exact-spring(100, 5, 1)\"";
    let line = drawing(&format!("      path d=\"M0 0H90\" {dashes} {moves}\n"));
    let course = &mut Course::default();
    let mut offset = |at, by| shown(&line, course, at, &numbers([0., 0., 0., by])).dash_offset;
    assert_eq!((offset(0., 0.), offset(0., 10.)), (0., 0.));
    let most = (0..100).map(|i| offset(f64::from(i) / 100., 10.)).fold(0., f32::max);
    assert!(most > 12. && most < 20., "{most}");
    assert_eq!(offset(60., 10.), 10.);
}

#[test]
fn each_item_of_a_loop_has_its_own_course() {
    let loops = drawing(
        "      for id in ids key=id:\n        circle cx=50 cy=50 r=n fill=(n == 0 ? \"red\" : \"blue\") transition=\"r 1s linear, fill 1s\"\n",
    );
    let site = loops.rows()[0].site;
    let course = &mut Course::default();
    let mut radii = |at, items: &[(u32, f32)]| {
        course.seek(at, false);
        let shapes: Vec<_> = items.iter().map(|(_, r)| numbers([*r, 0., 0., 0.])).collect();
        let nodes = items.iter().zip(&shapes);
        let elements: Vec<_> =
            nodes.map(|((node, _), shape)| Element { node: *node, parent: None, site, shape }).collect();
        let Now { record, motions, .. } = loops.on_course(&elements, course);
        let fills = motions.iter().filter(|(_, motion)| motion.what == Moving::Fill);
        assert_eq!(fills.map(|(mover, _)| mover.node).collect::<Vec<_>>(), [items[0].0, items[1].0]);
        record.nodes.iter().filter_map(|node| node.shape.as_ref().map(radius)).collect::<Vec<_>>()
    };
    assert_eq!(radii(0., &[(1, 10.), (2, 20.)]), [10., 20.]);
    radii(1., &[(2, 40.), (1, 10.)]);
    assert_eq!(radii(1.5, &[(2, 40.), (1, 10.)]), [30., 10.]);
    // An item that comes has its first value.
    assert_eq!(radii(1.75, &[(3, 5.), (2, 40.)]), [5., 35.]);
}

#[test]
fn a_colour_moves_with_its_parts_premultiplied() {
    let ease = |curve| exact_motion::NativeTiming { curve, duration: 1., ..Default::default() };
    let (mover, course) = (Mover { node: 1, place: 0 }, &mut Course::default());
    let mut colour = |at, colour| {
        course.seek(at, false);
        course.colour(mover, Moving::Fill, ease(0), colour)
    };
    assert_eq!(colour(0., 0xff0000ff), [255., 0., 0., 255.]);
    colour(0., 0x0000ff00);
    // Clear blue is clear black, so the red stays red.
    assert_eq!(colour(0.5, 0x0000ff00), [255., 0., 0., 127.5]);
    assert_eq!(colour(1., 0x0000ff00)[3], 0.);
}
