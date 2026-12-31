//! Opt-in Tier-2 inline text layout and glyph-line wire encoding for `CoreLayoutDriver`
//! (`LLP 1186.003` D4). Default Tier-1 drivers leave `CoreLayoutDriver::inline` as `None`
//! so Tier-1 plans link zero inline shaping or wire-encoding overhead (`P9`).
use super::convert::split_overflow;
use super::*;
use core::ops::Range;
use exact_core::{
    layout_seam::FontSize,
    style_ir::{named::line_and_room, TypographyRows},
};

#[cfg(exact_text_fit)]
#[path = "inline_fit.rs"]
mod fit;
#[path = "inline_hyphens.rs"]
mod hyphens;
pub use hyphens::{Divide, LabelBreaks, DIVIDES_WORDS};

mod fragments;
use exact_core::layout_seam::driver::PlacedRuns;

/// Session-local slot populated once by [`attach_shaper`] before the first layout turn.
pub(crate) type LateShaperSlot = Rc<RefCell<Option<Rc<RefCell<dyn Shaper>>>>>;

/// The layout job and its block frames use the same session shaper.
struct LateShaper(LateShaperSlot);

impl LateShaper {
    fn with_shaper<R>(&self, f: impl FnOnce(&Rc<RefCell<dyn Shaper>>) -> R) -> R {
        let slot = self.0.borrow();
        f(slot
            .as_ref()
            .expect("Tier-2 layout driver invoked before attach_shaper"))
    }
}

impl Shaper for LateShaper {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        self.with_shaper(|s| s.borrow_mut().shape(req))
    }
    fn metrics(&mut self, font: FontId) -> FontMetrics {
        let mut m = self.with_shaper(|s| s.borrow_mut().metrics(font));
        // As a browser does. On a 1x display a fractional height can round down and cut a descender.
        if cfg!(exact_host_appkit) {
            for extent in [&mut m.ascent, &mut m.descent, &mut m.line_gap] {
                *extent = (*extent + 0.5) as u32 as f32;
            }
        }
        m
    }
    fn primary(&mut self, style: &FontStyle) -> FontId {
        self.with_shaper(|s| s.borrow_mut().primary(style))
    }
    fn fallback(
        &mut self,
        text: &str,
        style: &FontStyle,
        lang: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        self.with_shaper(|s| s.borrow_mut().fallback(text, style, lang))
    }
    fn word_boundaries(&mut self, text: &str, lang: Lang) -> Option<Segmentation> {
        self.with_shaper(|s| s.borrow_mut().word_boundaries(text, lang))
    }
    fn capabilities(&self) -> ShaperCapabilities {
        self.with_shaper(|s| s.borrow().capabilities())
    }
}

/// Per-session settled inline line IDs, host shaper, multi-run synthetic
/// inline children, and environment revision tracked transactionally for Tier-2 text.
pub(crate) struct InlineState {
    label_breaks: Option<LabelBreaks>,
    shows_every_text: bool,
    /// What a text that shrinks is measured by, where the lines of the engine show it.
    #[cfg(exact_text_fit)]
    pub(crate) fits_by: Option<Rc<RefCell<exact_core::layout_seam::TextSource>>>,
    pub(crate) shaper: Rc<RefCell<dyn Shaper>>,
    // Only drivers with a shaper link the glyph encoder and width search (P9).
    pub(crate) glyph_lines: fn(&CoreLayoutDriver, SlotId, u8) -> Option<String>,
    pub(crate) run_fragments:
        fn(&CoreLayoutDriver, SlotId, &[(SlotId, Range<usize>)]) -> Option<PlacedRuns>,
    pub(crate) tight_width: fn(&CoreLayoutDriver, SlotId, i32, i32) -> Option<i32>,
    pub(crate) env_revision: u64,
    inline_box: Rc<BoxStyle>,
    pub(crate) lines: BTreeMap<SlotId, LinesId>,
    pub(crate) run_children: BTreeMap<SlotId, Vec<NodeKey>>,
}

impl InlineState {
    fn new(shaper: Rc<RefCell<dyn Shaper>>, label_breaks: Option<LabelBreaks>) -> Self {
        let shows_every_text = shaper.borrow().shows_every_text();
        Self {
            #[cfg(exact_text_fit)]
            fits_by: shows_every_text.then(|| fit::measurer(&shaper, label_breaks)),
            shaper,
            shows_every_text,
            label_breaks,
            glyph_lines: CoreLayoutDriver::encode_slot_glyph_lines,
            run_fragments: CoreLayoutDriver::fragments_of_runs,
            tight_width: CoreLayoutDriver::compute_tight_text_width,
            env_revision: 0,
            inline_box: Rc::new(BoxStyle {
                display: Display::Inline,
                ..BoxStyle::default()
            }),
            lines: BTreeMap::new(),
            run_children: BTreeMap::new(),
        }
    }
}

fn default_balance_policy() -> exact_text::lines::BalancePolicy {
    exact_text::lines::BalancePolicy {
        max_lines: 6,
        select: exact_text_balance::search,
    }
}

fn tier2_block_frame(kind: &QuestionKind, slot: &LateShaperSlot) -> Box<dyn SolverFrame> {
    Box::new(
        exact_layout_block::BlockFrame::new(kind)
            .with_paragraph_clamping()
            .with_block_alignment()
            .with_font_services(Box::new(LateShaper(slot.clone())))
            .with_inline_policies(None, Some(default_balance_policy())),
    )
}

pub(super) fn finish_tier2(reg: SolverRegistry) -> Box<dyn LayoutDriver> {
    let slot = LateShaperSlot::default();
    let shaper = slot.clone();
    let reg = reg.with_factory_beside_fast_paths(move |q| {
        (q.solver == Solver::Block).then(|| Ok(tier2_block_frame(&q.kind, &shaper)))
    });
    let mut driver = CoreLayoutDriver::new(reg);
    driver.late_shaper = Some(slot);
    Box::new(driver)
}

/// Block-only driver with the solvers' inline phase (links `exact-text` and
/// `exact-text-tables`). No plan selects it: it is the reading of what that phase weighs.
pub fn driver_block_with_inline() -> Box<dyn LayoutDriver> {
    let mut reg = SolverRegistry::new(exact_layout_block::block_factory);
    reg.register_measured_leaves();
    Box::new(CoreLayoutDriver::new(reg))
}

/// Attach a session-local host `Shaper` to a Tier-2 `CoreLayoutDriver` constructed by
/// `driver_*_tier2` (`LLP 1236.000` D1, `P9`, `P12`).
pub fn attach_shaper(
    driver: Box<dyn LayoutDriver>,
    shaper: Rc<RefCell<dyn Shaper>>,
) -> Result<Box<dyn LayoutDriver>, String> {
    attach_shaper_with_label_breaks(driver, shaper, None)
}

/// Keep paragraphs requesting the host's hyphenation keyword on its measured
/// label path, or let the host divide their words where the shaper shows every text.
/// Other paragraphs continue to use the attached inline shaper.
pub fn attach_shaper_with_label_breaks(
    driver: Box<dyn LayoutDriver>,
    shaper: Rc<RefCell<dyn Shaper>>,
    label_breaks: Option<LabelBreaks>,
) -> Result<Box<dyn LayoutDriver>, String> {
    let mut driver = (driver as Box<dyn core::any::Any>)
        .downcast::<CoreLayoutDriver>()
        .map_err(|_| String::from("attach_shaper requires CoreLayoutDriver"))?;
    let Some(slot) = driver.late_shaper.as_ref() else {
        return Err(String::from(
            "attach_shaper requires a Tier-2 driver constructor (driver_*_tier2)",
        ));
    };
    *slot.borrow_mut() = Some(shaper.clone());
    driver
        .job
        .set_shaper(Some(Box::new(LateShaper(slot.clone()))));
    driver.inline = Some(Box::new(InlineState::new(shaper, label_breaks)));
    Ok(driver)
}

/// Full Tier-2 solver set (block + inline + flex + grid + measured leaves for
/// controls/images) wired to a session-local host `Shaper` (`LLP 1186.003` D4, `P12`).
pub fn driver_all_with_inline(shaper: Rc<RefCell<dyn Shaper>>) -> Box<dyn LayoutDriver> {
    attach_shaper(driver_all_tier2(), shaper).expect("driver_all_tier2 accepts attach_shaper")
}

/// Map a core `TextFace` (`family`, `slant`) onto a portable `FontId`:
/// default sans upright stays `FontId(0)` so existing callers pay zero overhead,
/// built-in serif/monospace/rounded/italic map onto `FontId::generic(...)`, and
/// custom plan font stacks (`family >= 8`) map onto `FontId::custom_stack(...)`.
fn face_font_id(face: exact_core::style_ir::TextFace, size: f32) -> FontId {
    let italic = face.slant != 0;
    if face.family == exact_core::style_ir::TITLE_FAMILY {
        return FontId::generic(4, italic).at_size(size);
    }
    // A section with an authored inline layout uses the system face at its resolved weight.
    if face.family >= 8 && !face.is_section_label() {
        return FontId::custom_stack(face.family, italic).at_size(size);
    }
    let family = match face.family {
        3 | 4 => 1u8, // ui-serif / serif
        5 | 6 => 2u8, // ui-monospace / monospace
        7 => 3u8,     // ui-rounded
        _ => 0u8,     // system-ui / sans-serif
    };
    if family == 0 && !italic {
        FontId(0).at_size(size)
    } else {
        FontId::generic(family, italic).at_size(size)
    }
}

#[inline]
fn px_unit(px: f32) -> Option<LayoutUnit> {
    LayoutUnit::saturating_from_f64(f64::from(px), Rounding::NearestAway).ok()
}

fn white_space(code: u8) -> WhiteSpace {
    match code {
        1 => WhiteSpace::PreWrap,
        2 => WhiteSpace::Nowrap,
        3 => WhiteSpace::PreLine,
        4 => WhiteSpace::Pre,
        _ => WhiteSpace::Normal,
    }
}

/// The height of each line, unless their font gives it, and the room between two of them.
fn lines(height: Option<f32>) -> (Option<LayoutUnit>, LayoutUnit) {
    let height = height.filter(|height| height.is_finite());
    let (line, room) = height.map_or((None, 0.), line_and_room);
    let line = line.filter(|line| *line > 0.).and_then(px_unit);
    (line, px_unit(room).unwrap_or_default())
}

fn letter_spacing(px: f32) -> LayoutUnit {
    let finite = Some(px).filter(|px| px.is_finite());
    finite.and_then(px_unit).unwrap_or(LayoutUnit::ZERO)
}

/// `numeric` is a face's options for digits and capitals: `tabular-nums`, `small-caps` and
/// `all-small-caps`.
fn features(letter_spacing: LayoutUnit, numeric: u8) -> FeatureSetId {
    let spaced = letter_spacing != LayoutUnit::ZERO;
    let asked = [
        (spaced, FeatureSetId::SPACED),
        (numeric & 1 != 0, FeatureSetId::TABULAR),
        (numeric & 2 != 0, FeatureSetId::SMALL_CAPS),
        (numeric & 4 != 0, FeatureSetId::ALL_SMALL_CAPS),
    ];
    let asked = asked.into_iter().filter(|(asked, _)| *asked);
    asked.fold(FeatureSetId(0), |all, (_, one)| all.with(one))
}

fn overflow_wrap(code: u8) -> OverflowWrap {
    match code {
        1 => OverflowWrap::BreakWord,
        2 => OverflowWrap::Anywhere,
        _ => OverflowWrap::Normal,
    }
}

fn language(shaper: &mut dyn Shaper, language: exact_core::style_ir::Language) -> Lang {
    if !exact_core::style_ir::TEXT_LANGUAGE {
        return Lang::default();
    }
    let language = exact_schema::Language::from_bytes(language.bytes());
    shaper.language(language.tag())
}

/// Where the words of a text that is a flex or grid container stand across it, from 0 at its start to 2 at
/// its end. They are its one item, as wide as its longest line. None where the item is as wide as the text.
fn item_place(style: &ComputedStyle) -> Option<i32> {
    use exact_core::style_ir::{Align, Display, FlexDirection};
    let main = |code| match code {
        3 | 7 | 8 => 1,
        2 | 5 => 2,
        _ => 0,
    };
    let justify = split_overflow(style.justify).0;
    match (style.display, style.flex_direction) {
        (Display::Flex, FlexDirection::Row) => Some(main(justify)),
        // The start of the row is at the end of the text, and `start` and `end` are the text's.
        (Display::Flex, FlexDirection::RowReverse) => Some(match justify {
            1 | 5 => 0,
            3 | 7 | 8 => 1,
            _ => 2,
        }),
        (Display::Flex, _) => match style.align {
            Align::Stretch => None,
            Align::Center | Align::SafeCenter => Some(1),
            Align::End | Align::FlexEnd | Align::SafeEnd | Align::SafeFlexEnd => Some(2),
            _ => Some(0),
        },
        // Only a grid without `justify-content` has a column as wide as itself.
        (Display::Grid, _) if matches!(justify, 0 | 9) => {
            match split_overflow(style.justify_items()?).0 {
                2 | 5 => Some(0),
                4 => Some(1),
                3 | 6 => Some(2),
                _ => None,
            }
        }
        (Display::Grid, _) => Some(main(justify)),
        _ => None,
    }
}

/// How far to the right the lines of such a text are from where the paragraph has them, which aligns each in
/// the whole width.
fn item_shift(style: &ComputedStyle, lines: &[LineRecord], end: usize, width: i32) -> i32 {
    let Some(place) = item_place(style) else {
        return 0;
    };
    // A text that wraps has no room beside its item.
    let wraps = |line: &LineRecord| !line.forced && line.source.end < end;
    if lines.iter().any(wraps) {
        return 0;
    }
    let item = lines.iter().map(|line| line.used.raw()).max();
    let room = (width - item.unwrap_or(0)).max(0);
    let rtl = style.direction == exact_core::style_ir::Direction::Rtl;
    let aligned = match style.text.alignment {
        1 => i32::from(rtl) * 2,
        2 => 1,
        3 => i32::from(!rtl) * 2,
        6 => 2,
        _ => 0,
    };
    let by = (place - aligned) * room / 2;
    if rtl {
        -by
    } else {
        by
    }
}

fn shifted(line: &LineRecord, by: i32) -> LineRecord {
    let mut line = line.clone();
    let xs = line.glyphs.iter_mut().map(|glyph| &mut glyph.position.x);
    for x in xs.chain([&mut line.origin.x]) {
        *x = LayoutUnit::from_raw(x.raw() + by);
    }
    line
}

fn text_align(style: &ComputedStyle) -> TextAlign {
    match style.text.alignment {
        1 => TextAlign::Left,
        2 => TextAlign::Center,
        3 => TextAlign::Right,
        4 => TextAlign::Justify,
        6 => TextAlign::End,
        _ => TextAlign::Start,
    }
}

/// Convert a core `ComputedStyle` into a Tier-2 `exact_layout::TextStyle`.
pub(crate) fn text_style(kind: LayoutKind, style: &ComputedStyle, lang: Lang) -> TextStyle {
    TextStyle {
        text_align: text_align(style),
        ..font_style(font_size(kind, style), &style.typography(), lang)
    }
}

/// The style of a text whose box ends where `text-box` says.
fn trimmed(shaper: &mut dyn Shaper, style: TextStyle, typo: &TypographyRows) -> TextStyle {
    let (trim, edge) = (typo.text_box_trim(), typo.text_box_edge());
    if trim == 0 {
        return style;
    }
    let font = shaper.primary(&style.font);
    let metrics = shaper.metrics(font);
    let over = match edge {
        2 | 5 => shaper.cap_height(font),
        3 | 6 => metrics.x_height,
        _ => metrics.ascent,
    };
    let under = if edge < 4 { metrics.descent } else { 0. };
    let at = |edge, distance| px_unit(distance).filter(|_| trim & edge != 0);
    let properties = TextProperties {
        trim: [at(1, over), at(2, under)],
        ..style.properties.as_deref().cloned().unwrap_or_default()
    };
    TextStyle {
        properties: Some(properties.into()),
        ..style
    }
}

fn font_style(font: FontSize, typo: &TypographyRows, lang: Lang) -> TextStyle {
    let size = font.points();
    let (line_height, room) = lines(font.leading());
    let text_wrap = if typo.text_wrap_style == 1 {
        TextWrap::Balance
    } else {
        TextWrap::Wrap
    };
    let letter_spacing = letter_spacing(f32::from_bits(typo.spacing));
    let properties = (room != LayoutUnit::ZERO).then(|| {
        let properties = TextProperties {
            line_room: room,
            ..TextProperties::default()
        };
        properties.into()
    });
    TextStyle {
        font: FontStyle {
            font: face_font_id(font.face, size),
            size,
            weight: font.weight,
            features: features(letter_spacing, font.face.numeric),
        },
        white_space: white_space(typo.whitespace),
        text_wrap,
        overflow_wrap: overflow_wrap(typo.overflow_wrap),
        letter_spacing,
        line_height,
        lang,
        properties,
        ..TextStyle::default()
    }
}

/// Build a `TextStyle` for one styled span inside a multi-run Tier-2 paragraph. The core has
/// given the run what it inherits, so an unset property here is its initial value.
fn run_text_style(base: &TextStyle, run: &OwnedTextRun, lang: Lang) -> TextStyle {
    let size = run.size;
    let font = if run.face.family != 0 || run.face.slant != 0 {
        face_font_id(run.face, size)
    } else {
        base.font.font.at_size(size)
    };
    let (line_height, _) = lines(run.leading);
    let letter_spacing = letter_spacing(run.letter_spacing);
    TextStyle {
        font: FontStyle {
            font,
            size,
            weight: run.weight,
            features: features(letter_spacing, run.face.numeric),
        },
        white_space: white_space(run.whitespace),
        overflow_wrap: overflow_wrap(run.overflow_wrap),
        letter_spacing,
        line_height,
        lang,
        ..base.clone()
    }
}

/// Per-span rich presentation override carried into `EXGL` v3 run headers.
#[derive(Clone, Debug)]
pub(crate) struct RunPresentation {
    pub range: Range<usize>,
    pub size: f32,
    pub color_rgba: u32,
    pub decorations: u8,
}

/// The shaped marker and the resolved horizontal space for the final line.
pub(crate) struct ClampedEllipsis {
    face: u32,
    gid: u16,
    advance: f32,
    x_offset: f32,
    y_offset: f32,
    // The left content edge. A left-to-right line without insets has none and keeps its position.
    content_left: Option<f32>,
    width: f32,
}

/// Whether the letters of a line that is too wide are moved closer together instead of cut, by the
/// rule of AppKit's `tighteningFactorForTruncation`.
pub(crate) fn tightens(style: &ComputedStyle, line: &LineRecord, width: i32) -> bool {
    let asked = style.text.face.numeric >> 4 & 3 == 2;
    asked && i64::from(line.used.raw()) * 100 <= i64::from(width) * 105
}

/// A line whose letters are as much closer together as it is wider than its box. A letter stays with
/// its marks.
fn tightened(line: &LineRecord, width: i32, rtl: bool) -> LineRecord {
    let over = line.used.raw() - width;
    let mut line = line.clone();
    let starts = |pair: &[LineGlyph]| pair[0].source != pair[1].source;
    let gaps = line.glyphs.windows(2).filter(|pair| starts(pair)).count();
    // The start of a right-to-left line is at its right.
    let shift = if rtl { over } else { 0 };
    let (mut gap, mut last) = (0, None);
    for glyph in &mut line.glyphs {
        gap += i64::from(last.is_some_and(|last| last != glyph.source));
        last = Some(glyph.source.clone());
        let closer = gap * i64::from(over) / gaps.max(1) as i64;
        let x = glyph.position.x.raw() + shift - closer as i32;
        glyph.position.x = LayoutUnit::from_raw(x);
    }
    line.origin.x = LayoutUnit::from_raw(line.origin.x.raw() + shift);
    line.used = LayoutUnit::from_raw(width);
    line
}

/// The lines where they are drawn, if that is not where the paragraph has them.
fn moved_lines(
    style: &ComputedStyle,
    lines: &[LineRecord],
    end: usize,
    width: i32,
) -> Option<Vec<LineRecord>> {
    let shift = item_shift(style, lines, end, width);
    if shift != 0 {
        return Some(lines.iter().map(|line| shifted(line, shift)).collect());
    }
    let [line] = lines else { return None };
    let wide = cuts_one_line(style) && width > 0 && line.used.raw() > width;
    let rtl = style.direction == exact_core::style_ir::Direction::Rtl;
    (wide && tightens(style, line, width)).then(|| vec![tightened(line, width, rtl)])
}

/// A line without the letters around its middle that have to give way to the ellipsis there. A letter
/// stays with its marks.
fn cut_middle(line: &LineRecord, marker: &ClampedEllipsis, rtl: bool) -> LineRecord {
    let units = |px: f32| (px * 64.) as i32;
    let glyphs = &line.glyphs;
    let start = glyphs[0].position.x.raw();
    let end = start + line.used.raw();
    let edge = |at: usize| glyphs.get(at).map_or(end, |it| it.position.x.raw());
    let whole =
        |at: &usize| !(1..glyphs.len()).contains(at) || glyphs[at - 1].source != glyphs[*at].source;
    let cuts = || (0..=glyphs.len()).filter(whole);
    let room = units(marker.width - marker.advance);
    let before = cuts().take_while(|at| edge(*at) - start <= room / 2);
    let before = before.last().unwrap_or(0);
    let left = edge(before) - start;
    let after = cuts().find(|at| *at >= before && end - edge(*at) <= room - left);
    let after = after.unwrap_or(glyphs.len());

    let used = left + units(marker.advance) + end - edge(after);
    let moved = |glyph: &LineGlyph, by: i32| {
        let mut glyph = glyph.clone();
        glyph.position.x = LayoutUnit::from_raw(glyph.position.x.raw() + by);
        glyph
    };
    // The start of a right-to-left line is at its right.
    let shift = if rtl { line.used.raw() - used } else { 0 };
    let mut ellipsis = moved(&glyphs[0], left + shift);
    ellipsis.face = marker.face;
    ellipsis.glyph = Glyph {
        id: marker.gid.into(),
        advance: marker.advance,
        x_offset: marker.x_offset,
        y_offset: marker.y_offset,
        ..ellipsis.glyph
    };
    let gone = glyphs
        .get(before)
        .map_or(line.source.end, |it| it.source.start);
    ellipsis.source = gone..gone;
    let first = glyphs[..before].iter().map(|glyph| moved(glyph, shift));
    let last = glyphs[after..].iter();
    let last = last.map(|glyph| moved(glyph, shift + used - line.used.raw()));
    LineRecord {
        origin: LayoutPoint {
            x: LayoutUnit::from_raw(line.origin.x.raw() + shift),
            y: line.origin.y,
        },
        used: LayoutUnit::from_raw(used),
        glyphs: first.chain([ellipsis]).chain(last).collect(),
        ..line.clone()
    }
}

/// Encode settled `LineRecord`s into a UTF-8 Base64 `EXGL` v3 glyph-line payload
/// via the single-source `exact_scene::exgl` codec generated from `scene/tables/exgl.json`
/// (`P11`, `P15`, `LLP 1236.000` D2).
pub(crate) fn encode_glyph_lines(
    records: &[LineRecord],
    font_size_px: f32,
    default_decorations: u8,
    source_text: String,
    rtl: bool,
    runs: &[RunPresentation],
    ellipsis: Option<&ClampedEllipsis>,
) -> String {
    use exact_scene::exgl::{ExglDocument, ExglGlyph, ExglLine, ExglRun};
    let default_size_bits = font_size_px.to_bits();
    let default_style = (default_size_bits, 0u32, default_decorations);
    let mut run_hint = 0usize;
    let mut style_for = |source_start: usize| -> (u32, u32, u8) {
        let has = |r: &RunPresentation| source_start >= r.range.start && source_start < r.range.end;
        if !runs.get(run_hint).is_some_and(has) {
            run_hint = if runs.get(run_hint + 1).is_some_and(has) {
                run_hint + 1
            } else {
                runs.partition_point(|r| r.range.end <= source_start)
            };
        }
        runs.get(run_hint)
            .filter(|r| has(r))
            .map_or(default_style, |r| {
                let deco = if r.decorations != 0 {
                    r.decorations
                } else {
                    default_decorations
                };
                (r.size.to_bits(), r.color_rgba, deco)
            })
    };
    let last_line_index = records.len().saturating_sub(1);
    let mut lines = Vec::with_capacity(records.len());
    for (line_idx, line) in records.iter().enumerate() {
        let mut origin_x = line.origin.x.raw() as f32 / 64.0;
        let origin_y = line.origin.y.raw() as f32 / 64.0;
        let baseline = line.baseline.raw() as f32 / 64.0;
        let mut used = line.used.raw() as f32 / 64.0;
        let mut visible = line.glyphs.as_slice();
        let mut shift = 0.;
        let marker = ellipsis.filter(|_| line_idx == last_line_index);
        let hyphen = visible.last().filter(|it| it.source.is_empty());
        if let Some(hyphen) = marker.and(hyphen) {
            // What follows it is cut off, and no part of a word.
            used = (hyphen.position.x - line.origin.x).raw() as f32 / 64.0;
            visible = &visible[..visible.len() - 1];
        }
        let content_left = marker.and_then(|el| el.content_left);
        if let (Some(el), Some(left)) = (marker, content_left) {
            // Keep the glyph at the start edge even when it and the marker need clipping.
            // Positions, unlike advances, include the spacing between glyphs.
            let start = if rtl { origin_x + used } else { origin_x };
            while visible.len() > 1 && used + el.advance > el.width {
                used = if rtl {
                    visible = &visible[1..];
                    start - visible[0].position.x.raw() as f32 / 64.0
                } else {
                    let edge = visible.split_off_last().unwrap();
                    edge.position.x.raw() as f32 / 64.0 - start
                }
                .max(0.);
            }
            let width = used + el.advance;
            let x = if rtl { start - width } else { start };
            let end = left + (el.width - width).max(if rtl { f32::MIN } else { 0. });
            origin_x = x.clamp(end.min(left), end);
            shift = origin_x - x;
        }
        let mut exgl_runs = Vec::with_capacity(usize::from(!visible.is_empty()));
        let mut i = 0;
        while i < visible.len() {
            let face = visible[i].face;
            let style = if runs.is_empty() {
                default_style
            } else {
                style_for(visible[i].source.start)
            };
            let mut end = i + 1;
            while end < visible.len()
                && visible[end].face == face
                && (runs.is_empty() || style_for(visible[end].source.start) == style)
            {
                end += 1;
            }
            let (sz_bits, color_rgba, decorations) = style;
            let mut glyphs = Vec::with_capacity(end - i);
            for g in &visible[i..end] {
                let source_start = u32::try_from(g.source.start).unwrap_or(0);
                glyphs.push(ExglGlyph {
                    gid: u16::try_from(g.glyph.id).unwrap_or(0),
                    x: g.position.x.raw() as f32 / 64.0 + g.glyph.x_offset,
                    y: g.position.y.raw() as f32 / 64.0 - g.glyph.y_offset,
                    advance: g.glyph.advance,
                    source_start,
                    source_end: u32::try_from(g.source.end).unwrap_or(source_start),
                });
            }
            exgl_runs.push(ExglRun {
                face_index: face,
                size_bits: sz_bits,
                color_rgba,
                decorations,
                glyphs,
            });
            i = end;
        }
        if let Some(el) = marker {
            if content_left.is_none() && el.width > 0. && used + el.advance > el.width {
                'trim: while let Some(run) = exgl_runs.last_mut() {
                    while run.glyphs.pop().is_some() {
                        let edge = visible.split_off_last().unwrap();
                        used = (edge.position.x.raw() as f32 / 64.0 - origin_x).max(0.);
                        if used + el.advance <= el.width {
                            break 'trim;
                        }
                    }
                    exgl_runs.pop();
                }
            }
            if shift != 0. {
                for g in exgl_runs.iter_mut().flat_map(|r| &mut r.glyphs) {
                    g.x += shift;
                }
            }
            let el_x = if rtl { origin_x } else { origin_x + used };
            used += el.advance;
            let el_src = line.source.end.min(source_text.len()) as u32;
            let glyph = ExglGlyph {
                gid: el.gid,
                x: el_x + el.x_offset,
                y: origin_y + baseline - el.y_offset,
                advance: el.advance,
                source_start: el_src,
                source_end: el_src,
            };
            let edge = if rtl {
                exgl_runs.first_mut()
            } else {
                exgl_runs.last_mut()
            };
            if let Some(run) =
                edge.filter(|r| r.face_index == el.face && r.size_bits == default_size_bits)
            {
                run.glyphs
                    .insert(if rtl { 0 } else { run.glyphs.len() }, glyph);
            } else {
                let run = ExglRun {
                    face_index: el.face,
                    size_bits: default_size_bits,
                    color_rgba: 0,
                    decorations: default_decorations,
                    glyphs: vec![glyph],
                };
                exgl_runs.insert(if rtl { 0 } else { exgl_runs.len() }, run);
            }
        }
        lines.push(ExglLine {
            origin_x,
            origin_y,
            baseline,
            used,
            height: line.height.raw() as f32 / 64.0,
            runs: exgl_runs,
        });
    }
    let doc = ExglDocument {
        version: exact_scene::exgl::MAX_VERSION,
        rtl,
        source_text,
        lines,
    };
    exact_scene::exgl::encode_base64(&exact_scene::exgl::encode_v3(&doc))
}

/// Whether a text that does not break ends in an ellipsis where its line is too wide.
fn cuts_one_line(style: &ComputedStyle) -> bool {
    let typo = style.typography();
    typo.clamp == 0 && typo.whitespace == 2 && style.overflow[0] == 1 && typo.overflow != 0
}

/// The insets of a text at the left and right, and the width between them.
fn line_box(meta: &super::NodeMeta) -> ([i32; 2], i32) {
    let (left, right) = match meta.interior.as_deref() {
        Some(LayoutInterior::FieldInsets([_, right, _, left])) => (*left, *right),
        _ => (0, 0),
    };
    let width = meta.size.width.raw() - left.saturating_add(right);
    ([left, right], width.max(0))
}

/// A full last line need not be the end of the paragraph.
pub(super) fn clamped(lines: &[LineRecord], limit: usize, end: impl FnOnce() -> usize) -> bool {
    limit > 0 && lines.len() == limit && lines.last().is_some_and(|line| line.source.end < end())
}

impl CoreLayoutDriver {
    fn language(&self, language: exact_core::style_ir::Language) -> Lang {
        let shaper = self
            .inline
            .as_ref()
            .map(|inline| inline.shaper.borrow_mut());
        shaper.map_or(Lang::default(), |mut shaper| {
            crate::inline::language(&mut *shaper, language)
        })
    }

    fn paragraph_style(&self, kind: LayoutKind, style: &ComputedStyle) -> TextStyle {
        let typo = style.typography();
        let own = text_style(kind, style, self.language(typo.language));
        match &self.inline {
            Some(inline) if inline.shows_every_text => {
                trimmed(&mut *inline.shaper.borrow_mut(), own, &typo)
            }
            _ => own,
        }
    }

    pub(crate) fn is_tier2_text(&self, kind: LayoutKind, style: &ComputedStyle) -> bool {
        use exact_core::style_ir::{StylePropId, StyleValue};
        let Some(inline) = &self.inline else {
            return false;
        };
        let vertical = style.extension(StylePropId::WRITING_MODE) == Some(StyleValue::Keyword(1));
        matches!(kind, LayoutKind::Text | LayoutKind::AbsentText)
            // The measured leaf shrinks a text to its box, and the host draws it.
            && style.text_fit().is_none()
            && !(cfg!(exact_vertical_text) && vertical)
            && (inline.shows_every_text || !Self::has_host_paragraph(inline, style))
    }

    /// Whether this is a text whose lines are the engine's, on a host that shows every text by them.
    pub(crate) fn shows_every_text(&self, kind: LayoutKind, style: &ComputedStyle) -> bool {
        let every = |inline: &InlineState| inline.shows_every_text;
        self.inline.as_deref().is_some_and(every) && self.is_tier2_text(kind, style)
    }

    /// Whether the host's paragraph lays a text out, as it does the platform's own.
    fn has_host_paragraph(inline: &InlineState, style: &ComputedStyle) -> bool {
        use exact_core::style_ir::{StylePropId as P, StyleValue};
        let is = |property, value| style.extension(property) == Some(StyleValue::Keyword(value));
        // UIKit's section paragraph stays, unless its text needs the inline solver.
        let section = style.text.face.is_section_label()
            && style.text.alignment != 4
            && !is(P::TEXT_WRAP_STYLE, 1)
            && !is(P::OVERFLOW_WRAP, 2);
        let hyphens = inline
            .label_breaks
            .is_some_and(|it| is(P::HYPHENS, it.value));
        // The host's paragraph opens the lines of a font.
        let room = style
            .text
            .start
            .line_height(1.)
            .is_some_and(|height| height < 0.);
        section || cfg!(any(exact_tier2_text, test)) && (hyphens || room)
    }

    // A style change can move a live paragraph between the two solvers.
    // Remove the old inputs before installing the new ones in the same turn.
    pub(crate) fn switch_paragraph(
        &mut self,
        id: SlotId,
        key: NodeKey,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) -> Result<(), CoreFault> {
        if self.is_tier2_text(kind, style) {
            self.job.txn_set_leaf(key, None);
            let meta = self.nodes.find_mut(&slot_key(id)).unwrap();
            meta.leaf_stale = false;
            self.sync_slot_inline_text(id)?;
            // The text can change back in the turn. Then no layout follows to report its lines.
            let kept = self.job.accepted_fragment(key);
            let lines = kept.and_then(|it| self.job.arena().borrow(it).lines);
            self.record_inline_lines(id, lines);
        } else {
            self.clear_inline_on_kind(id, key, kind, style);
            self.refresh_leaf(id, key);
        }
        Ok(())
    }

    pub(crate) fn uses_measured_leaf(&self, kind: LayoutKind, style: &ComputedStyle) -> bool {
        !self.is_tier2_text(kind, style) && Self::is_measured_leaf(kind)
    }

    fn set_shown_text(&mut self, key: NodeKey, style: &ComputedStyle, text: &str) {
        let mut wanted = exact_core::style_ir::apply_text_transform(text, style.text_transform());
        if let Some(by) = self.dividing(style) {
            wanted = hyphens::divided_text(&wanted, by).into();
        }
        if self.job.tree().text(key) != wanted {
            self.job.txn_set_text(key, wanted.into_owned());
        }
    }

    pub(crate) fn sync_inline_text(
        &mut self,
        key: NodeKey,
        kind: LayoutKind,
        style: &ComputedStyle,
        text: &DriverText,
    ) {
        if !self.is_tier2_text(kind, style) {
            return;
        }
        if kind == LayoutKind::Text {
            let own = self.paragraph_style(kind, style);
            self.job.txn_set_text_style(key, own);
            self.job
                .txn_set_paragraph_limit(key, core::num::NonZeroU32::new(style.typography().clamp));
            self.set_shown_text(key, style, text);
        } else {
            self.job.txn_set_paragraph_limit(key, None);
            if !self.job.tree().text(key).is_empty() {
                self.job.txn_set_text(key, String::new());
            }
        }
    }

    pub(crate) fn sync_slot_inline_text(&mut self, id: SlotId) -> Result<(), CoreFault> {
        let Some(meta) = self.nodes.find(&slot_key(id)) else {
            return Ok(());
        };
        if meta.is_caption || !self.is_tier2_text(meta.kind, &meta.style) {
            return Ok(());
        }
        let key = meta.key.ok_or(CoreFault::StaleSlot)?;
        let (kind, style, text) = (meta.kind, meta.style.clone(), meta.text.clone());
        let has_children = self
            .inline
            .as_ref()
            .is_some_and(|i| i.run_children.contains_key(&id));
        if self.text_runs.contains_key(&id) || has_children {
            self.sync_inline_text_runs(id, key, kind, &style, &text);
        } else {
            self.sync_inline_text(key, kind, &style, &text);
        }
        Ok(())
    }

    pub(crate) fn sync_inline_style(
        &mut self,
        id: SlotId,
        key: NodeKey,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) {
        if !self.is_tier2_text(kind, style) {
            return;
        }
        let base_ts = self.paragraph_style(kind, style);
        self.job
            .txn_set_paragraph_limit(key, core::num::NonZeroU32::new(style.typography().clamp));
        if let Some((runs, children)) = self
            .text_runs
            .get(&id)
            .zip(self.inline.as_ref().and_then(|i| i.run_children.get(&id)))
        {
            for (&child, run) in children.iter().zip(runs.iter()) {
                let lang = self.language(run.language);
                self.job
                    .txn_set_text_style(child, run_text_style(&base_ts, run, lang));
            }
        }
        self.job.txn_set_text_style(key, base_ts);
    }

    /// Synchronizes synthetic `Display::Inline` child nodes for multi-run Tier-2
    /// styled spans (`set_text_runs`), reusing `layout/block`'s full CSS inline
    /// formatting context with transactional rollback (`P11`).
    pub(crate) fn sync_inline_text_runs(
        &mut self,
        id: SlotId,
        key: NodeKey,
        kind: LayoutKind,
        style: &ComputedStyle,
        fallback_text: &DriverText,
    ) {
        if !self.is_tier2_text(kind, style) {
            return;
        }
        let base_ts = self.paragraph_style(kind, style);
        self.job.txn_set_text_style(key, base_ts.clone());
        self.job
            .txn_set_paragraph_limit(key, core::num::NonZeroU32::new(style.typography().clamp));
        let Some(runs) = self.text_runs.get(&id).filter(|r| !r.is_empty()) else {
            self.clear_inline_run_children(id);
            if kind == LayoutKind::Text {
                self.set_shown_text(key, style, fallback_text);
            } else if !self.job.tree().text(key).is_empty() {
                self.job.txn_set_text(key, String::new());
            }
            return;
        };
        if !self.job.tree().text(key).is_empty() {
            self.job.txn_set_text(key, String::new());
        }
        let langs: Vec<_> = runs.iter().map(|run| self.language(run.language)).collect();
        let divided = self.dividing(style);
        let divided = divided.map(|(divide, _)| hyphens::divided_runs(runs, divide));
        let mut divided = divided.map(Vec::into_iter);
        let inline = self.inline.as_mut().unwrap();
        let previous = inline.run_children.get(&id);
        if self.txn_active && previous.map_or(0, Vec::len) != runs.len() {
            self.undo
                .push(DriverUndo::RunChildren(id, previous.cloned()));
        }
        let children = inline.run_children.entry(id).or_default();
        while children.len() > runs.len() {
            self.job.txn_remove_begin(children.pop().unwrap());
            while !self.job.txn_remove_step() {}
        }
        children.reserve(runs.len().saturating_sub(children.len()));
        while children.len() < runs.len() {
            children.push(
                self.job
                    .txn_insert_shared(Some(key), inline.inline_box.clone()),
            );
        }
        for ((&child, run), lang) in children.iter().zip(runs.iter()).zip(langs) {
            self.job
                .txn_set_text_style(child, run_text_style(&base_ts, run, lang));
            let divided = divided.as_mut().and_then(Iterator::next);
            if self.job.tree().text(child) != divided.as_ref().unwrap_or(&run.text) {
                let wanted = divided.unwrap_or_else(|| run.text.clone());
                self.job.txn_set_text(child, wanted);
            }
        }
    }

    pub(crate) fn record_inline_lines(&mut self, slot: SlotId, lines: Option<LinesId>) {
        let Some(inline) = self.inline.as_mut() else {
            return;
        };
        if lines.is_none() && inline.lines.is_empty() {
            return;
        }
        let prev = inline.lines.get(&slot).copied();
        if prev == lines {
            return;
        }
        if self.txn_active {
            self.undo.push(DriverUndo::InlineLines(slot, prev));
        }
        if let Some(id) = lines {
            inline.lines.insert(slot, id);
        } else {
            inline.lines.remove(&slot);
        }
    }

    pub(crate) fn clear_inline_lines(&mut self, slot: SlotId) {
        self.record_inline_lines(slot, None);
    }

    pub(crate) fn clear_inline_run_children(&mut self, slot: SlotId) {
        let Some(inline) = self.inline.as_mut() else {
            return;
        };
        let Some(old_children) = inline.run_children.remove(&slot) else {
            return;
        };
        for &child in &old_children {
            self.job.txn_remove_begin(child);
            while !self.job.txn_remove_step() {}
        }
        if self.txn_active {
            self.undo
                .push(DriverUndo::RunChildren(slot, Some(old_children)));
        }
    }

    pub(crate) fn clear_inline_on_kind(
        &mut self,
        id: SlotId,
        key: NodeKey,
        kind: LayoutKind,
        style: &ComputedStyle,
    ) {
        if !matches!(kind, LayoutKind::Text | LayoutKind::AbsentText) {
            self.clear_text_runs(id);
        }
        if !self.is_tier2_text(kind, style) {
            self.clear_inline_lines(id);
            self.clear_inline_run_children(id);
            if self.inline.is_some() {
                self.job.txn_set_paragraph_limit(key, None);
                if !self.job.tree().text(key).is_empty() {
                    self.job.txn_set_text(key, String::new());
                }
            }
        }
    }

    pub(crate) fn inline_env_revision(&self) -> EnvRevision {
        self.inline
            .as_ref()
            .map_or(EnvRevision(0), |s| EnvRevision(s.env_revision))
    }

    pub(crate) fn set_inline_env_revision(&mut self, rev: u64) {
        if let Some(inline) = self.inline.as_mut() {
            // Boxes can keep sizes of earlier environments, which an edit does not correct.
            debug_assert!(rev >= inline.env_revision, "an environment comes back");
            inline.env_revision = rev;
        }
    }

    /// Computes the exact minimal width (in 1/64 px) preserving the wrapped line
    /// count of a Tier-2 text slot at `max_width` (`LLP 1186.004` D4).
    fn compute_tight_text_width(&self, id: SlotId, max_width: i32, precision: i32) -> Option<i32> {
        let inline = self.inline.as_ref()?;
        let meta = self.nodes.find(&slot_key(id))?;
        if meta.kind != LayoutKind::Text
            || meta.text.is_empty()
            || !self.is_tier2_text(meta.kind, &meta.style)
        {
            return None;
        }
        let max_w = LayoutUnit::from_raw(max_width.max(0));
        let prec = LayoutUnit::from_raw(precision.max(1));
        let direction = if meta.style.direction == exact_core::style_ir::Direction::Rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        };
        let lang = self.language(meta.style.typography().language);
        let style = text_style(meta.kind, &meta.style, lang);
        let mut shaper = inline.shaper.borrow_mut();
        let divided = self.dividing(&meta.style);
        let divided = divided.map(|by| hyphens::divided_text(&meta.text, by));
        let items = exact_text::items::Items::plain(divided.as_deref().unwrap_or(&meta.text));
        let settings = exact_text::lines::Settings {
            width: max_w,
            direction,
            ..Default::default()
        };
        let prepared = exact_text::lines::Prepared::new(
            &items,
            core::slice::from_ref(&style),
            settings,
            &mut *shaper,
        )
        .ok()?;
        prepared
            .core
            .tight_width_exact(max_w, prec, Some(&mut *shaper))
            .ok()
            .map(LayoutUnit::raw)
    }

    fn encode_slot_glyph_lines(&self, id: SlotId, extra_decorations: u8) -> Option<String> {
        let inline = self.inline.as_ref()?;
        let meta = self.nodes.find(&slot_key(id))?;
        let runs = self.text_runs.get(&id).filter(|r| !r.is_empty());
        let size = font_size(meta.kind, &meta.style).points();
        #[cfg(exact_text_fit)]
        let fitted = match inline.shows_every_text {
            true => self.fitted(inline, id, meta),
            false => None,
        };
        #[cfg(exact_text_fit)]
        let (runs, size, fitted) = match &fitted {
            Some(it) => (it.runs.as_deref(), it.size, Some(&it.lines[..])),
            None => (runs.map(|runs| &**runs), size, None),
        };
        #[cfg(not(exact_text_fit))]
        let fitted: Option<&[LineRecord]> = None;
        let lines_id = inline.lines.get(&id).copied();
        if fitted.is_none() && (lines_id.is_none() || !self.is_tier2_text(meta.kind, &meta.style)) {
            return None;
        }
        if meta.kind != LayoutKind::Text && !(meta.kind == LayoutKind::AbsentText && runs.is_some())
        {
            return None;
        }
        let default_decorations = meta.style.text_decoration_line() | extra_decorations;
        let rtl = meta.style.direction == exact_core::style_ir::Direction::Rtl;
        let mut run_styles: Vec<RunPresentation> = Vec::new();
        let source_text: String = if let Some(runs) = runs {
            let mut owned_source = String::with_capacity(runs.iter().map(|r| r.text.len()).sum());
            run_styles.reserve_exact(runs.len());
            for run in runs.iter() {
                let start = owned_source.len();
                owned_source.push_str(&run.text);
                run_styles.push(RunPresentation {
                    range: start..owned_source.len(),
                    size: run.size,
                    color_rgba: run.color_rgba,
                    decorations: run.decorations,
                });
            }
            owned_source
        } else {
            let transform = meta.style.text_transform();
            exact_core::style_ir::apply_text_transform(&meta.text, transform).into_owned()
        };
        let divided = fitted.is_none() && self.dividing(&meta.style).is_some();
        let laid = meta.key.filter(|_| divided).map(|key| self.laid(id, key));
        let added = laid.map(|laid| hyphens::Added::between(laid, &source_text));
        let typo = meta.style.typography();
        // The host cuts a line in its middle, and needs the whole text for that.
        let middle = typo.overflow == 2;
        if middle && !inline.shows_every_text {
            return None;
        }
        let clamp_limit = typo.clamp as usize;
        let ([left, right], width) = line_box(meta);
        let insets = left.saturating_add(right);
        let width = width as f32 / 64.;
        let env_rev = inline.env_revision;
        let shaper_rc = &inline.shaper;
        let encode = |records: &[LineRecord]| {
            let clamped_truncated = clamped(records, clamp_limit, || source_text.len());
            let units = (width * 64.) as i32;
            let moved = moved_lines(&meta.style, records, source_text.len(), units);
            let records = moved.as_deref().unwrap_or(records);
            let single_line_overflow = cuts_one_line(&meta.style)
                && width > 0.
                && records.len() == 1
                && records[0].used.raw() as f32 / 64. > width;
            let ellipsis = (clamped_truncated || single_line_overflow).then(|| {
                let lang = self.language(meta.style.typography().language);
                let style = text_style(meta.kind, &meta.style, lang);
                let mut input = exact_text::shaping::block_ellipsis(&style, env_rev);
                let mut shaper = shaper_rc.borrow_mut();
                // The style can name a family and a weight that only the shaper knows the face of.
                input.font = shaper.primary(&style.font);
                let run = shaper.shape(&input.request());
                run.glyphs.first().map(|g| ClampedEllipsis {
                    face: run.font.0,
                    gid: u16::try_from(g.id).unwrap_or(0),
                    advance: g.advance,
                    x_offset: g.x_offset,
                    y_offset: g.y_offset,
                    content_left: (rtl || insets > 0).then_some(left as f32 / 64.),
                    width,
                })
            });
            let mut ellipsis = ellipsis.flatten();
            let cut = match (records, &ellipsis) {
                ([line], Some(marker)) if middle && !line.glyphs.is_empty() => {
                    Some([cut_middle(line, marker, rtl)])
                }
                _ => None,
            };
            if cut.is_some() {
                ellipsis = None;
            }
            encode_glyph_lines(
                cut.as_ref().map_or(records, |line| line),
                size,
                default_decorations,
                source_text,
                rtl,
                &run_styles,
                ellipsis.as_ref(),
            )
        };
        Some(match (fitted, added) {
            (Some(records), _) => encode(records),
            (None, None) => self.job.with_lines(lines_id?, encode),
            (None, Some(added)) => self.job.with_lines(lines_id?, |records| {
                let mut records = records.to_vec();
                added.take_out(&mut records);
                encode(&records)
            }),
        })
    }
}

#[cfg(test)]
#[path = "inline_tests.rs"]
mod tests;
