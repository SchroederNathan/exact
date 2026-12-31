use super::*;
use crate::{Colours, Item, Page, Pictures, Scheme, lower, lower_rest};
use exact_painted::{Figure, Vector};
use exact_vector::{
    lower::Lowered,
    record::{self, Cap, Geometry, Join, Node, Row, Seg, try_encode},
};

fn shape(fill: Paint) -> exact_vector::record::Shape {
    exact_vector::record::Shape {
        geometry: Geometry::Rect {
            x: 0.,
            y: 0.,
            w: 5.,
            h: 10.,
            rx: 0.,
            ry: 0.,
        },
        fill,
        fill_opacity: 1.,
        even_odd: false,
        stroke: Paint::None,
        stroke_opacity: 1.,
        width: 2.,
        cap: Cap::Butt,
        join: Join::Miter,
        miter: 4.,
        dashes: vec![],
        dash_offset: 0.,
    }
}

fn node(parent: Option<u16>, opacity: f32, shape: Option<exact_vector::record::Shape>) -> Node {
    Node {
        parent,
        transform: None,
        opacity,
        shape,
    }
}

const RED: Paint = Paint::Color {
    light: 0xff0000ff,
    dark: 0x880000ff,
};

/// Drawing 40 at 10 by 10 units, whose left half is red.
fn half() -> Record {
    Record {
        view_box: Some([0., 0., 10., 10.]),
        nodes: vec![node(None, 1., Some(shape(RED)))],
        ..Record::default()
    }
}

/// Part `site` is the only element of its place in the app, and node `site` in the scene.
fn part(site: u32) -> VectorPart {
    VectorPart {
        node: site,
        parent: (site != 40).then_some(40),
        site,
        current: [0; 3],
        fill: [1, 0x00ff00ff, 0x008800ff],
        stroke: [1, 0, 0],
        metrics: [0.; 4],
        shape: String::new(),
    }
}

fn page(
    record: &Record,
    frame: exact_painted::Frame,
    parts: Vec<VectorPart>,
    scheme: Scheme,
) -> Result<Page, String> {
    given(&try_encode(record).unwrap(), frame, parts, scheme)
}

/// The same with the bytes of a drawing. The platform has one colour, 7.
fn given(
    bytes: &[u8],
    frame: exact_painted::Frame,
    parts: Vec<VectorPart>,
    scheme: Scheme,
) -> Result<Page, String> {
    let mut vectors = Vectors::default();
    vectors.insert(40, Drawing::read(bytes).unwrap());
    held(&vectors, frame, parts, scheme)
}

/// The same with drawing 40 of an app.
fn held(
    vectors: &Vectors,
    frame: exact_painted::Frame,
    parts: Vec<VectorPart>,
    scheme: Scheme,
) -> Result<Page, String> {
    let mut drawing = crate::tests::boxed(Default::default());
    drawing.rectangle = frame;
    drawing.figure = Some(Box::new(Figure::Vector(Vector { site: 40, parts })));
    let manner = Manner {
        scheme,
        scale: 2.,
        by: [0.; 2],
        looks: &[],
        lines: &[],
        colours: Colours {
            of: &|_, _, role, _| (role == 7).then_some([0x0a84ffff, 0x0040ddff]),
            all: false,
        },
    };
    let none = Pictures::default();
    let (page, refused) = lower_rest(&[drawing], &[], &none, vectors, manner);
    refused.into_iter().next().map_or(Ok(page), Err)
}

/// The colour of each fill and stroke, and the pixels it covers fully: left, top, width, height.
fn drawn(page: Page) -> Vec<([u8; 4], [i32; 4])> {
    let boxes = page.items.into_iter().map(|item| {
        let Item::Outlined(outlined) = item else {
            panic!("{item:?}")
        };
        let mask = outlined.outline.rasterize().unwrap();
        assert!(
            mask.coverage.iter().all(|part| *part == 255),
            "{:?}",
            mask.coverage
        );
        let [x, y] = outlined.origin;
        (
            outlined.colour,
            [
                x + mask.left,
                y + mask.top,
                mask.width as i32,
                mask.height as i32,
            ],
        )
    });
    boxes.collect()
}

fn light(record: &Record, frame: exact_painted::Frame) -> Vec<([u8; 4], [i32; 4])> {
    drawn(page(record, frame, vec![part(40)], Scheme::Light).unwrap())
}

#[test]
fn a_view_box_fits_its_box_as_its_alignment_says() {
    let mut record = half();
    let mut at = |align, slice| {
        (record.align, record.slice) = (align, slice);
        light(&record, (10., 0., 40., 20.))[0].1
    };
    assert_eq!(at(Align::Fit(0, 0), false), [20, 0, 20, 40]);
    assert_eq!(at(Align::Fit(1, 1), false), [40, 0, 20, 40]);
    assert_eq!(at(Align::Fit(2, 2), false), [60, 0, 20, 40]);
    // Twice as large, it is cut at the box.
    assert_eq!(at(Align::Fit(1, 1), true), [20, 0, 40, 40]);
    assert_eq!(at(Align::None, false), [20, 0, 40, 40]);
    record.view_box = Some([0., 0., 0., 10.]);
    assert_eq!(light(&record, (10., 0., 40., 20.)), []);
    // Without a view box a unit is a point.
    record.view_box = None;
    assert_eq!(light(&record, (10., 0., 40., 20.))[0].1, [20, 0, 10, 20]);
}

#[test]
fn equal_vectors_have_one_outline_wherever_they_are() {
    let at = |x: f32| page(&half(), (x, 3.1, 10., 10.), vec![part(40)], Scheme::Light).unwrap();
    let outlined = |page: Page| match &page.items[..] {
        [Item::Outlined(outlined)] => outlined.clone(),
        items => panic!("{items:?}"),
    };
    let (here, there) = (outlined(at(10.1)), outlined(at(33.9)));
    assert_eq!(here.outline, there.outline);
    assert_eq!([here.origin, there.origin], [[20, 6], [68, 6]]);
}

#[test]
fn a_shape_takes_its_colour_from_the_drawing_the_element_or_its_own_part() {
    let mut record = half();
    let mut colour = |paint, scheme, current| {
        record.nodes[0].shape.as_mut().unwrap().fill = paint;
        let root = VectorPart {
            current,
            ..part(40)
        };
        drawn(page(&record, (0., 0., 10., 10.), vec![root, part(41)], scheme).unwrap())[0].0
    };
    let none = [0; 3];
    assert_eq!(colour(RED, Scheme::Light, none), [255, 0, 0, 255]);
    assert_eq!(colour(RED, Scheme::Dark, none), [0x88, 0, 0, 255]);
    assert_eq!(colour(Paint::Current, Scheme::Dark, none), [255; 4]);
    assert_eq!(
        colour(Paint::Current, Scheme::Light, [1, 0x0000ffff, 0]),
        [0, 0, 255, 255]
    );
    record.rows = vec![Row {
        site: 41,
        what: Dynamic::Fill,
    }];
    record.nodes[0].shape.as_mut().unwrap().fill = Paint::Row(0);
    let page = page(
        &record,
        (0., 0., 10., 10.),
        vec![part(40), part(41)],
        Scheme::Dark,
    );
    assert_eq!(drawn(page.unwrap())[0].0, [0, 0x88, 0, 255]);
}

#[test]
fn transforms_and_opacities_of_groups_reach_what_is_in_them() {
    let mut record = half();
    let mut inner = record.nodes[0].clone();
    inner.parent = Some(0);
    inner.transform = Some([1., 0., 0., 1., 5., 0.]);
    let mut group = node(None, 0.5, None);
    group.transform = Some([0., 1., 1., 0., 0., 0.]);
    record.nodes = vec![group, inner];
    // The right half, turned about the diagonal, is the lower half.
    assert_eq!(
        light(&record, (0., 0., 10., 10.)),
        [([255, 0, 0, 128], [0, 10, 20, 10])]
    );
}

#[test]
fn the_values_of_state_reach_the_outline() {
    let mut record = half();
    record.rows = vec![
        Row {
            site: 41,
            what: Dynamic::StrokeWidth(0),
        },
        Row {
            site: 41,
            what: Dynamic::Dashes(0),
        },
        Row {
            site: 41,
            what: Dynamic::StrokeOpacity(0),
        },
    ];
    let shape = record.nodes[0].shape.as_mut().unwrap();
    (shape.fill, shape.stroke) = (Paint::None, RED);
    shape.geometry = Geometry::Path(vec![Seg::Move(0., 5.), Seg::Line(10., 5.)]);
    let state = VectorPart {
        metrics: [0., 4., 0.5, 0.],
        shape: ";6 100".into(),
        ..part(41)
    };
    let page = page(
        &record,
        (0., 0., 10., 10.),
        vec![part(40), state],
        Scheme::Light,
    );
    assert_eq!(drawn(page.unwrap()), [([255, 0, 0, 128], [0, 6, 12, 8])]);
}

/// The items of each fade and its opacity.
fn fades(page: &Page) -> Vec<(std::ops::Range<usize>, u8)> {
    let fades = page.fades.iter();
    fades.map(|it| (it.items.clone(), it.opacity)).collect()
}

#[test]
fn parts_that_fade_together_are_put_together_first() {
    let mut both = shape(RED);
    both.stroke = RED;
    let mut clear = shape(RED);
    clear.fill_opacity = 0.;
    let record = |nodes| Record { nodes, ..half() };
    let lowered = |nodes| {
        let record = record(nodes);
        page(&record, (0., 0., 10., 10.), vec![part(40)], Scheme::Light).unwrap()
    };
    let alphas = |page: &Page| -> Vec<u8> {
        let outlined = page.items.iter().map(|item| match item {
            Item::Outlined(outlined) => outlined.colour[3],
            item => panic!("{item:?}"),
        });
        outlined.collect()
    };
    let one = |parent| node(parent, 1., Some(shape(RED)));
    // A fill and a stroke, between two shapes that are not in it.
    let page = lowered(vec![
        one(None),
        node(None, 0.5, Some(both.clone())),
        one(None),
    ]);
    assert_eq!(fades(&page), [(1..3, 128)]);
    assert_eq!(alphas(&page), [255; 4]);
    // A group in a group. The opacity of one with a single part is that of the part.
    let page = lowered(vec![
        node(None, 0.5, None),
        one(Some(0)),
        node(Some(0), 0.2, None),
        one(Some(2)),
        node(Some(2), 0.5, None),
        one(Some(4)),
        one(None),
    ]);
    assert_eq!(fades(&page), [(0..3, 128), (1..3, 51)]);
    assert_eq!(alphas(&page), [255, 255, 128, 255]);
    // What does not show is no part.
    let page = lowered(vec![
        node(None, 0.5, None),
        one(Some(0)),
        node(Some(0), 1., Some(clear)),
    ]);
    assert_eq!((fades(&page), alphas(&page)), (vec![], vec![128]));
    let page = lowered(vec![node(None, 0., None), one(Some(0)), one(Some(0))]);
    assert_eq!((page.items.len(), page.fades.len()), (0, 0));
}

#[test]
fn each_item_of_a_loop_has_its_own_shape_and_colour() {
    let mut bar = shape(Paint::Row(0));
    bar.stroke = Paint::Row(1);
    let mut record = half();
    record.nodes = vec![
        node(None, 1., Some(shape(RED))),
        node(None, 0.5, None),
        node(Some(1), 1., Some(bar)),
        node(None, 1., Some(shape(RED))),
    ];
    let row = |what| Row { site: 41, what };
    record.rows = vec![
        row(Dynamic::Fill),
        row(Dynamic::Stroke),
        row(Dynamic::StrokeWidth(2)),
    ];
    let bytes = exact_vector::lower::Lowered {
        site: 40,
        test_id: None,
        size: None,
        node_ids: vec![],
        record,
        clips: Default::default(),
        gradients: vec![],
        motions: vec![],
        path_lengths: vec![],
        parts: vec![exact_vector::record::Part {
            site: 41,
            node: 2,
            nodes: 1,
        }],
    };
    let bytes = bytes.encode().unwrap();
    let item = |node, fill, width| VectorPart {
        node,
        fill: [1, fill, 0],
        stroke: [1, 0x111111ff, 0],
        metrics: [0., width, 0., 0.],
        ..part(41)
    };
    let of = |items: Vec<VectorPart>| {
        let parts = std::iter::once(part(40)).chain(items).collect();
        given(&bytes, (0., 0., 10., 10.), parts, Scheme::Light).unwrap()
    };
    let colours = |page: &Page| -> Vec<u32> {
        let outlined = page.items.iter().map(|item| match item {
            Item::Outlined(outlined) => u32::from_be_bytes(outlined.colour),
            item => panic!("{item:?}"),
        });
        outlined.collect()
    };
    let page = of(vec![item(50, 0x00ff00ff, 0.), item(51, 0x0000ffff, 1.)]);
    let red = 0xff0000ff;
    assert_eq!(
        colours(&page),
        [red, 0x00ff00ff, 0x0000ffff, 0x111111ff, red]
    );
    assert_eq!(fades(&page), [(1..4, 128)]);
    // An empty loop.
    let page = of(vec![]);
    assert_eq!((colours(&page), fades(&page)), (vec![red; 2], vec![]));
}

#[test]
fn a_colour_of_the_platforms_is_the_one_it_has_now() {
    let mut record = half();
    let mut colour = |fill, current, scheme| {
        record.nodes[0].shape.as_mut().unwrap().fill = fill;
        let root = VectorPart {
            current,
            ..part(40)
        };
        let page = page(&record, (0., 0., 10., 10.), vec![root], scheme)?;
        Ok::<_, String>(u32::from_be_bytes(drawn(page)[0].0))
    };
    let none = [0; 3];
    assert_eq!(
        colour(Paint::System(7), none, Scheme::Light),
        Ok(0x0a84ffff)
    );
    assert_eq!(
        colour(Paint::Current, [2, 7, 7], Scheme::Dark),
        Ok(0x0040ddff)
    );
    let why = colour(Paint::System(9), none, Scheme::Light).unwrap_err();
    assert!(
        why.contains("a colour that the platform does not have"),
        "{why}"
    );
}

#[test]
fn a_vector_without_its_drawing_is_refused() {
    let mut drawing = crate::tests::boxed(Default::default());
    let parts = vec![part(9)];
    drawing.figure = Some(Box::new(Figure::Vector(Vector { site: 9, parts })));
    let (none, some) = (Pictures::default(), Vectors::default());
    let why = lower(&[drawing], &[], &none, &some, Scheme::Light, 1.).unwrap_err();
    assert!(why.contains("no drawing"), "{why}");
}

#[test]
fn a_symbol_is_drawn_in_its_colour_where_the_host_gives_its_drawing() {
    let mut outline = half();
    outline.nodes = vec![node(None, 1., Some(shape(Paint::Current)))];
    outline.align = Align::Fit(1, 1);
    let bytes = try_encode(&outline).unwrap();
    let mut vectors = Vectors::default();
    vectors.symbol("box", |name| {
        (name == "box").then(|| Drawing::read(&bytes).unwrap())
    });
    vectors.symbol("none", |_| None);
    vectors.symbol("box", |_| panic!("it is known"));
    let symbol = |name: &str, tint, scheme| {
        let mut drawing = crate::tests::boxed(Default::default());
        drawing.rectangle = (2., 3., 20., 10.);
        drawing.figure = Some(Box::new(Figure::Picture(exact_painted::Picture {
            kind: 2,
            source: name.into(),
            fit: 0,
            tint,
            stand_in: None,
        })));
        let page = lower(&[drawing], &[], &Pictures::default(), &vectors, scheme, 1.).unwrap();
        assert!(page.lacks.is_empty());
        drawn(page)
    };
    let tint = Some([0xff0000ff, 0x00ff00ff]);
    // The left half of ten by ten pixels in the middle of its box.
    let place = [7, 3, 5, 10];
    assert_eq!(
        symbol("box", tint, Scheme::Light),
        [([255, 0, 0, 255], place)]
    );
    assert_eq!(
        symbol("box", tint, Scheme::Dark),
        [([0, 255, 0, 255], place)]
    );
    // Without a colour it has the colour of a text without one.
    assert_eq!(
        symbol("box", None, Scheme::Light),
        [([0, 0, 0, 255], place)]
    );
    for shown_by_the_host in ["none", "other"] {
        assert_eq!(symbol(shown_by_the_host, tint, Scheme::Light), []);
    }
}

/// Drawing 40, of 8 by 4 units, as an iOS app's build encodes it.
fn built(nodes: Vec<Node>, clips: record::Clips, gradients: Vec<Gradient>) -> Lowered {
    let record = Record {
        view_box: Some([0., 0., 8., 4.]),
        nodes,
        ..Record::default()
    };
    Lowered {
        site: 40,
        test_id: None,
        size: None,
        node_ids: vec![],
        record,
        clips,
        gradients,
        motions: vec![],
        path_lengths: vec![],
        parts: vec![],
    }
}

/// It in a box of `size`, at two pixels a unit.
fn painted(drawing: &Lowered, [width, height]: [f32; 2]) -> Result<Page, String> {
    let frame = (0., 0., width, height);
    let bytes = drawing.encode().unwrap();
    given(&bytes, frame, vec![part(40)], Scheme::Light)
}

fn rect([x, y, w, h]: [f32; 4]) -> Geometry {
    let (rx, ry) = (0., 0.);
    Geometry::Rect { x, y, w, h, rx, ry }
}

fn stop(offset: f32, colour: u32, opacity: f32) -> Stop {
    let (light, dark) = (colour, 0);
    Stop {
        offset,
        opacity,
        paint: Paint::Color { light, dark },
    }
}

/// The colours of a row of pixels, multiplied by their alphas. `None` where nothing is drawn.
fn row(page: &Page, y: i32) -> Vec<Option<[u8; 4]>> {
    let mut out = vec![None; 16];
    for item in &page.items {
        let Item::Gradient(index) = item else {
            panic!("{item:?}")
        };
        let gradient = &page.gradients[*index as usize];
        let [left, top, right, bottom] = gradient.shape.edges.map(|edge| edge as i32);
        if !(top..bottom).contains(&y) {
            continue;
        }
        let ramp = gradient.ramp.mask();
        for x in left..right {
            let at = gradient.entry(x - left, y - top) as usize;
            let colour = [0, 1, 2, 3].map(|row| ramp.coverage[row * ramp.width as usize + at]);
            out[x as usize] = Some(colour).filter(|colour| *colour != [0; 4]);
        }
    }
    out
}

#[test]
fn a_gradient_has_the_colour_of_each_pixels_middle() {
    let mut half = shape(Paint::Current);
    half.geometry = rect([2., 1., 4., 2.]);
    let along = Gradient {
        node: 0,
        radial: false,
        matrix: [4., 0., 0., 2., 2., 1.],
        stops: vec![stop(0., 0xff0000ff, 1.), stop(1., 0x0000ffff, 0.)],
    };
    let drawing = built(
        vec![node(None, 1., Some(half))],
        Default::default(),
        vec![along],
    );
    let page = painted(&drawing, [8., 4.]).unwrap();
    // Over eight pixels. The colours between the stops are not multiplied by their alphas.
    let colour = |nth: i32| {
        let blue = (f64::from(nth) + 0.5) / 8.;
        let alpha = 1. - blue;
        [alpha * alpha, 0., alpha * blue, alpha].map(|part| (part * 255. + 0.5) as u8)
    };
    let across: Vec<_> = (0..16)
        .map(|x| (4..12).contains(&x).then(|| colour(x - 4)))
        .collect();
    assert_eq!(row(&page, 2), across);
    assert_eq!(row(&page, 5), across);
    assert_eq!(row(&page, 1), [None; 16]);
    // One part has all of it, because it has fewer pixels than a ramp has entries.
    assert_eq!(page.items.len(), 1);

    // A line of two units, whose circle of white has the radius 1 and is black outside.
    let mut line = shape(Paint::None);
    line.geometry = Geometry::Path(vec![Seg::Move(0., 2.), Seg::Line(8., 2.)]);
    line.stroke = Paint::Current;
    let around = Gradient {
        node: 1,
        radial: true,
        matrix: [2., 0., 0., 2., 2., 2.],
        stops: vec![
            stop(0., 0xffffffff, 1.),
            stop(0.5, 0xffffffff, 1.),
            stop(0.5, 0x000000ff, 1.),
        ],
    };
    let nodes = vec![node(None, 0.5, None), node(Some(0), 1., Some(line))];
    let page = painted(&built(nodes, Default::default(), vec![around]), [8., 4.]).unwrap();
    let [white, black] = [Some([128; 4]), Some([0, 0, 0, 128])];
    let mut across = [black; 16];
    across[2..6].fill(white);
    assert_eq!(row(&page, 3), across);
    assert_eq!(row(&page, 1), [None; 16]);
}

#[test]
fn a_clip_path_shows_what_any_of_its_shapes_covers_and_those_around_it() {
    let mut red = shape(RED);
    red.geometry = rect([0., 0., 8., 4.]);
    let blue = exact_vector::record::Shape {
        fill: Paint::Current,
        ..red.clone()
    };
    let nodes = vec![
        node(None, 1., None),
        node(Some(0), 1., Some(red)),
        node(Some(0), 1., Some(blue)),
    ];
    let outline = |edges| record::Outline {
        transform: [1., 0., 0., 1., 0., 0.],
        even_odd: false,
        geometry: rect(edges),
    };
    let left = vec![outline([0., 0., 5.25, 4.])];
    let two = vec![outline([1., 0., 2., 4.]), outline([2., 0., 4., 4.])];
    let fill = Gradient {
        node: 2,
        radial: false,
        matrix: [8., 0., 0., 4., 0., 0.],
        stops: vec![stop(0., 0x0000ffff, 1.), stop(1., 0x0000ffff, 1.)],
    };
    let clips = [(0, left), (1, two)].into_iter().collect();
    let page = painted(&built(nodes, clips, vec![fill]), [8., 4.]).unwrap();
    let [Item::Outlined(red), Item::Gradient(_)] = &page.items[..] else {
        panic!("{:?}", page.items)
    };
    let mask = red.outline.rasterize().unwrap();
    assert_eq!((mask.left, mask.width), (0, 16));
    let mut covered = [255; 16];
    covered[..2].fill(0);
    covered[10] = 128;
    covered[11..].fill(0);
    assert_eq!(mask.coverage[..16], covered);
    // The gradient is inside the outer one alone.
    let under = Page {
        items: page.items[1..].to_vec(),
        ..page.clone()
    };
    let blue = |part: u8| Some([0, 0, part, part]);
    let mut across = [blue(255); 16];
    across[10] = blue(128);
    across[11..].fill(None);
    assert_eq!(row(&under, 0), across);
}

#[test]
fn a_colour_with_a_transition_is_on_its_way_until_its_end() {
    let mut shape = shape(Paint::Row(0));
    shape.fill_opacity = 0.5;
    let mut lowered = built(
        vec![node(None, 1., Some(shape))],
        Default::default(),
        vec![],
    );
    let what = Dynamic::Fill;
    lowered.record.rows.push(Row { site: 40, what });
    let mut motion = record::Motion {
        node: 0,
        what: Moving::Fill,
        timing: Default::default(),
    };
    motion.timing.duration = 1.;
    lowered.motions.push(motion);
    let mut vectors = Vectors::default();
    vectors.insert(40, Drawing::read(&lowered.encode().unwrap()).unwrap());
    let at = |now, fill| {
        vectors.course.borrow_mut().seek(now, false);
        let part = VectorPart {
            fill: [1, fill, fill],
            ..part(40)
        };
        let page = held(&vectors, (0., 0., 8., 4.), vec![part], Scheme::Light).unwrap();
        (drawn(page)[0].0, vectors.course.borrow().moves())
    };
    assert_eq!(at(0., 0xff0000ff), ([255, 0, 0, 128], false));
    assert_eq!(at(1., 0x0000ffff), ([255, 0, 0, 128], true));
    assert_eq!(at(1.25, 0x0000ffff), ([191, 0, 64, 128], true));
    assert_eq!(at(2., 0x0000ffff), ([0, 0, 255, 128], false));
}

#[test]
fn a_large_gradient_is_in_parts_and_one_too_large_is_refused() {
    let square = |side: f32| {
        let mut fill = shape(Paint::Current);
        fill.geometry = rect([0., 0., side, side]);
        let along = Gradient {
            node: 0,
            radial: false,
            matrix: [side, 0., 0., side, 0., 0.],
            stops: vec![stop(0., 0xff, 1.), stop(1., 0xffffffff, 1.)],
        };
        let mut drawing = built(
            vec![node(None, 1., Some(fill))],
            Default::default(),
            vec![along],
        );
        drawing.record.view_box = None;
        painted(&drawing, [side; 2])
    };
    // 1,200 pixels across are two columns.
    let page = square(600.).unwrap();
    let area = |gradient: &crate::Gradient| {
        let [left, top, right, bottom] = gradient.shape.edges;
        let area = (right - left) * (bottom - top);
        assert_eq!(gradient.ramp.length as f32, area);
        assert!(area <= 1024.);
        area
    };
    let areas = page.gradients.iter().map(area);
    assert_eq!(areas.sum::<f32>(), 1200. * 1200.);
    let refused = square(2100.).unwrap_err();
    assert!(refused.contains("16 million"), "{refused}");
}
