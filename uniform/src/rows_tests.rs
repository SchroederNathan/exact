use super::*;
use crate::{Colours, Item as Shown, Manner, Pictures, Scheme, Vectors, lower_rest, tests::boxed};
use exact_scene::{Node, Paint, Producer, Tables};

fn item(node: u32, kind: Kind, [x, width, height]: [f32; 3], children: &[u32]) -> Item {
    let node = Node {
        node,
        generation: 1,
        kind: kind as u32,
        x,
        width,
        height,
        ..Node::default()
    };
    Item {
        node,
        children: children.to_vec(),
    }
}

fn applied(tables: Tables) -> Snapshot {
    let mut scene = Snapshot::default();
    let whole = Producer::new(1, 1).unwrap().next(tables).unwrap();
    scene.apply(&whole.unwrap()).unwrap();
    scene
}

#[test]
fn a_line_is_under_each_row_that_another_follows() {
    let row = |node, children: &[u32]| item(node, Kind::Box, [0., 300., 44.], children);
    let mut mirrored = row(4, &[40]);
    mirrored.node.flags |= flag::LAYOUTRTL;
    let mut after_gap = row(5, &[]);
    after_gap.node.y = 45.;
    let items = vec![
        item(1, Kind::Box, [20., 300., 250.], &[2, 3, 6, 4, 7, 5, 8]),
        row(2, &[20, 21]),
        item(20, Kind::Box, [16., 20., 20.], &[]),
        item(21, Kind::Box, [44., 240., 40.], &[22]),
        item(22, Kind::Text, [3., 120., 20.], &[]),
        row(3, &[30]),
        item(30, Kind::Text, [16., 80., 20.], &[]),
        row(6, &[60]),
        item(60, Kind::Box, [0., 300., 44.], &[61]),
        item(61, Kind::Text, [12., 80., 20.], &[]),
        mirrored,
        item(40, Kind::Text, [190., 100., 20.], &[]),
        item(7, Kind::Box, [0., 300., 0.], &[]),
        after_gap,
        row(8, &[]),
    ];
    let scene = applied(Tables {
        roots: vec![1],
        items,
        ..Tables::default()
    });
    let bits = |node| match node {
        2 | 4 | 6 => ROW,
        3 => ROW | OWN_BOTTOM,
        5 => ROW,
        8 => ROW | OWN_TOP,
        22 => TITLE,
        _ => 0,
    };
    let line = |row, ends| RowLine {
        row,
        ends: Some(ends),
        is_in_gap: row == 4,
        colours: [1, 2],
    };
    let found = RowLine::of_scene(&scene, [1, 2], bits);
    // The title is 3 points into a box at 44, a wrapper is no content, and right to left the
    // ends change places. The fifth row is a point below the fourth.
    let lines = [
        line(2, [47., 16.]),
        line(4, [10., 10.]),
        line(6, [12., 12.]),
    ];
    assert_eq!(found, lines);
    assert_eq!(RowLine::of_scene(&scene, [1, 2], |_| 0), []);
}

/// Its title is not marked.
#[cfg(exact_canvas_images)]
#[test]
fn a_line_starts_after_a_symbol() {
    use exact_scene::{ImageSource, Side};
    let mut tables = Tables {
        roots: vec![1],
        items: vec![
            item(1, Kind::Box, [0., 300., 90.], &[2, 3]),
            item(2, Kind::Box, [0., 300., 44.], &[20, 21]),
            item(20, Kind::Image, [16., 20., 20.], &[]),
            item(21, Kind::Text, [44., 120., 20.], &[]),
            item(3, Kind::Box, [0., 300., 44.], &[]),
        ],
        ..Tables::default()
    };
    let symbol = ImageSource {
        node: 20,
        kind: 2,
        ..ImageSource::default()
    };
    ImageSource::of_mut(&mut tables.sides).insert(20, (symbol, "star".into()));
    let found = RowLine::of_scene(&applied(tables), [0; 2], |node| {
        u32::from(node == 2 || node == 3)
    });
    assert_eq!(found[0].ends, Some([44., 16.]));
}

#[test]
fn a_line_is_on_whole_pixels_over_the_background_of_its_row() {
    let mut row = boxed(Paint {
        background_light: 0xffffffff,
        background_dark: 0x000000ff,
        ..Paint::default()
    });
    (row.node, row.rectangle) = (5, (10., 0., 200., 44.3));
    let page = |scheme, scale, is_in_gap| {
        let line = RowLine {
            row: 5,
            ends: Some([30., 16.]),
            is_in_gap,
            colours: [0x3c3c434a, 0x54545899],
        };
        let manner = Manner {
            scheme,
            scale,
            by: [0.; 2],
            looks: &[],
            lines: &[line],
            colours: Colours::default(),
        };
        let (pictures, vectors) = (Pictures::default(), Vectors::default());
        lower_rest(std::slice::from_ref(&row), &[], &pictures, &vectors, manner).0
    };
    let light = 0x3c3c434a_u32;
    for (scheme, scale, is_in_gap, edges, colour) in [
        (Scheme::Light, 1., false, [40., 43., 194., 44.], light),
        (Scheme::Light, 1., true, [40., 44., 194., 45.], light),
        (
            Scheme::Dark,
            3.,
            false,
            [120., 130., 582., 133.],
            0x54545899,
        ),
    ] {
        let page = page(scheme, scale, is_in_gap);
        assert!(matches!(page.items[..], [Shown::Quad(0), Shown::Quad(1)]));
        assert_eq!(page.quads[1].outer.edges, edges);
        assert_eq!(page.quads[1].colour, colour.to_be_bytes());
    }
}

#[test]
fn a_line_under_a_text_starts_where_its_words_do_and_in_its_scheme() {
    use exact_scene::exgl::{ExglGlyph, ExglLine, ExglRun};
    let word = |x| ExglRun {
        glyphs: vec![ExglGlyph {
            x,
            advance: 20.,
            ..ExglGlyph::default()
        }],
        ..ExglRun::default()
    };
    let lines = |rtl| ExglDocument {
        rtl,
        lines: vec![ExglLine {
            runs: vec![word(40.), word(12.)],
            ..ExglLine::default()
        }],
        ..ExglDocument::default()
    };
    assert_eq!(beside(&lines(false), 90.), [12.; 2]);
    assert_eq!(beside(&lines(true), 90.), [30.; 2]);
    assert_eq!(beside(&ExglDocument::default(), 90.), [0.; 2]);

    let rows = |kind| {
        let row = |node| item(node, kind, [0., 90., 44.], &[]);
        let scene = applied(Tables {
            roots: vec![1],
            items: vec![item(1, Kind::Box, [0., 90., 88.], &[2, 3]), row(2), row(3)],
            ..Tables::default()
        });
        RowLine::of_scene(&scene, [0x010203ff, 0x040506ff], |node| u32::from(node > 1))
    };
    assert_eq!(rows(Kind::Box)[0].ends, Some([0.; 2]));
    let rows = rows(Kind::Text);
    assert_eq!(rows[0].ends, None);
    let mut text = boxed(Paint::default());
    (text.node, text.rectangle) = (2, (10., 0., 90., 44.));
    text.glyphs = Some(std::sync::Arc::new(ExglDocument {
        lines: vec![ExglLine::default()],
        ..lines(false)
    }));
    let dark = |_, _, _, [_, dark]: [u32; 2]| Some([dark; 2]);
    let manner = Manner {
        scheme: Scheme::Light,
        scale: 1.,
        by: [0.; 2],
        looks: &[],
        lines: &rows,
        colours: Colours {
            of: &dark,
            all: true,
        },
    };
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let (page, refused) = lower_rest(&[text], &[], &pictures, &vectors, manner);
    assert_eq!(refused, [""; 0]);
    let colours: Vec<_> = page.quads.iter().map(|quad| quad.colour).collect();
    assert_eq!(colours, [[4, 5, 6, 255]]);
}

#[test]
fn the_edge_of_a_card_is_over_what_is_in_it() {
    let plain = |node, children: &[u32]| item(node, Kind::Box, [0., 300., 44.], children);
    let scene = applied(Tables {
        roots: vec![1],
        items: vec![
            plain(1, &[2, 5, 7, 9]),
            plain(2, &[3, 4]),
            plain(3, &[]),
            plain(4, &[]),
            plain(5, &[6]),
            plain(6, &[]),
            plain(7, &[8]),
            plain(8, &[]),
            plain(9, &[]),
        ],
        ..Tables::default()
    });
    let filled = Paint {
        background_light: 0xffffffff,
        background_dark: 0x000000ff,
        top_left_x: 10.,
        ..Paint::default()
    };
    let drawn = |node, paint| Drawing {
        node,
        ..boxed(paint)
    };
    // The card of row 6 has no background, and that of row 8 changes its own.
    let list: Vec<_> = (1..10)
        .map(|node| drawn(node, if node == 5 { Paint::default() } else { filled }))
        .collect();
    let look = Look {
        node: 7,
        state: crate::State::Over,
        element: 7,
        other: Other::Background([0x112233ff; 2]),
    };
    let found = outlined(&list, &scene, &[look], [1, 2], |node| {
        u32::from([3, 4, 6, 8].contains(&node))
    });
    let nodes: Vec<_> = found.iter().map(|drawing| drawing.node).collect();
    assert_eq!(nodes, [1, 2, 3, 4, 2, 5, 6, 7, 8, 9]);
    let edge = found[4].paint.unwrap();
    assert_eq!((edge.background_light, edge.background_dark), (0, 0));
    assert_eq!((edge.left, edge.left_light, edge.left_dark), (1., 1, 2));
    assert_eq!(edge.top_left_x, 10.);
}
