use crate::{
    BACKUP, BESIDE_TITLE, FILES, Face, SANS, font as bundled,
    pairs::{Pairs, Step},
};
use exact_layout::{
    FeatureSetId, FontId, FontMetrics, FontStyle, Glyph, Lang, Segmentation, ShapeRequest,
    ShapedRun, Shaper, ShaperCapabilities,
};
use exact_text_tables::{GraphemeBreakClass, grapheme_break_class, is_mn_or_mc};
use harfrust::{
    BufferFlags, Direction, Feature, GlyphInfo, Language, ShapeOptions, ShapePlan, ShaperData,
    ShaperInstance, Tag, UnicodeBuffer, script,
};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{Location, LocationRef, Size},
};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
};

/// Inter's own letters (LLP 1172.023.007 D4), its open digits and its round quotes and commas, and
/// then, in every font, digits of one width for text that asks for them.
const LETTERS: [Feature; 3] = [
    everywhere(b"ss01"),
    everywhere(b"ss03"),
    everywhere(b"tnum"),
];

const fn everywhere(tag: &[u8; 4]) -> Feature {
    Feature {
        tag: Tag::new(tag),
        value: 1,
        start: 0,
        end: u32::MAX,
    }
}

/// What a shaping plan depends on besides the face: right-to-left, Latin, digits of one width, and
/// the language.
type PlanKey = (bool, bool, bool, Lang);

/// One face at one size.
struct Instance {
    variation: ShaperInstance,
    metrics: FontMetrics,
    cap_height: f32,
    plans: HashMap<PlanKey, ShapePlan>,
}

impl Instance {
    fn new(font: &FontRef, face: Face, size: f32) -> Self {
        let location = face.location(font, size);
        // A word in the backup does not change the height of its line.
        let metrics = match face.0 >> 16 {
            BACKUP => {
                bundled(face.of_kind(SANS).file()).metrics(Size::new(size), &Location::default())
            }
            _ => font.metrics(Size::new(size), &location),
        };
        // Browsers round a line's extents to whole pixels, and they are layout's oracle.
        let whole = |extent: f32| (extent + 0.5).floor();
        let (ascent, descent) = (whole(metrics.ascent), whole(-metrics.descent));
        Self {
            variation: ShaperInstance::from_coords(font, location.coords().iter().copied()),
            metrics: FontMetrics {
                ascent,
                descent,
                line_gap: whole(metrics.leading),
                x_height: metrics.x_height.unwrap_or(ascent / 2.),
                alphabetic_baseline: 0.,
                ideographic_baseline: -descent,
                hanging_baseline: ascent,
            },
            cap_height: metrics.cap_height.unwrap_or(ascent),
            plans: HashMap::new(),
        }
    }
}

/// A bundled file, read for shaping.
struct File {
    font: FontRef<'static>,
    data: ShaperData,
    units_per_em: f32,
}

impl File {
    fn new(file: usize) -> Self {
        let font = bundled(file);
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        Self {
            data: ShaperData::new(&font),
            units_per_em: metrics.units_per_em.into(),
            font,
        }
    }

    fn has(&self, ch: char) -> bool {
        self.font.charmap().map(ch).is_some()
    }
}

/// Who draws a character.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Face(Face),
    Platform,
}

/// Shapes text in the bundled fonts. A platform's shaper, if there is one, shapes what they do not
/// have, in fonts that [`Face::platform`] tells apart. Without one, a character that they do not hold
/// keeps its place as glyph 0, which the renderer refuses by name.
#[derive(Default)]
pub struct BundledShaper {
    /// By their places in [`FILES`], each read when a text first needs it.
    files: [OnceCell<File>; FILES.len()],
    instances: HashMap<FontId, Instance>,
    /// Of every size together, because only Inter's letters change with it.
    pairs: HashMap<(Face, PlanKey), Pairs>,
    /// Each language by its tag, for these fonts and for the platform's.
    languages: Vec<(String, Language, Lang)>,
    platform: Option<Rc<RefCell<dyn Shaper>>>,
    buffer: UnicodeBuffer,
}

/// Whether a character has no font of its own: it has no ink, or it joins others.
fn is_shared(ch: char) -> bool {
    matches!(
        ch,
        '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{e0000}'..='\u{e01ef}'
    ) || ch.is_whitespace()
        || ch.is_control()
}

impl BundledShaper {
    /// Shapes in the platform's fonts what the bundled ones do not have.
    pub fn with_platform(platform: Rc<RefCell<dyn Shaper>>) -> Self {
        Self {
            platform: Some(platform),
            ..Self::default()
        }
    }

    /// The platform's own number for a language.
    fn theirs(&self, lang: Lang) -> Lang {
        let known = (lang.0 as usize)
            .checked_sub(1)
            .and_then(|at| self.languages.get(at));
        known.map_or(Lang(0), |(.., theirs)| *theirs)
    }

    fn file(&self, face: Face) -> &File {
        let file = face.file();
        self.files[file].get_or_init(|| File::new(file))
    }

    /// The parts of a text by who draws them. A word with a character that only the backup has is in
    /// the backup as a whole, so that it is not in two fonts. The italic has the platform's for one.
    fn parts(&self, text: &str, face: Face) -> Vec<(Range<usize>, Source)> {
        let backup = face.backup();
        let has = |face: Face, ch| self.file(face).has(ch);
        let mut parts: Vec<(Range<usize>, Source)> = vec![];
        let mut start = 0;
        for word in text.split_inclusive(char::is_whitespace) {
            let lacks = |ch: char| !ch.is_ascii() && !is_shared(ch) && !has(face, ch);
            let first = match backup.filter(|it| word.chars().any(|ch| lacks(ch) && has(*it, ch))) {
                Some(backup) => backup,
                None => face,
            };
            let theirs = face.is_italic() && word.chars().any(lacks);
            let mut chars = word.char_indices().peekable();
            while let Some((at, ch)) = chars.next() {
                let end = start + at + ch.len_utf8();
                let source = match chars.peek() {
                    // The next character asks for an emoji (UTS #51 §1.4.3) or makes a keycap.
                    Some((_, '\u{fe0f}' | '\u{20e3}')) => Some(Source::Platform),
                    _ if is_shared(ch) => None,
                    _ if has(first, ch) && !theirs => Some(Source::Face(first)),
                    _ => Some(Source::Platform),
                };
                match parts.last_mut() {
                    Some((part, last)) if source.is_none_or(|it| it == *last) => part.end = end,
                    _ => parts.push((start + at..end, source.unwrap_or(Source::Face(first)))),
                }
            }
            start += word.len();
        }
        parts
    }

    fn instance(&mut self, font: FontId) -> &mut Instance {
        let face = Face::of(font.0);
        let file = face.file();
        let file = self.files[file].get_or_init(|| File::new(file));
        self.instances
            .entry(font)
            .or_insert_with(|| Instance::new(&file.font, face, font.size()))
    }
}

impl Shaper for BundledShaper {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        if let (Some(platform), Some(index)) = (&self.platform, Face::of(req.font.0).platform()) {
            let mut run = platform.borrow_mut().shape(&ShapeRequest {
                font: FontId(index).at_size(req.font.size()),
                lang: self.theirs(req.lang),
                ..req.clone()
            });
            run.font = lent(run.font);
            return run;
        }
        let font = Face::requested(req.font, 400).at(req.font.size());
        if !req.is_valid() || req.target.is_empty() {
            return ShapedRun {
                glyphs: Box::default(),
                font,
                unsafe_to_break: None,
                unsafe_to_concat: None,
            };
        }
        let rtl = req.level.0 & 1 == 1;
        let latin = req.script.0 == exact_text_tables::Script::Latin as u32;
        let direction = if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        // The fonts' tables have the Latin script and a default for every other.
        let script = if latin {
            script::LATIN
        } else {
            script::UNKNOWN
        };
        let language = (req.lang.0 as usize)
            .checked_sub(1)
            .and_then(|at| self.languages.get(at))
            .map(|(_, language, _)| language.clone());

        let text = &req.paragraph[req.target.clone()];
        let tabular = req.features.has(FeatureSetId::TABULAR);
        self.instance(font);
        let instance = self.instances.get_mut(&font).unwrap();
        let face = Face::of(font.0);
        let at = face.file();
        let file = self.files[at].get().unwrap();
        let from = if FILES[at].0 == BACKUP { 0 } else { 2 };
        let letters = &LETTERS[from..2 + usize::from(tabular)];
        let key = (rtl, latin, tabular, req.lang);
        let mut shape = |mut buffer: UnicodeBuffer, text: &str| {
            for (at, ch) in text.char_indices() {
                buffer.add(ch, (req.target.start + at) as u32);
            }
            buffer.set_direction(direction);
            buffer.set_script(script);
            if let Some(language) = language.clone() {
                buffer.set_language(language);
            }
            buffer.set_flags(BufferFlags::PRODUCE_UNSAFE_TO_CONCAT);
            let shaper = file
                .data
                .shaper(&file.font)
                .instance(Some(&instance.variation))
                .build();
            let plan = instance.plans.entry(key).or_insert_with(|| {
                ShapePlan::new(&shaper, direction, Some(script), language.as_ref(), letters)
            });
            let options = ShapeOptions::new().features(letters).plan(Some(plan));
            shaper.shape(buffer, options)
        };

        let px = |units: i32| units as f32 * font.size() / file.units_per_em;
        if !rtl && FILES[at].0 != BACKUP {
            let pairs = self.pairs.entry((face, key)).or_default();
            let run = pairs.read(req.target.start, text, font, px, |pair| {
                let shaped = shape(std::mem::take(&mut self.buffer), pair);
                let (infos, positions) = (shaped.glyph_infos(), shaped.glyph_positions());
                let next = infos.last().unwrap();
                let step = Step {
                    advance: positions[0].x_advance as i16,
                    unsafe_to_break: next.unsafe_to_break(),
                    unsafe_to_concat: next.unsafe_to_concat(),
                };
                let glyph = infos[0].glyph_id;
                self.buffer = shaped.clear();
                (glyph, step)
            });
            if let Some(run) = run {
                return run;
            }
        }

        let shaped = shape(std::mem::take(&mut self.buffer), text);
        let infos = shaped.glyph_infos();
        let glyphs = infos
            .iter()
            .zip(shaped.glyph_positions())
            .map(|(info, position)| Glyph {
                id: info.glyph_id,
                advance: px(position.x_advance),
                x_offset: px(position.x_offset),
                y_offset: px(position.y_offset),
                cluster: info.cluster,
            });
        // One a cluster, in the order of the text.
        let mut order: Vec<_> = infos.iter().collect();
        if rtl {
            order.reverse();
        }
        // A mark changes glyphs elsewhere in the run where a letter has none of its own, or where it
        // begins a right-to-left run. The flags do not show it (harfrust's ot_shape_normalize.rs).
        // With a platform, these fonts get only the letters they have.
        let is_mark =
            |ch| is_mn_or_mc(ch) || grapheme_break_class(ch) == GraphemeBreakClass::Extend;
        let lacks = |ch| !is_shared(ch) && !file.has(ch);
        let unsure = rtl && text.starts_with(is_mark)
            || self.platform.is_none() && text.contains(is_mark) && text.contains(lacks);
        let flags = |of: fn(&GlyphInfo) -> bool| {
            let clusters = order.chunk_by(|a, b| a.cluster == b.cluster);
            (!unsure).then(|| clusters.map(|c| c.iter().any(|info| of(info))).collect())
        };
        let run = ShapedRun {
            glyphs: glyphs.collect(),
            font,
            unsafe_to_break: flags(GlyphInfo::unsafe_to_break),
            unsafe_to_concat: flags(GlyphInfo::unsafe_to_concat),
        };
        self.buffer = shaped.clear();
        run
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        if let (Some(platform), Some(index)) = (&self.platform, Face::of(font.0).platform()) {
            let font = FontId(index).at_size(font.size());
            return platform.borrow_mut().metrics(font);
        }
        let font = Face::requested(font, 400).at(font.size());
        self.instance(font).metrics
    }

    fn cap_height(&mut self, font: FontId) -> f32 {
        if let (Some(platform), Some(index)) = (&self.platform, Face::of(font.0).platform()) {
            let font = FontId(index).at_size(font.size());
            return platform.borrow_mut().cap_height(font);
        }
        let font = Face::requested(font, 400).at(font.size());
        self.instance(font).cap_height
    }

    fn primary(&mut self, style: &FontStyle) -> FontId {
        let face = Face::requested(style.font, style.weight);
        match &self.platform {
            Some(platform) if is_absent(face, style) => {
                lent(platform.borrow_mut().primary(&asked(style)))
            }
            _ => face.at(style.size),
        }
    }

    fn fallback(
        &mut self,
        text: &str,
        style: &FontStyle,
        lang: Lang,
    ) -> Vec<(Range<usize>, FontId)> {
        if text.is_empty() {
            return vec![];
        }
        let face = Face::requested(style.font, style.weight);
        let font = face.at(style.size);
        let absent = is_absent(face, style);
        // Each bundled font holds all of ASCII.
        if !absent && text.is_ascii() {
            return vec![(0..text.len(), font)];
        }
        let parts = match absent {
            true => vec![(0..text.len(), Source::Platform)],
            false => self.parts(text, face),
        };
        let theirs = self.theirs(lang);
        let mut out: Vec<(Range<usize>, FontId)> = vec![];
        for (part, source) in parts {
            match (source, &self.platform) {
                (Source::Face(face), _) => out.push((part, face.at(style.size))),
                (Source::Platform, None) => out.push((part, font)),
                (Source::Platform, Some(platform)) => {
                    let mut platform = platform.borrow_mut();
                    let found = platform.fallback(&text[part.clone()], &asked(style), theirs);
                    out.extend(found.into_iter().map(|(range, font)| {
                        let range = range.start + part.start..range.end + part.start;
                        (range, lent(font))
                    }));
                }
            }
        }
        out
    }

    fn word_boundaries(&mut self, text: &str, lang: Lang) -> Option<Segmentation> {
        let lang = self.theirs(lang);
        self.platform
            .as_ref()?
            .borrow_mut()
            .word_boundaries(text, lang)
    }

    fn language(&mut self, tag: &str) -> Lang {
        let known = self.languages.iter().position(|(name, ..)| name == tag);
        let at = known.or_else(|| {
            let theirs = self.platform.as_ref();
            let theirs = theirs.map_or(Lang(0), |it| it.borrow_mut().language(tag));
            self.languages
                .push((tag.into(), Language::new(tag)?, theirs));
            Some(self.languages.len() - 1)
        });
        Lang(at.map_or(0, |at| at as u32 + 1))
    }

    fn capabilities(&self) -> ShaperCapabilities {
        ShaperCapabilities {
            // Kerning and alternates stop at the target's ends.
            range_in_context: false,
            unsafe_to_break: true,
            unsafe_to_concat: true,
        }
    }

    fn shows_every_text(&self) -> bool {
        true
    }
}

/// Whether a style asks for what no bundled font has. None has small capitals.
fn is_absent(face: Face, style: &FontStyle) -> bool {
    face.absent().is_some() || style.features.has(FeatureSetId::SMALL_CAPS)
}

/// What a platform's shaper is asked for. It has no font for titles.
fn asked(style: &FontStyle) -> FontStyle {
    match style.font.generic_spec() {
        Some((4, italic)) => FontStyle {
            font: FontId::generic(0, italic).at_size(style.font.size()),
            weight: style.weight.max(BESIDE_TITLE as u16),
            ..style.clone()
        },
        _ => style.clone(),
    }
}

/// A font of the platform's catalogue among this shaper's faces.
fn lent(font: FontId) -> FontId {
    Face::lent(font.0).at(font.size())
}
