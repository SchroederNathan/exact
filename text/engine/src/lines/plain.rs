//! A short text on one line, laid out from its shaped run alone.
//!
//! What is taken here lays out as `Prepared` lays it out: `layout/block/tests/plain_text.rs`
//! compares the two. There is no table of characters, breaks or widths, so a text that does not
//! fit its width is prepared whole.
use super::{line_width, paint::extents, unit};
use crate::linebreak::{tailored, BreakKind};
use core::ops::Range;
use exact_layout::{
    fits, FontMetrics, Glyph, LayoutUnit, OverflowWrap, Rounding, Script, ShapedRun, TextAlign,
    TextIndent, TextStyle, UnicodeBidi, WhiteSpace, WordBreak, Writing,
};

/// The bytes of the longest text taken, which one poll reads.
const LONGEST: usize = 256;

/// Whether a text most likely needs more than one line of `width`. Letters are about half as wide
/// as their font's size, so few texts this long would fit.
pub fn is_long(text: &str, style: &TextStyle, width: LayoutUnit) -> bool {
    text.len() as f64 * f64::from(style.font.size) * 0.375 > width.to_f64()
}

/// The script of `text` if the whole of it is one run at the base level of a left-to-right
/// paragraph, and each of its characters stays as the source has it. `style` is the style of the
/// box that holds the text, whose `vertical-align` does not reach its lines.
pub fn plain_script(text: &str, style: &TextStyle) -> Option<Script> {
    use exact_text_tables::Script::{Common, Latin};
    let plain = style.letter_spacing == LayoutUnit::ZERO
        && style.word_spacing == LayoutUnit::ZERO
        && style.unicode_bidi == UnicodeBidi::Normal
        && style.properties.as_ref().is_none_or(|p| {
            p.indent == TextIndent::default()
                && p.trim == [None; 2]
                && p.unsupported(style, Some(Writing::default())).is_none()
        });
    if !plain || text.len() > LONGEST {
        return None;
    }
    // A space at either end or beside another one can collapse or hang.
    let mut before = b' ';
    let mut letters = false;
    for &b in text.as_bytes() {
        if !matches!(b, b' '..=b'~') || b == b' ' && before == b' ' {
            return None;
        }
        letters |= b.is_ascii_alphabetic();
        before = b;
    }
    (before != b' ').then_some(Script(if letters { Latin } else { Common } as u32))
}

/// The least and the greatest width of a text that `plain_script` takes, in a paragraph as wide as
/// `offer`. None if a space counts at the end of a line, or if the run may not be cut there.
pub fn plain_widths(
    text: &str,
    run: &ShapedRun,
    style: &TextStyle,
    offer: LayoutUnit,
) -> Option<[LayoutUnit; 2]> {
    if style.white_space == WhiteSpace::BreakSpaces {
        return None;
    }
    // Only these two let a break inside a word count for the least width.
    let anywhere = matches!(style.overflow_wrap, OverflowWrap::Anywhere)
        || style.word_break == WordBreak::BreakWord;
    let ends = tailored(text, style.into(), &[]);
    let ends = ends
        .iter()
        .filter(|end| anywhere || end.kind != BreakKind::Emergency);
    let offer = offer.to_f64();
    let (mut glyphs, mut last, mut cluster, mut pen) = (run.glyphs.iter().peekable(), 0, 0, 0.);
    // The advance up to `byte`, if the run may be cut there.
    let mut pen_at = |byte: usize| {
        while let Some(glyph) = glyphs.next_if(|glyph| (glyph.cluster as usize) < byte) {
            cluster += usize::from(glyph.cluster != last);
            last = glyph.cluster;
            pen += f64::from(glyph.advance);
        }
        let cut = byte == text.len()
            || glyphs.peek()?.cluster as usize == byte
                && !*run.unsafe_to_break.as_ref()?.get(cluster + 1)?;
        cut.then_some(pen)
    };
    let (mut least, mut start, mut end) = (LayoutUnit::ZERO, 0., 0.);
    for at in ends.map(|end| end.byte) {
        let space = text.as_bytes()[at - 1] == b' ';
        end = pen_at(at - usize::from(space))?;
        least = least.max(segment_width(start, end, line_width(end - start, offer)));
        start = pen_at(at)?;
    }
    Some([least, line_width(end, offer)])
}

/// The one line of a text that `plain_script` takes.
#[derive(Clone, Copy, Debug)]
pub struct PlainLine {
    pub origin: LayoutUnit,
    pub height: LayoutUnit,
    pub baseline: LayoutUnit,
    pub used: LayoutUnit,
    pen: f64,
}

impl PlainLine {
    /// The line of `run` if it fits `width`. The run's face and the style's have the same metrics.
    pub fn new(
        run: &ShapedRun,
        metrics: FontMetrics,
        style: &TextStyle,
        width: LayoutUnit,
    ) -> Option<Self> {
        let used = run
            .glyphs
            .iter()
            .map(|glyph| f64::from(glyph.advance))
            .sum();
        let offer = width.to_f64();
        if run.glyphs.is_empty() || !fits(used, offer) {
            return None;
        }
        let pen = match style.text_align {
            TextAlign::Center => (offer - used) / 2.,
            TextAlign::Right | TextAlign::End => offer - used,
            _ => 0.,
        };
        let extent = extents(metrics, style);
        Some(Self {
            origin: unit(pen, Rounding::Trunc),
            height: unit(extent.above + extent.below, Rounding::Ceil),
            baseline: unit(extent.above, Rounding::Trunc),
            used: line_width(used, offer),
            pen,
        })
    }

    /// Each glyph of the run with the bytes of its cluster and its inline position. The text is
    /// `end` bytes long.
    pub fn glyphs<'a>(
        &self,
        run: &'a ShapedRun,
        end: usize,
    ) -> impl Iterator<Item = (&'a Glyph, Range<usize>, LayoutUnit)> {
        let mut pen = self.pen;
        let glyphs = &run.glyphs;
        glyphs.iter().enumerate().map(move |(i, glyph)| {
            let mut after = glyphs[i..].iter().map(|glyph| glyph.cluster);
            let next = after.find(|&cluster| cluster != glyph.cluster);
            let source = glyph.cluster as usize..next.map_or(end, |cluster| cluster as usize);
            let inline = unit(pen, Rounding::Trunc);
            pen += f64::from(glyph.advance);
            (glyph, source, inline)
        })
    }
}

/// The width of a line that measures `used` and holds its run from `start` to `end`. Rounding the
/// two ends can save one unit.
pub(super) fn segment_width(start: f64, end: f64, used: LayoutUnit) -> LayoutUnit {
    let [start, end] = [start, end].map(|at| at * f64::from(LayoutUnit::SCALE));
    let measured = f64::from(used.raw());
    #[cfg(not(exact_core_no_std))]
    let ceil = |v: f64| v.ceil();
    #[cfg(exact_core_no_std)]
    let ceil = libm::ceil;
    if ceil(end - start) == measured && ceil(end) - ceil(start) < measured {
        used - LayoutUnit::from_raw(1)
    } else {
        used
    }
}
