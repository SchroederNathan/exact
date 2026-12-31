//! The fonts packed with an app (LLP 1271.007 D4). Nothing is installed: DirectWrite reads each
//! file from this program's memory.
#[cfg(windows)]
mod set;

use exact_plan::Plan;
use std::collections::BTreeMap;
#[cfg(all(windows, feature = "uniform"))]
use windows::Win32::Graphics::DirectWrite::IDWriteFont;

/// What the declared faces and the plan's `font-family` lists draw with.
pub struct Fonts {
    #[cfg(windows)]
    set: set::Set,
}

impl Fonts {
    /// Whether the plan declares a font file.
    pub fn needed(plan: &Plan) -> bool {
        !plan.faces.is_empty()
    }

    /// Open every declared face of `plan` in `files`, which has them by their source.
    pub fn read(plan: &Plan, files: BTreeMap<String, Vec<u8>>) -> Result<Self, String> {
        for face in &plan.faces {
            let source = plan.str(face.source);
            if !files.contains_key(source) {
                return Err(format!("The app's package has no font `{source}`."));
            }
        }
        Ok(Self {
            #[cfg(windows)]
            set: set::Set::new(plan, &files)?,
        })
    }

    /// The fonts of the list that the plan numbers `stack`, at the size of the text.
    #[cfg(windows)]
    pub(crate) fn list(
        &self,
        stack: u16,
        weight: u16,
        italic: bool,
        size: f32,
    ) -> windows::core::Result<exact_windows_editor::tsf::FontList> {
        self.set.list(stack, weight, italic, size)
    }
}

/// The uniform renderer draws the page's text in the same fonts (LLP 1172.023.007 D4).
#[cfg(all(windows, feature = "uniform"))]
impl exact_uniform_windows::Packed for Fonts {
    fn lead(
        &self,
        (stack, weight, italic, size): exact_uniform_windows::Asked,
    ) -> windows::core::Result<IDWriteFont> {
        let list = self.list(stack, weight, italic, size)?;
        Ok(list.lead().font.clone())
    }

    fn parts(
        &self,
        (stack, weight, italic, size): exact_uniform_windows::Asked,
        text: &str,
    ) -> windows::core::Result<Vec<exact_uniform_windows::TextPart>> {
        let list = self.list(stack, weight, italic, size)?;
        let parts = list.parts(text).into_iter();
        Ok(parts.map(|(part, font)| (part, font.cloned())).collect())
    }
}

/// The place of the face that draws a weight and slant, given the weights and slant of each
/// (<https://drafts.csswg.org/css-fonts-4/#font-style-matching>).
#[cfg_attr(not(windows), allow(dead_code))]
fn nearest(
    faces: impl Iterator<Item = ([u16; 2], bool)>,
    weight: u16,
    italic: bool,
) -> Option<usize> {
    let rank = |&(_, ([low, high], slanted)): &(usize, ([u16; 2], bool))| {
        let heavier = low > weight;
        let away = low.saturating_sub(weight) + weight.saturating_sub(high);
        // Above 500 look heavier first, and otherwise lighter. From 400 a weight up to 500
        // comes before both.
        let turn = match away {
            0 => 0,
            _ if heavier && weight >= 400 && low <= 500 => 0,
            _ => 1 + u8::from(heavier != (weight > 500)),
        };
        (slanted != italic, turn, away)
    };
    faces.enumerate().min_by_key(rank).map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::nearest;

    #[test]
    fn seeded_a_weight_takes_the_face_that_css_picks() {
        let picks = |weight, all: &[u16]| {
            let faces = all.iter().map(|&w| ([w, w], false));
            all[nearest(faces, weight, false).unwrap()]
        };
        assert_eq!(picks(400, &[300, 500]), 500);
        assert_eq!(picks(440, &[400, 500]), 500);
        assert_eq!(picks(400, &[300, 600]), 300);
        assert_eq!(picks(500, &[400, 600]), 400);
        assert_eq!(picks(300, &[200, 310]), 200);
        assert_eq!(picks(350, &[400, 700]), 400);
        assert_eq!(picks(600, &[590, 900]), 900);
        assert_eq!(picks(800, &[400, 700]), 700);
    }

    #[test]
    fn seeded_a_range_covers_its_weights_and_the_slant_comes_first() {
        let faces = [([100, 900], false), ([700, 700], true)];
        let pick = |weight, italic| nearest(faces.into_iter(), weight, italic);
        assert_eq!(pick(650, false), Some(0));
        assert_eq!(pick(400, true), Some(1));
        assert_eq!(nearest([].into_iter(), 400, false), None);
    }

    /// The width of a text in the app's font at 64 pixels, how many fonts it has, and the edges of what
    /// the renderer draws of its first letter.
    #[cfg(all(windows, feature = "uniform"))]
    fn drawn(weights: &str, weight: u16, text: &str) -> (f32, usize, [f32; 2]) {
        use exact_layout::{FontId, FontStyle, Lang, ShapeRequest, Shaper};
        use exact_uniform_windows::{letter, shaper, Drawn, LetterKey};
        let folder = tempfile::tempdir().unwrap();
        let [page, font] = ["app.contract", "assets/a.ttf"].map(|name| folder.path().join(name));
        std::fs::create_dir(folder.path().join("assets")).unwrap();
        let inter = "../../web/tests/fixtures/InterVariable.ttf";
        std::fs::copy(inter, &font).unwrap();
        let body = "    text \"a\" font-family=\"Inter, monospace\"\n";
        let source = format!("font \"Inter\"{weights}\n\ncomponent App:\n  view:\n{body}");
        std::fs::write(&page, source).unwrap();
        let plan = contract::compile_path(&page).unwrap();
        let files = [("assets/a.ttf".to_owned(), std::fs::read(font).unwrap())];
        let fonts = super::Fonts::read(&plan, files.into()).unwrap();
        let mut shaper = shaper(Some(std::sync::Arc::new(fonts)));
        let style = FontStyle {
            font: FontId::custom_stack(8, false).at_size(64.),
            size: 64.,
            weight,
            ..Default::default()
        };
        let (mut wide, mut edges) = (0., [f32::MAX, f32::MIN]);
        let parts = shaper.fallback(text, &style, Lang(0));
        for (target, font) in parts.iter().rev().cloned() {
            let run = shaper.shape(&ShapeRequest {
                paragraph: text,
                shared: None,
                context: 0..text.len(),
                target,
                font,
                features: Default::default(),
                level: Default::default(),
                script: Default::default(),
                lang: Lang(0),
            });
            assert!(run.glyphs.iter().all(|glyph| glyph.id != 0), "{text}");
            wide += run.glyphs.iter().map(|glyph| glyph.advance).sum::<f32>();
            let key = LetterKey {
                face: run.font.0,
                size: 64f32.to_bits(),
                glyph: run.glyphs[0].id as u16,
            };
            let Some(Drawn::Form(form)) = letter(key) else {
                panic!("{text} is not drawn");
            };
            edges = form
                .iter()
                .fold([f32::MAX, f32::MIN], |[left, right], part| {
                    use exact_vector::record::Seg;
                    match *part {
                        Seg::Move(x, _) | Seg::Line(x, _) | Seg::Cubic(.., x, _) => {
                            [left.min(x), right.max(x)]
                        }
                        Seg::Close => [left, right],
                    }
                });
        }
        (wide, parts.len(), edges)
    }

    #[cfg(all(windows, feature = "uniform"))]
    #[test]
    fn seeded_the_uniform_renderer_measures_and_draws_in_the_apps_font() {
        let whole = " = \"assets/a.ttf\"";
        // Core Text gives this text 201.6 and 216.1 in the same file, at an optical size of 32.
        for (weight, wide) in [(400, 201.6), (700, 216.1)] {
            let (measured, parts, _) = drawn(whole, weight, "1:22:00");
            assert!((measured - wide).abs() < 0.5, "{weight}: {measured}");
            assert_eq!(parts, 1);
        }
        // The next family has what the first lacks, and the system has the rest.
        assert_eq!(drawn(whole, 400, "a\u{256c}字").1, 3);
        // A file with one weight stands for the heavier ones too, which are drawn a 32nd of the size wider.
        let (light, _, [left, right]) = drawn(":\n  400 = \"assets/a.ttf\"", 400, "I");
        let (bold, _, [from, to]) = drawn(":\n  400 = \"assets/a.ttf\"", 700, "I");
        assert_eq!(light, bold);
        assert!((to - from - (right - left) - 2.).abs() < 0.01);
    }
}
