use super::*;
use crate::{
    Item, Manner, Page, Pictures, Scheme, Vectors, lower_rest,
    tests::{boxed, run, written},
};
use exact_layout::FontStyle;
use exact_painted::{Cast, Decor, Faded, Gradient, Ink, LineInk, Roles, Shadow};
use exact_scene::Paint;
use std::sync::Arc;

const RED: u32 = 0xff0000ff;
const BLUE: u32 = 0x0000ffff;
const GREY: u32 = 0x808080ff;
const LIME: u32 = 0x00ff00ff;

fn page(list: &[Drawing], colours: Colours) -> (Page, Vec<String>) {
    let manner = Manner {
        scheme: Scheme::Light,
        scale: 1.,
        by: [0.; 2],
        looks: &[],
        lines: &[],
        colours,
    };
    let (page, refused) = lower_rest(list, &[], &Pictures::default(), &Vectors::default(), manner);
    (page.spelled(), refused)
}

/// The colour of each box and of each glyph in turn, one for equal ones that follow each other.
fn shown(page: &Page) -> Vec<u32> {
    let colours = page.items.iter().map(|item| match item {
        Item::Quad(index) => page.quads[*index as usize].colour,
        Item::Glyph(glyph) => glyph.colour,
        Item::Shadow(index) => page.shadows[*index as usize].colour,
        other => panic!("no colour: {other:?}"),
    });
    let mut colours: Vec<_> = colours.map(u32::from_be_bytes).collect();
    colours.dedup();
    colours
}

fn paint(ground: [u32; 2], edge: [u32; 2]) -> Paint {
    Paint {
        background_light: ground[0],
        background_dark: ground[1],
        top: 2.,
        top_light: edge[0],
        top_dark: edge[1],
        ..Paint::default()
    }
}

#[test]
fn a_colour_of_the_platforms_is_asked_for_by_its_node_and_use() {
    let mut text = written("I", &FontStyle::default());
    text.roles.text = 3;
    let list = [
        Drawing {
            roles: Roles {
                background: 1,
                borders: [2, 0, 0, 0],
                ..Roles::default()
            },
            ..boxed(paint([0; 2], [0; 2]))
        },
        text,
        // The host says nothing of the app's own colours.
        boxed(paint([GREY, 0], [0; 2])),
    ];
    let of = |node, of, role, own| {
        let colour = match (node, of, role) {
            (7, Use::Ground, 1) => RED,
            (7, Use::Edge, 2) => BLUE,
            (7, Use::Ink, 3) => LIME,
            other => panic!("{other:?} of {own:?}"),
        };
        Some([colour, 0])
    };
    let (page, refused) = page(
        &list,
        Colours {
            of: &of,
            all: false,
        },
    );
    assert_eq!(refused, [""; 0]);
    assert_eq!(shown(&page), [RED, BLUE, LIME, GREY]);
}

#[test]
fn a_colour_that_the_platform_does_not_have_leaves_its_node_out_alone() {
    let mut unknown = boxed(paint([0; 2], [0; 2]));
    unknown.roles.background = 9;
    let list = [unknown, boxed(paint([GREY, 0], [0; 2]))];
    let (page, refused) = page(&list, Colours::default());
    assert_eq!(shown(&page), [GREY]);
    assert_eq!(refused.len(), 1);
    assert!(refused[0].contains("a colour that the platform does not have"));
}

#[test]
fn every_colour_of_a_node_in_the_other_scheme_is_its_dark_one() {
    let shadow = Shadow {
        inset: false,
        offset: [3.; 2],
        blur: 0.,
        spread: 0.,
        colours: [GREY, LIME],
    };
    let stops = [GREY, BLUE].map(|colour| vec![(0., colour), (1., colour)]);
    let ramp = Gradient {
        form: exact_painted::Form::Linear,
        line: [0., 0., 0., 1.],
        stops,
    };
    let list = [
        Drawing {
            decor: Some(Box::new(Decor {
                shadows: vec![shadow],
                ..Decor::default()
            })),
            ..boxed(paint([GREY, RED], [GREY, BLUE]))
        },
        Drawing {
            node: 8,
            ..written("I", &FontStyle::default())
        },
        Drawing {
            node: 9,
            ..written("I", &FontStyle::default())
        },
    ];
    let of = |node, _, _, own: [u32; 2]| Some([own[usize::from(node != 9)]; 2]);
    let colours = Colours { of: &of, all: true };
    let (drawn, _) = page(&list, colours);
    // A text without a colour is black on a light page and white on a dark one.
    let expected = [LIME, RED, BLUE, 0xffffffff, 0x000000ff];
    assert_eq!(shown(&drawn), expected);
    let radial = exact_painted::Gradient {
        form: exact_painted::Form::Radial,
        line: [0., 0., 1., 1.],
        ..ramp.clone()
    };
    let ramped = Drawing {
        decor: Some(Box::new(Decor {
            gradients: vec![ramp.clone(), radial],
            ..Decor::default()
        })),
        ..boxed(Paint::default())
    };
    let (drawn, _) = page(&[ramped], colours);
    let ramp = drawn.gradients[0].ramp.mask();
    let rows = ramp.coverage.chunks(ramp.width as usize);
    assert_eq!(rows.map(|row| row[0]).collect::<Vec<_>>(), [0, 0, 255, 255]);
    assert_eq!(drawn.washes[0].pixels()[..4], [0, 0, 255, 255]);

    let mut text = written("I", &FontStyle::default());
    let document = Arc::make_mut(text.glyphs.as_mut().unwrap());
    document.lines[0].runs[0].decorations = crate::rules::UNDERLINE;
    text.decor = Some(Box::new(Decor {
        lines: vec![LineInk {
            node: 8,
            end: u32::MAX,
            under: Some([GREY, LIME]),
            ..LineInk::default()
        }],
        ..Decor::default()
    }));
    let (drawn, _) = page(&[text.clone()], colours);
    assert_eq!(shown(&drawn), [LIME, 0xffffffff]);
    let of = |_, of, _, own| (of != Use::Line).then_some(own);
    let (drawn, _) = page(&[text], Colours { of: &of, all: true });
    assert_eq!(shown(&drawn), [0x000000ff]);

    // The shadow of a text, and that of all that a box shows, which has the colour of the box.
    let cast = |colours| Cast {
        offset: [2.; 2],
        deviation: 0.,
        colours,
    };
    let casting = Faded {
        node: 7,
        opacity: 1.,
        casts: vec![cast([GREY, RED])],
        within: None,
        around: None,
    };
    let text = Drawing {
        node: 8,
        decor: Some(Box::new(Decor {
            text: Some(cast([LIME, BLUE])),
            ..Decor::default()
        })),
        faded: Some(Arc::new(casting)),
        ..written("I", &FontStyle::default())
    };
    let (drawn, refused) = page(&[text], colours);
    assert_eq!(refused, [""; 0]);
    let shades: Vec<_> = drawn
        .shades
        .iter()
        .map(|shade| u32::from_be_bytes(shade.colour))
        .collect();
    assert_eq!(shades, [RED, BLUE]);
}

/// The lines of a text have only the first of two colours, and the number of a colour of the platform's.
#[test]
fn the_words_of_an_element_have_both_its_colours() {
    let mut text = written("IIIII", &FontStyle::default());
    let whole = run(&mut text).clone();
    let parts = [0, GREY, GREY, 5, RED].iter().zip(&whole.glyphs);
    let runs = parts.map(|(number, glyph)| exact_scene::exgl::ExglRun {
        glyphs: vec![*glyph],
        color_rgba: *number,
        ..whole.clone()
    });
    let runs = runs.collect();
    Arc::make_mut(text.glyphs.as_mut().unwrap()).lines[0].runs = runs;
    let ink = |end, number, role, colour| Ink {
        node: 20 + end,
        end,
        number,
        role,
        colour,
    };
    let inks = vec![
        ink(2, GREY, 0, [GREY, BLUE]),
        ink(3, GREY, 0, [GREY, LIME]),
        ink(4, 5, 5, [0; 2]),
    ];
    text.decor.get_or_insert_default().inks = inks;
    let of = |node, of, role, _| {
        assert_eq!((node, of, role), (24, Use::Ink, 5));
        Some([0x111111ff, 0x222222ff])
    };
    let manner = |scheme| Manner {
        scheme,
        scale: 1.,
        by: [0.; 2],
        looks: &[],
        lines: &[],
        colours: Colours {
            of: &of,
            all: false,
        },
    };
    let colours = |scheme| {
        let (pictures, vectors) = (Pictures::default(), Vectors::default());
        let list = std::slice::from_ref(&text);
        let (page, _) = lower_rest(list, &[], &pictures, &vectors, manner(scheme));
        shown(&page.spelled())
    };
    // A link's colour is in the lines alone.
    assert_eq!(colours(Scheme::Light), [0x000000ff, GREY, 0x111111ff, RED]);
    let dark = [0xffffffff, BLUE, LIME, 0x222222ff, RED];
    assert_eq!(colours(Scheme::Dark), dark);
}

#[cfg(exact_scene_admission)]
#[test]
fn the_nearest_scheme_in_a_scene_wins() {
    use exact_scene::{Item, Node, Producer, Side, Tables};
    let mut scene = Tables::default();
    scene.roots.push(1);
    // Each is in the one before.
    for node in 1..=4 {
        scene.items.push(Item {
            node: Node {
                node,
                generation: 1,
                ..Node::default()
            },
            children: (node < 4).then_some(node + 1).into_iter().collect(),
        });
    }
    let snapshot = |scene: &Tables| {
        let mut snapshot = Snapshot::default();
        let whole = Producer::new(1, 1)
            .unwrap()
            .next(scene.clone())
            .unwrap()
            .unwrap();
        snapshot.apply(&whole).unwrap();
        snapshot
    };
    let ask = |scene: &Snapshot| {
        let role = |number| (number == 6).then_some([LIME, BLUE]);
        let (of, all) = in_scene(scene, |_, number| role(number));
        let own = [1, 2, 3, 4].map(|node| of(node, Use::Ground, 0, [GREY, RED]).unwrap());
        assert_eq!(of(1, Use::Ink, 7, [0; 2]), None);
        (all, own, of(3, Use::Ink, 6, [0; 2]).unwrap())
    };
    let [inherit, light, dark] = [0_u32, 1, 2];
    let mut scope = |node, scheme: u32, smoothing: u32| {
        let row = ColourScope {
            node,
            scheme: scheme | smoothing << 2,
            ..ColourScope::default()
        };
        let rows = ColourScope::of_mut(&mut scene.sides);
        rows.insert(node.into(), (row, String::new()));
        ask(&snapshot(&scene))
    };
    let both = [GREY, RED];
    let plain = (false, [both; 4], [LIME, BLUE]);
    assert_eq!(scope(1, inherit, 1), plain);
    let night = (true, [both, [RED; 2], [RED; 2], [RED; 2]], [BLUE; 2]);
    assert_eq!(scope(2, dark, 0), night);
    assert_eq!(scope(3, inherit, 2), night);
    let own = [both, [RED; 2], [RED; 2], [GREY; 2]];
    assert_eq!(scope(4, light, 0), (true, own, [BLUE; 2]));
}
