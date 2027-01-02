//! What each character is before each other one, so that most texts are read from a table and not
//! shaped.
//!
//! In every bundled font but Inter, the next character alone decides the glyph and the advance of
//! the characters below, and whether the text may be cut between the two. The one exception is a
//! colon between digits: every other rule of these fonts that looks further needs a mark. The
//! files are part of the crate, so a test of every three characters in a row holds for them all
//! (`tests/pairs.rs`).
use exact_layout::{FontId, Glyph, ShapedRun};

/// How many characters have a [`place`].
const MOST: usize = 96 + 95 + MARKS.len();
const MARKS: [char; 9] = ['–', '—', '‘', '’', '“', '”', '•', '…', '€'];

/// The place in the table of printable ASCII, of the rest of Latin-1, and of a few more signs.
fn place(ch: char) -> Option<usize> {
    match ch {
        ' '..='~' => Some(ch as usize - 0x20),
        // A soft hyphen, which has no glyph.
        '\u{ad}' => None,
        '\u{a0}'..='\u{ff}' => Some(95 + ch as usize - 0xa0),
        _ => MARKS.iter().position(|&mark| mark == ch).map(|at| 191 + at),
    }
}

/// A character before another, or at the end of a text.
#[derive(Clone, Copy)]
pub(crate) struct Step {
    /// In the font's units.
    pub advance: i16,
    /// Whether the text may not be cut between the two, or another put after the first.
    pub unsafe_to_break: bool,
    pub unsafe_to_concat: bool,
}

struct Row {
    glyph: u32,
    steps: [Option<Step>; MOST + 1],
}

/// The pairs that one face has shaped, by their first characters.
pub(crate) struct Pairs {
    rows: [Option<Box<Row>>; MOST],
    line_feed: Option<(u32, Step)>,
}

impl Default for Pairs {
    fn default() -> Self {
        Self {
            rows: [const { None }; MOST],
            line_feed: None,
        }
    }
}

impl Pairs {
    /// The run of a text that starts at the byte `start` of its paragraph, if its pairs decide it.
    /// `shape` gives the glyph of a character, and its step to the next one or to the end.
    pub fn read(
        &mut self,
        start: usize,
        text: &str,
        font: FontId,
        px: impl Fn(i32) -> f32,
        mut shape: impl FnMut(&str) -> (u32, Step),
    ) -> Option<ShapedRun> {
        // Preserved line breaks each form a run. Only a line feed alone
        // can use this step, so it needs no row of following characters.
        if text == "\n" {
            let (id, step) = *self.line_feed.get_or_insert_with(|| shape(text));
            return Some(ShapedRun {
                glyphs: Box::new([Glyph {
                    id,
                    advance: px(step.advance.into()),
                    x_offset: 0.,
                    y_offset: 0.,
                    cluster: start as u32,
                }]),
                font,
                unsafe_to_break: Some(vec![step.unsafe_to_break]),
                unsafe_to_concat: Some(vec![step.unsafe_to_concat]),
            });
        }
        let mut here = place(text.chars().next()?)?;
        let mut glyphs = Vec::with_capacity(text.len());
        // Layout may always cut before the first character, whatever its flags say.
        let mut breaks = Vec::with_capacity(text.len());
        let mut concats = Vec::with_capacity(text.len());
        let mut before = [false; 2];
        let mut chars = text.char_indices().peekable();
        while let Some((at, ch)) = chars.next() {
            let next = chars.peek().map(|&(_, next)| next);
            let column = next.map_or(Some(MOST), place)?;
            if let (':', Some('0'..='9')) | ('0'..='9', Some(':')) = (ch, next) {
                return None;
            }
            let row = self.rows[here].get_or_insert_with(|| {
                Box::new(Row {
                    glyph: 0,
                    steps: [None; MOST + 1],
                })
            });
            let step = match row.steps[column] {
                Some(step) => step,
                None => {
                    let end = at + ch.len_utf8() + next.map_or(0, char::len_utf8);
                    let step;
                    (row.glyph, step) = shape(&text[at..end]);
                    *row.steps[column].insert(step)
                }
            };
            glyphs.push(Glyph {
                id: row.glyph,
                advance: px(step.advance.into()),
                x_offset: 0.,
                y_offset: 0.,
                cluster: (start + at) as u32,
            });
            breaks.push(before[0]);
            concats.push(before[1]);
            before = [step.unsafe_to_break, step.unsafe_to_concat];
            here = column;
        }
        Some(ShapedRun {
            glyphs: glyphs.into(),
            font,
            unsafe_to_break: Some(breaks),
            unsafe_to_concat: Some(concats),
        })
    }
}

#[test]
fn a_line_feed_alone_uses_one_step_at_any_offset() {
    let mut pairs = Pairs::default();
    let mut calls = 0;
    for start in [3, 15] {
        let run = pairs
            .read(
                start,
                "\n",
                FontId(1),
                |v| v as f32,
                |s| {
                    assert_eq!(s, "\n");
                    calls += 1;
                    (
                        9,
                        Step {
                            advance: 42,
                            unsafe_to_break: false,
                            unsafe_to_concat: true,
                        },
                    )
                },
            )
            .unwrap();
        assert_eq!(run.glyphs[0].cluster, start as u32);
        assert_eq!(run.glyphs[0].id, 9);
        assert_eq!(run.glyphs[0].advance, 42.);
        assert_eq!(run.unsafe_to_concat.unwrap(), [true]);
    }
    assert_eq!(calls, 1);
    for text in ["\nx", "x\n"] {
        assert!(
            pairs
                .read(0, text, FontId(1), |_| 0., |_| unreachable!())
                .is_none()
        );
    }
}
