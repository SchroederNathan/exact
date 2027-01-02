//! A text that is read from the pairs of its characters is the text that its font shapes whole.
use exact_layout::{
    BidiLevel, FeatureSetId, FontId, Lang, Script, ShapeRequest, ShapedRun, Shaper,
};
use exact_text_tables::Script as Of;
use exact_uniform_text::BundledShaper;

/// The faces that have pairs: Explain Flat in its four weights, the italic, Exchequer Mono, Extra Flat.
const FACES: [u32; 9] = [
    400,
    500,
    600,
    700,
    400 | 8 << 16,
    700 | 8 << 16,
    400 | 2 << 16,
    700 | 2 << 16,
    600 | 7 << 16,
];

/// How a text is asked for. Each has pairs of its own.
#[derive(Clone, Copy, Debug)]
struct Asked {
    face: u32,
    features: FeatureSetId,
    script: Of,
    lang: Lang,
}

fn asked() -> impl Iterator<Item = Asked> {
    let ways = [
        (FeatureSetId(0), Of::Latin),
        (FeatureSetId::TABULAR, Of::Latin),
        (FeatureSetId(0), Of::Common),
        (FeatureSetId::TABULAR, Of::Common),
    ];
    FACES.into_iter().flat_map(move |face| {
        ways.map(|(features, script)| Asked {
            face,
            features,
            script,
            lang: Lang(0),
        })
    })
}

/// Shapes a paragraph from the byte `start`.
fn shape(
    shaper: &mut BundledShaper,
    text: &str,
    start: usize,
    asked: Asked,
    size: f32,
) -> ShapedRun {
    shaper.shape(&ShapeRequest {
        paragraph: text,
        shared: None,
        context: 0..text.len(),
        target: start..text.len(),
        font: FontId(asked.face).at_size(size),
        features: asked.features,
        level: BidiLevel(0),
        script: Script(asked.script as u32),
        lang: asked.lang,
    })
}

/// Where a text read from its pairs first differs from the text shaped whole: in a glyph, in a
/// place to cut, or in a join that the pairs call safe and the font does not.
fn difference(shaper: &mut BundledShaper, text: &str, asked: Asked, size: f32) -> Option<String> {
    let pairs = shape(shaper, &format!("{text} "), 0, asked, size);
    // A letter that has no pairs sends all of its text to the font.
    let whole = shape(shaper, &format!("{text} ł"), 0, asked, size);
    let flags = |run: &ShapedRun, at: usize| {
        [&run.unsafe_to_break, &run.unsafe_to_concat].map(|flags| flags.as_ref().unwrap()[at])
    };
    let letters: Vec<char> = text.chars().collect();
    (0..letters.len()).find_map(|at| {
        let (ours, theirs) = (pairs.glyphs[at], whole.glyphs[at]);
        let [our_cut, our_join] = flags(&pairs, at);
        let [their_cut, their_join] = flags(&whole, at);
        // The join before a run's first letter is never asked for.
        let same = ours == theirs && our_cut == their_cut && (at == 0 || our_join >= their_join);
        (!same).then(|| {
            let near = &letters[at.saturating_sub(2)..(at + 2).min(letters.len())];
            format!("{near:?} at {at}, {asked:?}: {ours:?}, not {theirs:?}")
        })
    })
}

/// The characters that have pairs, each once.
fn letters() -> Vec<char> {
    let latin = (' '..='~').chain('\u{a0}'..='\u{ff}');
    let latin = latin.filter(|&ch| ch != '\u{ad}');
    latin.chain("–—‘’“”•…€".chars()).collect()
}

/// These in a row, unless a colon is beside a digit, which sends all of a text to the font.
fn row(letters: [char; 3]) -> impl Iterator<Item = char> {
    let numeric = letters.contains(&':') && letters.iter().any(char::is_ascii_digit);
    letters.into_iter().filter(move |_| !numeric)
}

#[test]
fn every_two_characters_in_a_text_are_as_the_font_has_them() {
    let letters = letters();
    let mut shaper = BundledShaper::default();
    for (turn, asked) in asked().enumerate() {
        // Each pair in one of the four ways that a face is asked, beside a third character.
        for (a, &first) in letters.iter().enumerate().skip(turn % 4).step_by(4) {
            let third = |b: usize| letters[(a * 7 + b * 11 + turn * 13) % letters.len()];
            let all = letters.iter().enumerate();
            let text: String = all.flat_map(|(b, &c)| row([first, c, third(b)])).collect();
            assert_eq!(difference(&mut shaper, &text, asked, 16.), None);
        }
    }
}

/// No rule of these fonts that such characters can meet looks at more than three of them.
#[test]
#[ignore = "hourly: shapes every three characters in 36 ways"]
fn every_three_characters_are_as_the_font_has_them() {
    let letters = letters();
    let mut shaper = BundledShaper::default();
    for asked in asked() {
        for (a, &first) in letters.iter().enumerate() {
            for &second in &letters[a..] {
                // `abcabd` holds `abc`, `bca` and `cab`, so the least of three is always first.
                let thirds = letters[a..].iter();
                let text: String = thirds.flat_map(|&it| row([first, second, it])).collect();
                assert_eq!(difference(&mut shaper, &text, asked, 16.), None);
            }
        }
    }
}

#[test]
fn a_language_a_size_and_a_place_in_a_paragraph_change_no_pair() {
    let mut shaper = BundledShaper::default();
    // Other fonts join or change some of these letters in Dutch, Catalan, Turkish and Romanian.
    let text = "“Bíjna” IJ, l·l L·L fi fj: £3.50 (or 4 €) – AWAY To. Vf";
    for (tag, size) in [
        ("en", 9.5),
        ("nl", 16.),
        ("ca", 33.),
        ("tr", 16.),
        ("ro", 16.),
    ] {
        let lang = shaper.language(tag);
        for asked in asked().map(|asked| Asked { lang, ..asked }) {
            assert_eq!(difference(&mut shaper, text, asked, size), None, "{tag}");
            let alone = shape(&mut shaper, text, 0, asked, size);
            let before = "ł: ";
            let part = shape(
                &mut shaper,
                &format!("{before}{text}"),
                before.len(),
                asked,
                size,
            );
            for (part, alone) in part.glyphs.iter().zip(&alone.glyphs) {
                let mut moved = *alone;
                moved.cluster += before.len() as u32;
                assert_eq!(*part, moved);
            }
        }
    }
}

/// The fonts lift a colon between digits, which no pair tells.
#[test]
fn seeded_colon_that_is_read_from_its_pairs_is_refused() {
    let mut shaper = BundledShaper::default();
    let asked = asked().next().unwrap();
    let [whole, before, after] =
        ["1:2", "1:", ":2"].map(|text| shape(&mut shaper, text, 0, asked, 16.));
    assert_eq!(before.glyphs[1].id, after.glyphs[0].id);
    assert_ne!(before.glyphs[1].id, whole.glyphs[1].id);
    assert_eq!(difference(&mut shaper, "at 1:2", asked, 16.), None);
}

#[test]
fn a_line_feed_has_the_same_glyph_and_flags_as_the_font_gives_it() {
    let mut shaper = BundledShaper::default();
    for face in asked() {
        for size in [12., 17.5] {
            // The following letter sends the whole request to the font.
            let whole = shape(&mut shaper, "xx\nł", 2, face, size);
            let single = shape(&mut shaper, "xx\n", 2, face, size);
            assert_eq!(single.glyphs.as_ref(), &whole.glyphs[..1], "{face:?}");
            assert_eq!(single.font, whole.font);
            assert_eq!(
                single.unsafe_to_break.unwrap(),
                whole.unsafe_to_break.unwrap()[..1]
            );
            assert_eq!(
                single.unsafe_to_concat.unwrap(),
                whole.unsafe_to_concat.unwrap()[..1]
            );
        }
    }
}
