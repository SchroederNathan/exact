//! What a link in a text looks like: as a browser draws one that the page gives no look.
use crate::rules::UNDERLINE;
use exact_scene::exgl::{ExglDocument, ExglRun};
use std::{mem, ops::Range};

/// CSS's `LinkText` where the scheme is light, and where it is dark, as Chrome has them.
const INK: [u32; 2] = [0x0000_eeff, 0x9e9e_ffff];

/// Underlines the links of a text, and gives them their colour, or that of `forced`. `links` are byte ranges
/// in its words.
pub fn mark_links(
    text: &mut ExglDocument,
    links: &[Range<usize>],
    dark: bool,
    forced: Option<u32>,
) {
    for line in &mut text.lines {
        // The space that ends a line hangs past it, and a browser underlines none of it.
        let words = text.source_text.as_bytes();
        let glyphs = line.runs.iter().flat_map(|run| &run.glyphs).map(source);
        let seen = glyphs.filter(|at| words.get(*at as usize) != Some(&b' '));
        let last = seen.max().unwrap_or(0);
        let inside = |at| at <= last && links.iter().any(|link| link.contains(&(at as usize)));
        for run in mem::take(&mut line.runs) {
            let same = |a: &_, b: &_| inside(source(a)) == inside(source(b));
            line.runs.extend(run.glyphs.chunk_by(same).map(|glyphs| {
                let mut part = ExglRun {
                    glyphs: glyphs.to_vec(),
                    ..run
                };
                if inside(source(&glyphs[0])) {
                    part.color_rgba = forced.unwrap_or(INK[usize::from(dark)]);
                    part.decorations |= UNDERLINE;
                }
                part
            }));
        }
    }
}

/// The bytes of each link in `words`. The scene's row of `links` has a line for each, with where it starts,
/// how long it is and its address. The first two count UTF-16 units.
pub fn link_bytes(words: &str, links: &str) -> Vec<Range<usize>> {
    let byte = |units: usize| {
        let mut before = 0;
        let mut letters = words.char_indices();
        let at = letters.find(|(_, letter)| {
            let here = before >= units;
            before += letter.len_utf16();
            here
        });
        at.map_or(words.len(), |(byte, _)| byte)
    };
    let link = |line: &str| {
        let mut parts = line.splitn(3, ':').map(str::parse);
        let (start, length): (usize, usize) = (parts.next()?.ok()?, parts.next()?.ok()?);
        Some(byte(start)..byte(start + length))
    };
    links.lines().filter_map(link).collect()
}

fn source(glyph: &exact_scene::exgl::ExglGlyph) -> u32 {
    glyph.source_start
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_scene::exgl::{ExglGlyph, ExglLine};

    #[test]
    fn the_scene_counts_the_letters_of_a_link_in_utf_16() {
        let links = "0:2:https://example.org/a:b\n6:3:https://example.org/\n";
        let words = "\u{1f30e} \u{e9}t\u{e9} map";
        let bytes = link_bytes(words, links);
        assert_eq!(
            bytes
                .iter()
                .map(|it| &words[it.clone()])
                .collect::<Vec<_>>(),
            ["\u{1f30e}", " ma"]
        );
    }

    #[test]
    fn only_the_words_of_a_link_have_its_look() {
        let glyph = |at| ExglGlyph {
            source_start: at,
            source_end: at + 1,
            ..Default::default()
        };
        let run = |bytes: Range<u32>| ExglRun {
            glyphs: bytes.map(glyph).collect(),
            ..Default::default()
        };
        let mut text = ExglDocument {
            lines: vec![ExglLine {
                runs: vec![run(0..6), run(6..9)],
                ..Default::default()
            }],
            ..Default::default()
        };
        mark_links(&mut text, &[2..4, 6..9], true, None);
        let runs = text.lines[0].runs.iter();
        let runs = runs.map(|run| (run.glyphs.len(), run.color_rgba, run.decorations));
        let (link, plain) = ((INK[1], UNDERLINE), (0, 0));
        let expected = [(2, plain), (2, link), (2, plain), (3, link)];
        let expected = expected.map(|(count, (ink, line))| (count, ink, line));
        assert_eq!(runs.collect::<Vec<_>>(), expected);
    }

    #[test]
    fn the_space_that_ends_a_line_has_no_line_under_it() {
        let glyphs = (0..4).map(|at| ExglGlyph {
            source_start: at,
            ..Default::default()
        });
        let run = ExglRun {
            glyphs: glyphs.collect(),
            ..Default::default()
        };
        let mut text = ExglDocument {
            source_text: "a b ".into(),
            lines: vec![ExglLine {
                runs: vec![run],
                ..Default::default()
            }],
            ..Default::default()
        };
        mark_links(&mut text, &[0..4], false, None);
        let runs = text.lines[0].runs.iter();
        let runs = runs.map(|run| (run.glyphs.len(), run.decorations));
        assert_eq!(runs.collect::<Vec<_>>(), [(3, UNDERLINE), (1, 0)]);
    }
}
