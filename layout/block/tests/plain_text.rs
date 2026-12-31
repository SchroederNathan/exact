//! A short text that fits its width has the line that a paragraph gives it. A page laid out in a
//! session, where such a text has no paragraph, is compared with one laid out without a cache,
//! where each text has one.
use crate::{common::*, end_to_end_reuse_and_receipts::boxes, policies::balance, uncached};
use exact_layout::*;
use exact_layout_block::BlockFrame;
use std::ops::Range;

/// xorshift64*.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
}

/// A face with letters of many widths, a ligature (`fi`), a letter of two glyphs (`m`) and one
/// without a width (`_`). `W` is in the second face, `Y` in the third, `X` parts its text between
/// two faces, and a text with a `Z` is answered in the second whatever face it was asked for in.
/// A glyph tells which face and script were asked for.
#[derive(Clone)]
struct Letters;

const SECOND: u32 = 1;
const THIRD: u32 = 2;

impl Shaper for Letters {
    fn shape(&mut self, request: &ShapeRequest<'_>) -> ShapedRun {
        let text = &request.paragraph[request.target.clone()];
        let size = request.font.size();
        let mut glyphs = Vec::new();
        let mut cut = Vec::new();
        let mut letters = text.char_indices().peekable();
        while let Some((at, letter)) = letters.next() {
            if letter == '\u{ad}' {
                continue;
            }
            let joined = letter == 'f' && letters.next_if(|next| next.1 == 'i').is_some();
            let code = letter as u32 + u32::from(joined);
            let advance = match letter {
                '_' => 0.,
                _ => size * (3 + code % 7) as f32 / 9.7,
            };
            for part in 0..1 + u32::from(letter == 'm') {
                glyphs.push(Glyph {
                    id: code + part + 1000 * request.font.0 + 10_000 * request.script.0,
                    advance,
                    x_offset: part as f32,
                    y_offset: (code % 3) as f32,
                    cluster: (request.target.start + at) as u32,
                });
            }
            cut.push(code % 5 == 0);
        }
        if request.level.0 % 2 == 1 {
            glyphs.reverse();
        }
        let second = text.contains('Z');
        ShapedRun {
            glyphs: glyphs.into(),
            font: if second { FontId(SECOND) } else { request.font }.at_size(size),
            unsafe_to_break: Some(cut.clone()),
            unsafe_to_concat: Some(cut),
        }
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        let size = font.size();
        FontMetrics {
            // The first two are equally tall.
            ascent: size * if font.0 == THIRD { 1.13 } else { 0.93 },
            descent: size * 0.24,
            line_gap: size * 0.1,
            ..DeterministicShaper { em: size }.metrics(font)
        }
    }
    fn primary(&mut self, style: &FontStyle) -> FontId {
        style.font.at_size(style.size)
    }
    fn fallback(&mut self, text: &str, style: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        let face = |face| FontId(face).at_size(style.size);
        let whole = match text {
            _ if text.contains('W') => SECOND,
            _ if text.contains('Y') => THIRD,
            _ => style.font.0,
        };
        match text.find('X') {
            Some(at) if at > 0 => vec![(0..at, face(whole)), (at..text.len(), face(SECOND))],
            _ if text.is_empty() => vec![],
            _ => vec![(0..text.len(), face(whole))],
        }
    }
    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }
    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

fn frame(kind: &QuestionKind) -> BlockFrame {
    BlockFrame::new(kind)
        .with_paragraph_clamping()
        .with_inline_policies(None, Some(balance()))
}

fn solvers() -> SolverRegistry {
    let mut solvers = registry();
    solvers.block = |_, kind| Ok(Box::new(frame(kind).with_font_services(Box::new(Letters))));
    solvers
}

/// Without a face's own metrics, each is measured by the size it is asked for in.
fn solvers_without_metrics() -> SolverRegistry {
    let mut solvers = registry();
    solvers.block = |_, kind| Ok(Box::new(frame(kind)));
    solvers
}

/// Mostly words that a line of its own can hold, with now and then a character or a style that
/// only a paragraph handles.
fn text(rng: &mut Rng) -> String {
    let plain: Vec<char> = "aaabbccddeeffighijklmnoorrsstu.,:-'(1370)WYZ_!?;/$%&@#\""
        .chars()
        .collect();
    let other: Vec<char> = "\t\n\u{ad}\u{a0}éאب👍X\u{301}\u{200d}".chars().collect();
    let words = rng.below(6) + usize::from(!rng.one_in(9));
    let mut text = String::new();
    for word in 0..words {
        if word > 0 || rng.one_in(9) {
            text.push(' ');
        }
        for _ in 0..rng.below(7) {
            let odd = rng.one_in(50);
            text.push(rng.of(if odd { &other } else { &plain }));
        }
    }
    if rng.one_in(30) {
        text = text.repeat(30);
    }
    text
}

fn text_style(rng: &mut Rng) -> TextStyle {
    let mut style = TextStyle::default();
    style.font.size = rng.of(&[16., 15., 13.4]);
    style.line_height = rng.of(&[None, None, Some(px(20)), Some(px(9)), Some(px(0))]);
    style.text_align = rng.of(&[
        TextAlign::Start,
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::End,
        TextAlign::Justify,
    ]);
    match rng.below(28) {
        0 => style.letter_spacing = px(rng.of(&[1, -1, -6])),
        1 => style.word_spacing = px(2),
        2 => style.white_space = WhiteSpace::Pre,
        3 | 20 | 21 => style.white_space = WhiteSpace::PreWrap,
        4 => style.white_space = WhiteSpace::PreLine,
        5 => style.white_space = WhiteSpace::BreakSpaces,
        6 | 7 => style.white_space = WhiteSpace::Nowrap,
        8 => style.properties_mut().indent.amount = LengthValue::Px(5.),
        9 if style.line_height.is_none() => {
            style.properties_mut().line_height_number = Some(1.45);
        }
        10 => style.unicode_bidi = UnicodeBidi::Isolate,
        11 => style.unicode_bidi = UnicodeBidi::Plaintext,
        12 => style.unicode_bidi = UnicodeBidi::BidiOverride,
        13 => style.vertical_align = VerticalAlign::Super,
        14 => style.overflow_wrap = OverflowWrap::Anywhere,
        15 => style.word_break = rng.of(&[WordBreak::BreakAll, WordBreak::KeepAll]),
        16 | 17 => style.text_wrap = rng.of(&[TextWrap::Balance, TextWrap::Nowrap]),
        18 => style.overflow_wrap = OverflowWrap::BreakWord,
        19 => style.line_break = rng.of(&[LineBreak::Anywhere, LineBreak::Strict]),
        22 => {
            let ends = [None, Some(px(3)), Some(px(12))];
            style.properties_mut().trim = [rng.of(&ends), rng.of(&ends)];
        }
        23 => style.properties_mut().line_room = px(rng.of(&[4, -2])),
        _ => (),
    }
    style
}

fn box_style(rng: &mut Rng) -> BoxStyle {
    let mut style = block();
    match rng.below(20) {
        0 => style.padding = [LengthValue::Px(3.); 4],
        1 => {
            style.border = LayoutSides {
                left: px(2),
                top: px(1),
                ..Default::default()
            }
        }
        2 => style.overflow = [Overflow::Hidden; 2],
        3 => style.overflow = [Overflow::Auto; 2],
        4 => style.margin = [LengthValue::Px(4.); 4],
        5 => style.size[1] = LengthValue::Px(7.),
        6 => style.size[0] = LengthValue::Px(80.),
        7 => style.writing.direction = Direction::Rtl,
        8 => style.writing.mode = WritingMode::VerticalRl,
        9 => {
            style.float = FloatSide::Left;
            style.size[0] = LengthValue::Px(30.);
        }
        10 => style.size[0] = LengthValue::Keyword(SizeKeyword::FitContent),
        11 => style.display = Display::Flex,
        _ => (),
    }
    style
}

/// A page of texts, or one text whose box is the page.
fn page(rng: &mut Rng) -> (SimpleTree, NodeKey) {
    let mut tree = SimpleTree::default();
    let alone = rng.one_in(3);
    let mut outer = if alone { box_style(rng) } else { block() };
    // Items of a row are asked for their own widths first.
    if !alone && rng.one_in(2) {
        outer.display = Display::Flex;
    }
    let root = tree.insert(None, outer);
    let boxes = if alone { 0 } else { 1 + rng.below(5) };
    let mut boxes: Vec<_> = (0..boxes)
        .map(|_| tree.insert(Some(root), box_style(rng)))
        .collect();
    if alone {
        boxes.push(root);
    }
    for node in boxes {
        tree.set_text(node, text(rng).as_str().into());
        let mut style = text_style(rng);
        if tree.style(node).writing.direction == Direction::Rtl {
            // An indent there is refused.
            style.properties = None;
        }
        tree.set_text_style(node, style);
        if rng.one_in(4) {
            tree.set_paragraph_limit(node, core::num::NonZeroU32::new(1 + rng.below(2) as u32));
        }
    }
    (tree, root)
}

/// A box with the text and the style it had.
type Texted = (NodeKey, String, TextStyle);

/// Lays the page out, and counts the runs that are asked for and the work.
fn lay_out(
    job: &mut LayoutJob,
    root: NodeKey,
    space: ConstraintSpace,
    slice: u32,
) -> (CanonicalTree, usize, u32) {
    job.start(root, space, Solver::Block).unwrap();
    let (mut asked, mut spent) = (0, 0);
    loop {
        let mut budget = Budget::new(slice);
        let poll = job.step(&mut budget);
        spent += budget.spent;
        match poll {
            Poll::Done(page) => {
                let page = canonicalize_fragment_tree(job.arena(), page.root);
                return (page, asked, spent);
            }
            Poll::Refused(reason) => panic!("{reason:?}"),
            Poll::Yielded => (),
            Poll::NeedsShaping(batch) => {
                for (ticket, input) in batch.requests {
                    asked += 1;
                    let run = Letters.shape(&input.request());
                    job.deliver_shaping(ticket, Ok(run)).unwrap();
                }
            }
        }
    }
}

/// Changes a text or its style, or takes the last change back.
fn edit(job: &mut LayoutSession, root: NodeKey, rng: &mut Rng, was: &mut Option<Texted>) {
    let node = match job.tree().children(root) {
        [] => root,
        children => rng.of(children),
    };
    let now = (
        node,
        job.tree().text(node).to_owned(),
        job.tree().text_style(node).clone(),
    );
    let (node, text, style) = match was.take() {
        Some(was) if rng.one_in(2) => was,
        _ if rng.one_in(2) => (node, text(rng), now.2.clone()),
        _ => {
            let mut style = text_style(rng);
            if job.tree().style(node).writing.direction == Direction::Rtl {
                style.properties = None;
            }
            (node, now.1.clone(), style)
        }
    };
    *was = Some(now);
    let _ = job.write(move |tree| {
        tree.set_text(node, text.as_str().into());
        tree.set_text_style(node, style);
    });
}

fn within(width: Available) -> ConstraintSpace {
    ConstraintSpace::root([width, Available::MaxContent], EnvRevision(1))
}
fn wide(units: i32) -> ConstraintSpace {
    within(Available::Definite(LayoutUnit::from_raw(units)))
}

fn compare(seeds: Range<u64>) {
    for seed in seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (tree, root) = page(&mut rng);
        let solvers = rng.of(&[solvers as fn() -> _, solvers, solvers_without_metrics]);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers());
        let mut width = 64 * (20 + rng.below(500) as i32);
        let mut was = None;
        for turn in 0..5 {
            if turn > 0 && rng.one_in(2) {
                edit(&mut job, root, &mut rng, &mut was);
            }
            let slice = rng.of(&[1, 64, u32::MAX]);
            let space = match rng.below(6) {
                0 => within(Available::MaxContent),
                1 => within(Available::MinContent),
                _ => wide(width),
            };
            let (here, _, _) = lay_out(&mut job, root, space, slice);
            let there = uncached::solve_with(&mut Letters, job.tree(), root, space, &solvers());
            let text = job.tree().text(root);
            assert_eq!(
                boxes(&here),
                boxes(&there),
                "seed {seed}, turn {turn}, {text:?}"
            );
            // A line that fits exactly, or by a unit, or not.
            let lines: Vec<_> = here.lines.iter().flat_map(|lines| lines.iter()).collect();
            width = if lines.is_empty() || rng.one_in(3) {
                64 * rng.below(600) as i32
            } else {
                rng.of(&lines).used.raw() + rng.below(3) as i32 - 1
            };
            width = width.max(0);
        }
    }
}

#[test]
fn short_texts_have_the_lines_of_a_paragraph() {
    compare(0..1500);
}

#[test]
#[ignore = "hourly: compares 60,000 generated pages"]
fn many_short_texts_have_the_lines_of_a_paragraph() {
    compare(1500..61_500);
}

/// A page with one text, its style and its box as wide as the page.
fn one(text: &str, style: TextStyle) -> (LayoutSession, NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, block());
    tree.set_text(root, text.into());
    tree.set_text_style(root, style);
    let job = LayoutReleases::default().into_job(1, 1, tree, solvers());
    (job, root)
}

#[test]
fn a_short_text_takes_less_work_than_a_paragraph_and_is_shaped_once() {
    let paragraph = TextStyle {
        letter_spacing: LayoutUnit::from_raw(1),
        ..Default::default()
    };
    let [plain, general] = [TextStyle::default(), paragraph].map(|style| {
        let (mut job, root) = one("37 people like this", style);
        let mut work = Vec::new();
        let widths = [
            (wide(64 * 400), 1),
            (within(Available::MaxContent), 0),
            (within(Available::MinContent), 0),
            (wide(64 * 300), 0),
            (wide(64 * 60), 0),
            (wide(64 * 400), 0),
        ];
        for (space, runs) in widths {
            let (_, asked, spent) = lay_out(&mut job, root, space, 1);
            assert_eq!(asked, runs, "{space:?}");
            work.push(spent);
        }
        work
    });
    for turn in 0..2 {
        assert!(plain[turn] * 2 < general[turn], "{plain:?} {general:?}");
    }
}

#[test]
fn seeded_line_a_unit_off_is_refused() {
    let style = TextStyle {
        text_align: TextAlign::Right,
        ..Default::default()
    };
    let (mut job, root) = one("37 people like this", style);
    let (here, _, _) = lay_out(&mut job, root, wide(64 * 400), 64);
    let there = uncached::solve_with(
        &mut Letters,
        job.tree(),
        root,
        wide(64 * 400 + 1),
        &solvers(),
    );
    assert_ne!(boxes(&here)[0].2, boxes(&there)[0].2);
}
