//! The lines under a text and through it.
use crate::{Item, Quad, Scheme, Shape};
use exact_painted::LineInk;
use exact_scene::exgl::{ExglGlyph, ExglRun};
use exact_uniform_text::{crossing, line_through, lines};

/// The bits of a run's decorations for a line under it and one through it.
pub(crate) const UNDERLINE: u8 = 1;
pub(crate) const LINE_THROUGH: u8 = 2;

/// Where a run's letters are on the page, and the colour of a line that has none of its own.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The top left corner of the text, in points.
    pub corner: [f32; 2],
    pub scale: f32,
    pub group: u32,
    pub colour: [u8; 4],
}

/// The lines that go under a run's letters and over them.
#[derive(Default)]
pub(crate) struct Rules {
    pub under: Vec<Quad>,
    pub over: Vec<Quad>,
    /// How many of the first under the letters, and of the last over them, have a colour of their own.
    pub own: [usize; 2],
}

/// The lines of a run whose letters are `letters`. `inks` is what some of a paragraph's words say of
/// theirs.
pub(crate) fn rules(
    run: &ExglRun,
    letters: &[Item],
    place: Place,
    (inks, scheme): (&[LineInk], Scheme),
) -> Rules {
    let mut out = Rules::default();
    if run.decorations == 0 {
        return out;
    }
    let ink = |glyph: &ExglGlyph| inks.iter().position(|ink| glyph.source_start < ink.end);
    for glyphs in run.glyphs.chunk_by(|a, b| ink(a) == ink(b)) {
        let ink = ink(&glyphs[0]).map_or_else(LineInk::default, |at| inks[at]);
        let own = [ink.under, ink.through].map(|own| Some(own?[scheme as usize].to_be_bytes()));
        let [under, over] = straight(run, glyphs, letters, place, (own, ink.offset));
        if own[0].is_some() {
            out.own[0] += under.len();
            out.under.splice(..0, under);
        } else {
            out.under.extend(under);
        }
        let after = match own[1].is_some() {
            true => out.over.len(),
            false => out.over.len() - out.own[1],
        };
        out.own[1] += if own[1].is_some() { over.len() } else { 0 };
        out.over.splice(after..after, over);
    }
    out
}

/// The lines under and over some letters of a run, in whole device pixels down. CSS leaves their places
/// open, and these are Chrome's.
fn straight(
    run: &ExglRun,
    glyphs: &[ExglGlyph],
    letters: &[Item],
    place: Place,
    ([under_ink, over_ink], offset): ([Option<[u8; 4]>; 2], Option<f32>),
) -> [Vec<Quad>; 2] {
    let Place {
        corner,
        scale,
        group,
        colour,
    } = place;
    let [mut under, mut over] = [vec![], vec![]];
    let line = |left: f32, top: f32, right: f32, thickness: f32, own: Option<[u8; 4]>| Quad {
        outer: Shape {
            edges: [left, top, right, top + thickness],
            ..Shape::default()
        },
        hole: Shape::default(),
        group,
        colour: own.unwrap_or(colour),
    };
    let size = f32::from_bits(run.size_bits);
    let baseline = ((corner[1] + glyphs[0].y) * scale + 0.5).floor();
    let ends = glyphs
        .iter()
        .map(|glyph| [glyph.x, glyph.x + glyph.advance]);
    let ends = ends.fold([f32::MAX, f32::MIN], |[left, right], [start, end]| {
        [left.min(start), right.max(end)]
    });
    let [left, right] = ends.map(|x| (corner[0] + x) * scale);
    let [middle, long] = line_through(size).map(|length| length * scale);
    let thickness = long.floor().max(1.);
    if run.decorations & UNDERLINE != 0 {
        let below = offset.map_or_else(
            || (long / 2.).ceil().max(1.),
            |offset| (offset * scale).round(),
        );
        // A letter that crosses the line stands in a gap (CSS Text Decoration 4,
        // `text-decoration-skip-ink`). On each side the gap is wider than its ink by the line's
        // thickness, up to 13 device pixels.
        let clear = thickness.min(13.);
        let within = [below, below + thickness].map(f64::from);
        let gap = |letter: &Item| {
            let (inked, left) = match letter {
                Item::Glyph(it) => (crossing(&lines(&it.key)?, within)?, it.origin[0]),
                Item::Outlined(it) => (it.outline.crossing(within)?, it.origin[0]),
                _ => return None,
            };
            let [from, to] = inked.map(|x| x as f32);
            let edges = [from - clear, to + clear];
            Some(edges.map(|x| (left as f32 + x - 0.5).ceil()))
        };
        let mut gaps: Vec<_> = letters.iter().filter_map(gap).collect();
        gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut from = left;
        for [start, end] in gaps.into_iter().chain([[right, right]]) {
            if start.min(right) > from {
                let top = baseline + below;
                under.push(line(from, top, start.min(right), thickness, under_ink));
            }
            from = from.max(end);
        }
    }
    if run.decorations & LINE_THROUGH != 0 {
        let top = (baseline - middle - thickness / 2. + 0.5).floor();
        over.push(line(left, top, right, thickness, over_ink));
    }
    [under, over]
}

#[cfg(test)]
#[path = "rules_tests.rs"]
mod tests;
