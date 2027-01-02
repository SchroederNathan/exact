//! The shaper against a browser that lays out the same font, and against itself where it says
//! that a text may be cut.
use exact_layout::{
    BidiLevel, DeterministicShaper, FeatureSetId, FontId, FontMetrics, FontStyle, Lang, Script,
    Segmentation, ShapeRequest, ShapedRun, Shaper, ShaperCapabilities,
};
use exact_text_tables::script;
use exact_uniform_text::{BundledShaper, Face};
use std::{cell::RefCell, ops::Range, rc::Rc};

fn styled(weight: u16, size: f32) -> FontStyle {
    FontStyle {
        weight,
        size,
        ..FontStyle::default()
    }
}

fn shape(text: &str, style: &FontStyle, target: Range<usize>) -> ShapedRun {
    shape_at(BidiLevel(0), text, style, target)
}

fn shape_at(level: BidiLevel, text: &str, style: &FontStyle, target: Range<usize>) -> ShapedRun {
    let mut shaper = BundledShaper::default();
    let font = shaper.fallback(text, style, Lang(0))[0].1;
    let letter = |ch: &char| ch.is_alphabetic() && script(*ch) != exact_text_tables::Script::Common;
    let first = text.chars().find(letter).unwrap_or(' ');
    let request = ShapeRequest {
        paragraph: text,
        shared: None,
        context: target.clone(),
        target,
        font,
        features: FeatureSetId(0),
        level,
        script: Script(script(first) as u32),
        lang: Lang(0),
    };
    let run = shaper.shape(&request);
    assert!(request.accepts(&run), "{text}");
    run
}

fn width(run: &ShapedRun) -> f32 {
    run.glyphs.iter().map(|glyph| glyph.advance).sum()
}

struct Row {
    family: &'static str,
    text: &'static str,
    /// The width and the height of the text in the browser, and here.
    there: [f32; 2],
    here: [f32; 2],
}

/// Each row, for the weights `asked` gives.
fn rows(asked: impl Fn(u16) -> u16) -> Vec<Row> {
    let mut shaper = BundledShaper::default();
    let mut row = |row: &'static str| {
        let cells: Vec<_> = row.splitn(6, '\t').collect();
        let [family, weight, size, wide, tall, text] = cells[..] else {
            panic!("{row}")
        };
        let font = match family {
            "mono" => FontId::generic(2, false),
            "title" => FontId::generic(4, false),
            "italic" => FontId::generic(0, true),
            // A word of the backup is asked for as any other is.
            _ => FontId(0),
        };
        let style = FontStyle {
            font,
            ..styled(asked(weight.parse().unwrap()), size.parse().unwrap())
        };
        let run = shape(text, &style, 0..text.len());
        assert!(run.glyphs.iter().all(|glyph| glyph.id != 0), "{text}");
        let line = shaper.metrics(run.font);
        Row {
            family,
            text,
            there: [wide, tall].map(|side| side.parse().unwrap()),
            here: [width(&run), line.ascent + line.descent + line.line_gap],
        }
    };
    include_str!("widths.tsv")
        .lines()
        .skip(1)
        .map(&mut row)
        .collect()
}

/// A browser rounds a width up to 1/64 of a pixel, and advances to a whole unit of the font.
const WITHIN: f32 = 0.05;

#[test]
fn texts_are_as_wide_as_in_a_browser() {
    let rows = rows(|weight| weight);
    assert_eq!(rows.len(), 234);
    for row in rows {
        let ([here, _], [there, _]) = (row.here, row.there);
        assert!(
            (here - there).abs() < WITHIN,
            "{}: {here}, not {there}",
            row.text
        );
    }
}

#[test]
fn seeded_text_in_another_weight_is_refused() {
    let rows = rows(|weight| weight + 150);
    // Exchequer Mono is as wide in both weights, and Extra Flat has one.
    for family in ["sans", "italic", "backup"] {
        let mut its = rows.iter().filter(|row| row.family == family);
        assert!(its.any(|row| (row.here[0] - row.there[0]).abs() >= WITHIN));
    }
}

#[test]
fn digits_have_one_width_where_the_text_asks_for_it() {
    let mut shaper = BundledShaper::default();
    let backup = shaper.fallback("ḥ", &FontStyle::default(), Lang(0))[0].1;
    let mut widths = |font, features| {
        let request = ShapeRequest {
            paragraph: "0123456789",
            shared: None,
            context: 0..10,
            target: 0..10,
            font,
            features,
            level: BidiLevel(0),
            script: Script(0),
            lang: Lang(0),
        };
        let mut widths = shaper
            .shape(&request)
            .glyphs
            .iter()
            .map(|digit| digit.advance)
            .collect::<Vec<_>>();
        widths.sort_by(f32::total_cmp);
        widths.dedup();
        widths.len()
    };
    for font in [FontId(0), backup] {
        assert_eq!(widths(font, FeatureSetId::TABULAR), 1);
        // A plan of the one is not the other's.
        assert!(widths(font, FeatureSetId(0)) > 1);
    }
}

/// Letters that kern, that join and that have rules for what stands around them, with accents that
/// have glyphs of their own.
/// Shapes both sides of each place where the shaper allows a cut, which must give the glyphs of the
/// whole. The number of those places, of clusters and of glyphs.
fn cut_where_it_may_be(level: u8, text: &str, style: &FontStyle) -> (usize, usize, usize) {
    let shape = |target| shape_at(BidiLevel(level), text, style, target);
    let whole = shape(0..text.len());
    let mut starts: Vec<_> = whole.glyphs.iter().map(|g| g.cluster as usize).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut cuts = 0;
    if let Some(unsafe_at) = &whole.unsafe_to_break {
        assert_eq!(unsafe_at.len(), starts.len(), "{text:?}");
        for (&cut, _) in starts.iter().zip(unsafe_at).skip(1).filter(|(_, no)| !**no) {
            cuts += 1;
            let mut parts = [shape(0..cut), shape(cut..text.len())];
            if level == 1 {
                parts.reverse();
            }
            let parts = parts.iter().flat_map(|part| &part.glyphs);
            assert!(parts.eq(&whole.glyphs), "{text:?} at {level} cut at {cut}");
        }
    }
    (cuts, starts.len(), whole.glyphs.len())
}

#[test]
fn a_mark_that_changes_letters_elsewhere_leaves_no_place_to_cut() {
    let italic = FontStyle {
        font: FontId::generic(0, true),
        ..styled(400, 17.)
    };
    // The first letter has no glyph of its own; the second text begins with its mark.
    for (level, style, text) in [
        (0, &italic, "\u{1e1c}-q\u{302}"),
        (1, &italic, "\u{1e1c}-q\u{302}"),
        (0, &italic, "\u{1e1c}-q\u{903}"),
        (1, &styled(400, 17.), "\u{306}\u{374}x"),
    ] {
        assert_eq!(cut_where_it_may_be(level, text, style).0, 0, "{text:?}");
    }
    // Without the mark, or from left to right, there are places.
    assert!(cut_where_it_may_be(0, "\u{1e1c}-q", &italic).0 > 0);
    assert!(cut_where_it_may_be(0, "x\u{306}\u{374}x", &styled(400, 17.)).0 > 0);
}

#[test]
fn a_text_cut_where_it_may_be_has_the_same_glyphs() {
    let parts = [
        "A", "V", "T", "o", "y", ".", " ", "-", ">", "=", "1", "x", "0", "f", "i", "\u{301}",
        "\u{323}", "g\u{303}", "\u{200d}", "Т", "а", "\"", "(", "W", ",",
    ];
    let mut seed = 1_u32;
    let mut any = |of: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % of
    };
    let (mut cuts, mut accents) = (0, 0);
    for level in [0, 1].repeat(300) {
        let text: String = (0..12).map(|_| parts[any(parts.len())]).collect();
        let style = styled([400, 500, 600, 700][any(4)], 17.);
        let (allowed, clusters, glyphs) = cut_where_it_may_be(level, &text, &style);
        cuts += allowed;
        accents += usize::from(clusters < glyphs);
    }
    assert!(
        cuts > 2_000 && accents > 200,
        "{cuts} cuts, {accents} accents"
    );
}

#[test]
fn a_line_is_as_tall_as_in_a_browser() {
    for row in rows(|weight| weight) {
        // A word in the backup stands on a line of Explain Flat.
        if row.family != "backup" {
            assert_eq!(row.here[1], row.there[1], "{}", row.text);
        }
    }
    let mut shaper = BundledShaper::default();
    let style = styled(500, 13.);
    let mut line = |text| {
        let font = shaper.fallback(text, &style, Lang(0))[0].1;
        (font, shaper.metrics(font))
    };
    let ((plain, own), (backup, stands_in)) = (line("Nahr"), line("Naḥr"));
    assert_ne!(plain, backup);
    assert_eq!(own, stands_in);
}

#[test]
fn an_index_holds_its_whole_face() {
    let mut shaper = BundledShaper::default();
    let mut face = |font: FontId, weight: u16| {
        let style = FontStyle {
            font,
            ..styled(weight, 16.)
        };
        Face::of(shaper.fallback("a", &style, Lang(0))[0].1.0)
    };
    assert_eq!(face(FontId(0), 600).absent(), None);
    assert_ne!(face(FontId(0), 600), face(FontId(0), 700));
    let resolved = FontId(face(FontId(0), 600).index());
    assert_eq!(face(resolved, 400), face(FontId(0), 600));
    assert_eq!(face(FontId::generic(2, false), 600).absent(), None);
    assert_eq!(face(FontId::generic(0, true), 600).absent(), None);
    for (family, italic, absent) in [
        (2, true, "in monospaced italics"),
        (1, false, "in a serif font"),
    ] {
        let face = face(FontId::generic(family, italic), 600);
        assert_eq!(face.absent(), Some(absent));
    }
}

/// A platform's shaper, whose one fallback font is number 7 of its catalogue.
struct Platform(Vec<ShapeRequest<'static>>);

impl Shaper for Platform {
    fn shape(&mut self, req: &ShapeRequest<'_>) -> ShapedRun {
        self.0.push(ShapeRequest {
            paragraph: "",
            shared: None,
            ..req.clone()
        });
        DeterministicShaper::default().shape(req)
    }

    fn metrics(&mut self, font: FontId) -> FontMetrics {
        DeterministicShaper { em: font.size() }.metrics(font)
    }

    fn primary(&mut self, style: &FontStyle) -> FontId {
        FontId(3).at_size(style.size)
    }

    fn fallback(&mut self, text: &str, style: &FontStyle, _: Lang) -> Vec<(Range<usize>, FontId)> {
        assert!(
            style
                .font
                .generic_spec()
                .is_none_or(|(family, _)| family < 4)
        );
        vec![(0..text.len(), FontId(7).at_size(style.size))]
    }

    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }

    fn language(&mut self, _: &str) -> Lang {
        Lang(40)
    }

    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

#[test]
fn the_platforms_fonts_stand_in_for_what_the_bundled_one_does_not_have() {
    let platform = Rc::new(RefCell::new(Platform(vec![])));
    let mut shaper = BundledShaper::with_platform(platform.clone());
    let style = styled(700, 20.);
    let mut parts = |text: &str, style: &FontStyle| {
        let parts = shaper.fallback(text, style, Lang(0)).into_iter();
        let parts = parts.map(|(range, font)| (text[range].to_owned(), Face::of(font.0)));
        parts.collect::<Vec<_>>()
    };
    let backup = Face::of(
        BundledShaper::default().fallback("ḥ", &style, Lang(0))[0]
            .1
            .0,
    );
    let (ours, theirs) = (Face::of(700), Face::lent(7));
    let row = |parts: &[(&str, Face)]| {
        let own = parts.iter().map(|(text, face)| (text.to_string(), *face));
        own.collect::<Vec<_>>()
    };
    assert_eq!(
        parts("all “plain” Łódź", &style),
        row(&[("all “plain” Łódź", ours)])
    );
    // A word is in one font, with the space after it.
    assert_eq!(
        parts("to Naḥr, by 日本ḥ", &style),
        row(&[
            ("to ", ours),
            ("Naḥr, ", backup),
            ("by ", ours),
            ("日本", theirs),
            ("ḥ", backup)
        ])
    );
    // Spaces and joiners stay with what is before them, and a character that is to look like an
    // emoji is not the bundled font's.
    assert_eq!(
        parts("a 日本 語, b ❤\u{fe0f}1\u{fe0f}\u{20e3}", &style),
        row(&[
            ("a ", ours),
            ("日本 語", theirs),
            (", b ", ours),
            ("❤\u{fe0f}1\u{fe0f}\u{20e3}", theirs)
        ])
    );
    // Beside Extra Flat, which is heavy, another font is not light.
    let title = FontStyle {
        font: FontId::generic(4, false),
        ..styled(400, 20.)
    };
    let (extra, bold) = (parts("a", &title)[0].1, parts("ḥ", &styled(600, 20.))[0].1);
    assert_eq!(
        parts("to Naḥr 日", &title),
        row(&[("to ", extra), ("Naḥr ", bold), ("日", theirs)])
    );
    assert_ne!(extra, parts("a", &style)[0].1);
    let mono = FontStyle {
        font: FontId::generic(2, true),
        ..style.clone()
    };
    assert_eq!(parts("slanted", &mono), row(&[("slanted", theirs)]));
    let capitals = FontStyle {
        features: FeatureSetId::SMALL_CAPS,
        ..style.clone()
    };
    assert_eq!(parts("Small", &capitals), row(&[("Small", theirs)]));
    // The platform has the only other italic, and a word is in one font there too.
    let italic = FontStyle {
        font: FontId::generic(0, true),
        ..style.clone()
    };
    let slanted = parts("a", &italic)[0].1;
    assert_eq!(slanted.platform(), None);
    assert_eq!(
        parts("to Naḥr, “by” 日", &italic),
        row(&[
            ("to ", slanted),
            ("Naḥr, ", theirs),
            ("“by” ", slanted),
            ("日", theirs)
        ])
    );
    assert_eq!(
        shaper.primary(&mono),
        FontId(Face::lent(3).index()).at_size(20.)
    );

    let font = shaper.fallback("日", &style, Lang(0))[0].1;
    let request = ShapeRequest {
        paragraph: "日",
        shared: None,
        context: 0..3,
        target: 0..3,
        font,
        features: FeatureSetId(0),
        level: BidiLevel(0),
        script: Script(0),
        lang: shaper.language("ja"),
    };
    assert_eq!(shaper.shape(&request).font, font);
    // The platform is asked by its own numbers.
    let asked = &platform.borrow().0[0];
    assert_eq!((asked.font, asked.lang), (FontId(7).at_size(20.), Lang(40)));
}
