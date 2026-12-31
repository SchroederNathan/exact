use super::*;
use crate::{
    Colours, Look, Manner, Other, Pictures, State, Vectors, lower, lower_rest,
    tests::{run, written},
};
use exact_layout::FontStyle;
use exact_painted::{Cast, Faded};
use exact_scene::Paint;

const RED: u32 = 0xff00_00ff;

fn manner(looks: &[Look]) -> Manner<'_> {
    Manner {
        scheme: Scheme::Light,
        scale: 2.,
        by: [0.; 2],
        looks,
        lines: &[],
        colours: Colours::default(),
    }
}

fn kept(list: &[Drawing], looks: &[Look]) -> Page {
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let (page, refused) = lower_rest(list, &[], &pictures, &vectors, manner(looks));
    assert_eq!(refused, [""; 0]);
    page
}

fn number(page: &Page) -> u64 {
    let [Item::Letters(0)] = page.items[..] else {
        panic!("not one kept text: {:?}", page.items);
    };
    page.texts[0].letters.number
}

#[test]
fn a_text_is_lowered_again_only_when_it_looks_otherwise() {
    let mut text = written("Kept", &FontStyle::default());
    let first = number(&kept(&[text.clone()], &[]));
    assert_eq!(number(&kept(&[text.clone()], &[])), first);
    let spelled = |text: &Drawing| {
        let list = std::slice::from_ref(text);
        let (pictures, vectors) = (Pictures::default(), Vectors::default());
        lower(list, &[], &pictures, &vectors, Scheme::Light, 2.).unwrap()
    };
    let mut seen = vec![first];
    let changes: [fn(&mut Drawing); 4] = [
        |text| text.rectangle.0 += 1.,
        |text| text.colour = Some([RED; 2]),
        |text| run(text).decorations = 1,
        |text| run(text).glyphs.truncate(2),
    ];
    for change in changes {
        change(&mut text);
        let page = kept(&[text.clone()], &[]);
        assert!(!seen.contains(&number(&page)));
        seen.push(number(&page));
        assert_eq!(page.spelled(), spelled(&text));
    }
}

#[test]
fn a_text_that_a_state_changes_is_not_kept() {
    let text = written("Hover", &FontStyle::default());
    let look = Look {
        node: text.node,
        state: State::Over,
        element: 3,
        other: Other::Ink([RED; 2]),
    };
    assert!(kept(&[text], &[look]).texts.is_empty());
}

#[test]
fn a_text_that_no_page_shows_is_forgotten() {
    let mut texts = [
        written("Stays", &FontStyle::default()),
        written("Goes", &FontStyle::default()),
    ];
    texts[1].node += 1;
    let count = || LOWERED.with_borrow(|texts| texts.known.len());
    kept(&texts, &[]);
    let before = count();
    for _ in 0..2 * KEPT {
        kept(&texts[..1], &[]);
    }
    assert_eq!((before, count()), (2, 1));
}

#[test]
fn a_text_with_new_lines_takes_the_place_of_the_last() {
    let text = written("Again and again", &FontStyle::default());
    for _ in 0..3 {
        let mut text = text.clone();
        text.glyphs = text.glyphs.map(|lines| Arc::new((*lines).clone()));
        kept(&[text], &[]);
    }
    assert_eq!(LOWERED.with_borrow(|texts| texts.known.len()), 1);
}

#[test]
fn a_letter_that_the_host_gives_later_is_drawn() {
    use crate::{Face, Letter, LetterKey};
    let mut text = written("II", &FontStyle::default());
    let run = run(&mut text);
    run.face_index = Face::lent(7).index();
    let key = LetterKey {
        face: run.face_index,
        size: run.size_bits,
        glyph: run.glyphs[0].gid,
    };
    let (vectors, mut pictures, list) = (Vectors::default(), Pictures::default(), [text]);
    pictures.letter(key, Letter::Form([].into()));
    let page = |pictures: &Pictures| {
        let (page, refused) = lower_rest(&list, &[], pictures, &vectors, manner(&[]));
        (page.spelled(), refused)
    };
    assert_eq!(page(&pictures).0.items, []);
    let number = pictures.insert("letter", [48, 48]);
    pictures.letter(key, Letter::Picture(number, [0.2, -14., 16.2, 2.]));
    assert_eq!(page(&pictures).0.items.len(), 2);
    // Its face can be another one from here on.
    pictures.forget_letters();
    assert_eq!(page(&pictures).1.len(), 1);
}

#[test]
fn a_text_in_what_casts_a_shadow_is_not_kept() {
    let casts = vec![Cast {
        offset: [0., 4.],
        deviation: 6.,
        colours: [0x0000_0080; 2],
    }];
    let around = Faded {
        node: 1,
        opacity: 1.,
        within: None,
        around: None,
        casts,
    };
    let inner = Faded {
        node: 2,
        around: Some(Arc::new(around.clone())),
        casts: vec![],
        ..around
    };
    let card = Drawing {
        rectangle: (0., 0., 200., 80.),
        ..crate::tests::boxed(Paint {
            background_light: 0xffff_ffff,
            ..Paint::default()
        })
    };
    let faded = Some(Arc::new(inner));
    let list = [card, written("Total", &FontStyle::default())];
    let list = list.map(|drawing| Drawing {
        faded: faded.clone(),
        ..drawing
    });
    let (pictures, vectors) = (Pictures::default(), Vectors::default());
    let page = lower(&list, &[], &pictures, &vectors, Scheme::Light, 2.);
    assert_eq!(kept(&list, &[]), page.unwrap());
}
