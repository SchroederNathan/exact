use super::*;
use crate::{
    Colours, Manner, Pictures, Scheme, Vectors, lower_rest,
    tests::{boxed, faded, pictures, run, written},
};
use exact_layout::FontStyle;
use exact_painted::Drawing;
use exact_scene::Paint;

fn paint(background: u32, border: u32) -> Paint {
    Paint {
        background_light: background,
        top: 2.,
        bottom: 2.,
        top_light: border,
        bottom_light: border,
        ..Paint::default()
    }
}

fn page(list: &[Drawing], looks: &[Look]) -> Page {
    let manner = Manner {
        scheme: Scheme::Light,
        scale: 1.,
        by: [0.; 2],
        looks,
        lines: &[],
        colours: Colours::default(),
    };
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let (page, refused) = lower_rest(list, &[], &pictures, &vectors, manner);
    assert_eq!(refused, [""; 0]);
    page
}

fn look(node: u32, state: State, element: u32, other: Other) -> Look {
    Look {
        node,
        state,
        element,
        other,
    }
}

fn colours(page: &Page) -> Vec<u32> {
    page.items
        .iter()
        .map(|item| {
            let colour = match item {
                Item::Quad(index) => page.quads[*index as usize].colour,
                Item::Glyph(glyph) => glyph.colour,
                Item::Outlined(outlined) => outlined.colour,
                other => panic!("no colour: {other:?}"),
            };
            u32::from_be_bytes(colour)
        })
        .collect()
}

const CLEAR: u32 = 0;
const RED: u32 = 0xff0000ff;
const BLUE: u32 = 0x0000ffff;
const GREY: u32 = 0x808080ff;

#[test]
fn a_state_gives_a_picture_another_tint_and_no_other_colour() {
    let (drawing, photo) = pictures::tinted([BLUE, CLEAR]);
    let known = pictures::having(&photo);
    let looks = [
        look(7, State::Over, 7, Other::Ink([RED, CLEAR])),
        look(7, State::Held, 7, Other::Tint([GREY, CLEAR])),
    ];
    let manner = Manner {
        scheme: Scheme::Light,
        scale: 1.,
        by: [0.; 2],
        looks: &looks,
        lines: &[],
        colours: Colours::default(),
    };
    let (page, _) = lower_rest(&[drawing], &[], &known, &Vectors::default(), manner);
    let tint = |state| {
        let page = page.clone().while_in(&[(state, 7)]);
        u32::from_be_bytes(page.images[0].tint.unwrap())
    };
    assert_eq!([State::Over, State::Held].map(tint), [BLUE, GREY]);
}

#[test]
fn a_page_in_a_state_is_the_page_with_what_that_state_says() {
    let looks = [
        look(7, State::Over, 7, Other::Background([RED, CLEAR])),
        look(7, State::Over, 7, Other::Border(0b1111, [BLUE, CLEAR])),
        look(7, State::Held, 3, Other::Background([BLUE, CLEAR])),
    ];
    let page = page(&[boxed(paint(CLEAR, GREY))], &looks);
    let mut live = Live::default();
    // The background is in the page though it is clear at rest.
    assert_eq!(colours(&live.take(page, &[], &[])), [CLEAR, GREY]);
    let over = live.turn(&[(State::Over, 7)], &[]).unwrap();
    assert_eq!(colours(&over), [RED, BLUE]);
    // A press covers what it says and nothing else, in whichever order they came.
    let held = live
        .turn(&[(State::Held, 3), (State::Over, 7)], &[])
        .unwrap();
    assert_eq!(colours(&held), [BLUE, BLUE]);
    // A state that changes nothing draws nothing again.
    let other = [(State::Keyed, 7), (State::Over, 7), (State::Held, 3)];
    assert!(live.turn(&other, &[]).is_none());
    assert_eq!(colours(&live.turn(&[], &[]).unwrap()), [CLEAR, GREY]);
}

#[test]
fn a_new_page_is_shown_in_the_states_that_its_elements_are_in() {
    let looks = [look(7, State::Over, 7, Other::Background([RED, CLEAR]))];
    let mut live = Live::default();
    let over = [(State::Over, 7)];
    assert!(live.turn(&over, &[]).is_none());
    let page = page(&[boxed(paint(GREY, GREY))], &looks);
    assert_eq!(colours(&live.take(page.clone(), &over, &[])), [RED, GREY]);
    assert!(live.turn(&over, &[]).is_none());
    assert_eq!(colours(&live.take(page, &[], &[])), [GREY, GREY]);
    assert!(live.turn(&over, &[]).is_some());
}

#[test]
fn a_look_of_some_sides_changes_those() {
    let to = |sides| [look(7, State::Over, 7, Other::Border(sides, [RED, CLEAR]))];
    let over = |sides| {
        let page = page(&[boxed(paint(CLEAR, GREY))], &to(sides));
        let over = page.while_in(&[(State::Over, 7)]);
        over.borders[0].colours.map(u32::from_be_bytes)
    };
    assert_eq!(over(0b0001), [RED, CLEAR, GREY, CLEAR]);
    // What a side of no width has shows nowhere.
    assert_eq!(over(0b1100), [GREY, CLEAR, RED, RED]);
    // With all that are there it is one box still.
    let all = page(&[boxed(paint(CLEAR, GREY))], &to(0b0101));
    assert_eq!(colours(&all.while_in(&[(State::Over, 7)])), [RED]);
}

#[test]
fn a_look_changes_the_letters_that_take_the_colour_of_their_text() {
    let mut text = written("Hi", &FontStyle::default());
    let whole = page(std::slice::from_ref(&text), &[]).spelled().items.len();
    let looks = [look(text.node, State::Over, 3, Other::Ink([RED, CLEAR]))];
    let inked = page(std::slice::from_ref(&text), &looks);
    let over = inked.while_in(&[(State::Over, 3)]);
    assert_eq!(colours(&over), vec![RED; whole]);
    // Those of a run with a colour of its own keep it.
    run(&mut text).color_rgba = BLUE;
    assert_eq!(page(&[text], &looks).changes, []);
}

#[test]
fn a_box_that_a_state_fades_is_put_together_only_while_it_does() {
    let looks = [look(4, State::Over, 4, Other::Opacity(0.5))];
    let inside = |node, opacity| Drawing {
        node,
        faded: faded(4, opacity, None),
        ..boxed(paint(GREY, GREY))
    };
    let opaque = page(&[inside(4, 1.), inside(5, 1.)], &looks);
    assert_eq!(opaque.clone().while_in(&[]).fades, []);
    let over = opaque.while_in(&[(State::Over, 4)]);
    assert_eq!(
        (over.fades[0].items.clone(), over.fades[0].opacity),
        (0..4, 128)
    );
    // What is invisible at rest is there for the state that shows it.
    assert_eq!(page(&[inside(4, 0.)], &looks).items.len(), 2);
    assert_eq!(page(&[inside(4, 0.)], &[]).items.len(), 0);
}

#[test]
fn what_plays_covers_the_states_and_is_shown_as_it_goes_on() {
    let play = |colour, opacity| {
        let colour = Look::played(4, Other::Background([colour, CLEAR]));
        [colour, Look::played(4, Other::Opacity(opacity))]
    };
    let mut looks = vec![look(4, State::Over, 4, Other::Background([RED, CLEAR]))];
    looks.extend(play(CLEAR, 1.));
    let drawing = Drawing {
        node: 4,
        faded: faded(4, 1., None),
        ..boxed(paint(CLEAR, GREY))
    };
    let mut live = Live::default();
    let over = [(State::Over, 4)];
    let first = live.take(page(&[drawing], &looks), &over, &play(BLUE, 0.5));
    assert_eq!(colours(&first), [BLUE, GREY]);
    assert_eq!(first.fades[0].opacity, 128);
    assert!(live.turn(&over, &play(BLUE, 0.5)).is_none());
    let next = live.turn(&over, &play(GREY, 0.25)).unwrap();
    assert_eq!(
        (colours(&next), next.fades[0].opacity),
        (vec![GREY, GREY], 64)
    );
    let last = live.turn(&over, &[]).unwrap();
    assert_eq!((colours(&last), last.fades), (vec![RED, GREY], vec![]));
    // The page says nothing of this node.
    assert!(
        live.turn(&over, &[Look::played(5, Other::Opacity(0.))])
            .is_none()
    );
}

#[test]
fn a_change_on_its_way_is_between_what_it_leaves_and_what_it_comes_to() {
    let looks = [
        look(4, State::Held, 4, Other::Opacity(0.)),
        look(7, State::Over, 7, Other::Background([RED, CLEAR])),
        look(7, State::Held, 7, Other::Background([BLUE, CLEAR])),
    ];
    let page = page(
        &[Drawing {
            faded: faded(4, 1., None),
            ..boxed(paint(CLEAR, GREY))
        }],
        &looks,
    );
    let turned = |over: f32, held: f32| {
        let page = page.clone().turned(|look| match look.state {
            State::Over => over,
            _ => held,
        });
        (colours(&page)[0], page.fades.first().map(|it| it.opacity))
    };
    // A clear colour is no black.
    assert_eq!(turned(0.5, 0.), (0xff000080, None));
    assert_eq!(turned(1., 0.5), (0x800080ff, Some(128)));
    assert_eq!(turned(0.5, 1.), (BLUE, Some(0)));
    // What a spring has beyond its end is no other colour.
    assert_eq!(turned(1.2, -0.1), (RED, None));
}
