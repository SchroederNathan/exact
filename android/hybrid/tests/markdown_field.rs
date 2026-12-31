//! A `textarea markup="markdown"` in the bytes that the Android host receives, and the edits and
//! styles that its editor asks for (LLP 1045).

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

#[cfg(all(exact_native, exact_markdown_field, exact_field_commands))]
const SOURCE: &str = r##"component App:
  state note = "# Plan"
  state markup = "markdown"
  state edits = 0
  action typed(value: string):
    note = value
  action bold:
    setSelectionRange("note", 2, 6)
    format("note", "bold")
    format("note", "link", "https://e.dev/é")
    format("missing", "bold")
  action wrap:
    edits = edits + 1
    format("note", "bold")
    blur()
  action plain:
    markup = "none"
  view:
    column:
      textarea id="note" value=note input=typed markup=markup aria-label="Note" testId="note"
      textarea value=note input=typed aria-label="Source" testId="source"
      button "Bold" press=bold testId="bold"
      button "Wrap" press=wrap testId="wrap"
      text edits.toString()
      button "Plain" press=plain testId="plain"
"##;

fn boot(source: &str) -> Result<Session, String> {
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let plan = contract::compile(source).unwrap().encode();
    Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure)
}

#[cfg(not(any(exact_core_product, exact_markdown_field)))]
#[test]
fn a_markdown_field_needs_a_host_that_draws_it() {
    let source = r#"component App:
  state note = "a"
  view:
    column:
      textarea bind=note aria-label="Note" markup="markdown"
"#;
    let error = boot(source).err().unwrap();
    assert!(error.contains("exact_markdown_field"), "{error}");
}

#[cfg(all(exact_native, exact_markdown_field, exact_field_commands))]
mod wire;

#[cfg(all(exact_native, exact_markdown_field, exact_field_commands))]
#[test]
fn the_field_says_that_it_is_markdown_and_format_carries_its_text() {
    let mut session = boot(SOURCE).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let shows = |scene: &wire::Mirror, name| scene.nodes[&scene.by_test_id(name).unwrap()].markdown;
    assert!(shows(&scene, "note") && !shows(&scene, "source"));

    let press = |session: &mut Session, scene: &mut wire::Mirror, name| {
        let id = scene.by_test_id(name).unwrap();
        assert!(session.press(scene.revision, id, scene.nodes[&id].generation, 1));
        scene.apply(&session.take_and_acknowledge_delta().unwrap());
    };
    press(&mut session, &mut scene, "bold");
    let field = scene.by_test_id("note").unwrap();
    // Each text follows the four rows of 24 bytes. The host says that no field has the number 0.
    assert_eq!(
        scene.reveals,
        [
            [field, 5, 2, 6, 0, 0],
            [field, 7, 96, 5, 0, 0],
            [field, 7, 101, 21, 0, 0],
            [0, 7, 122, 5, 0, 0]
        ]
    );
    assert_eq!(scene.formats, ["bold\n", "link\nhttps://e.dev/é", "bold\n"]);

    press(&mut session, &mut scene, "wrap");
    assert_eq!(scene.reveals, [[field, 7, 48, 5, 0, 0], [0, 4, 0, 0, 0, 0]]);
    assert_eq!(scene.formats, ["bold\n"]);
    press(&mut session, &mut scene, "plain");
    assert!(!shows(&scene, "note"), "markup turned off");
}

#[cfg(all(
    exact_native,
    exact_markdown_field,
    exact_field_commands,
    exact_set_range_text
))]
#[test]
fn replacements_follow_format_and_precede_blur() {
    let source = SOURCE.replace(
        "    blur()",
        r#"    setRangeText("note", "é", 2, 6, "end")
    setRangeText("note", "")
    blur()"#,
    );
    let mut session = boot(&source).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let field = scene.by_test_id("note").unwrap();
    let wrap = scene.by_test_id("wrap").unwrap();
    assert!(session.press(scene.revision, wrap, scene.nodes[&wrap].generation, 1));
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(
        scene.reveals,
        [
            [field, 7, 96, 5, 0, 0],
            [field, 11, 101, 2, 2, 6],
            [field, 8, 103, 0, u32::MAX, u32::MAX],
            [0, 4, 0, 0, 0, 0]
        ],
        "an action that also changes the scene keeps its order"
    );

    assert_eq!(scene.formats, ["bold\n", "é", ""]);
}

#[cfg(all(exact_native, exact_markdown_field))]
#[path = "../../../markdown/tests/commands/cases.rs"]
mod cases;

#[cfg(all(exact_native, exact_markdown_field))]
mod edits {
    use super::cases::CASES;
    use exact_android::fields::markdown::{format, rows, Formatted};
    use exact_markdown::Range;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// The text without its marks, and the UTF-16 offsets that they name.
    fn read(marked: &str) -> (Vec<u16>, Range) {
        let mut parts = marked.split('|').map(|part| units(part).len() as u32);
        let start = parts.next().unwrap();
        let inside = parts.next().unwrap();
        // One mark is a caret, and what follows it is the rest of the text.
        let end = parts.next().map_or(start, |_| start + inside);
        (units(&marked.replace('|', "")), Range::new(start, end))
    }

    fn applied(source: &[u16], selection: Range, edit: &Formatted) -> (Vec<u16>, Range) {
        let Some([start, end, a, b]) = edit.ranges else {
            return (source.to_vec(), selection);
        };
        let mut text = source.to_vec();
        text.splice(start as usize..end as usize, units(&edit.text));
        (text, Range::new(a, b))
    }

    #[test]
    fn a_command_is_one_replacement() {
        for [before, name, argument, after] in CASES {
            let (source, selection) = read(before);
            let edit = format(&source, selection, &[*name, *argument].join("\n"));
            assert_eq!(edit.ranges.is_none(), before == after, "{before} {name}");
            assert_eq!(
                applied(&source, selection, &edit),
                read(after),
                "{before} {name}"
            );
        }
    }

    #[test]
    fn a_block_moves_and_says_where() {
        let (source, selection) = read("one\n\nt|wo");
        let edit = format(&source, selection, "moveBlockUp\n");
        assert_eq!(applied(&source, selection, &edit), read("t|wo\n\none"));
        assert!(!edit.said.is_empty());
        let stuck = format(&source, selection, "moveBlockDown\n");
        assert!(stuck.ranges.is_none() && stuck.said == "Block is already last");
    }

    #[test]
    fn half_a_character_is_styled_around_and_never_rewritten() {
        let mut source = units("**a** ");
        source.push(0xd83d);
        assert_eq!(
            rows(&source, Some(Range::new(2, 2))).len(),
            9,
            "two markers and the bold text"
        );
        let edit = format(&source, Range::new(2, 3), "bold\n");
        assert_eq!(edit, Formatted::default());
    }

    #[test]
    fn block_marks_keep_a_visible_sign() {
        let cases = [
            ("- item", -2),
            ("- [ ] todo", -3),
            ("- [x] done", -4),
            ("> quote", -5),
            ("---", -6),
            ("note[^1]", 64),
        ];
        let actual = cases.map(|(source, _)| rows(&units(source), None));
        for ((source, look), marks) in cases.iter().zip(&actual) {
            assert!(
                marks.chunks_exact(3).any(|r| r[2] == *look),
                "{source}: {actual:?}"
            );
        }
    }

    #[test]
    fn nested_quotes_keep_each_bar() {
        let marks = rows(&units("> > text"), None);
        let bars: Vec<_> = marks.chunks_exact(3).filter(|r| r[2] == -5).collect();
        assert_eq!(bars, [[0, 2, -5], [2, 4, -5]]);
    }

    #[test]
    fn quoted_footnotes_are_dimmed_once() {
        assert_eq!(rows(&units("> note[^1]"), None), [0, 10, 128, 0, 2, -5]);
    }

    #[test]
    fn hidden_markers_leave_source_offsets_intact() {
        let source = units("# Plan\n\n**bold**\n\n[x](url)");
        for (selection, shown) in [
            (None, "Plan\n\nbold\n\nx"),
            (Some((3, 3)), "# Plan\n\nbold\n\nx"),
            (Some((11, 11)), "Plan\n\n**bold**\n\nx"),
            (Some((19, 19)), "Plan\n\nbold\n\n[x](url)"),
            (Some((3, 18)), "# Plan\n\n**bold**\n\nx"),
        ] {
            let mut visible = source.clone();
            let looks = rows(&source, selection.map(|(a, b)| Range::new(a, b)));
            for row in looks.chunks_exact(3).rev().filter(|r| r[2] == -1) {
                visible.drain(row[0] as usize..row[1] as usize);
            }
            assert_eq!(visible, units(shown), "{selection:?}");
        }
    }

    /// `MarkdownFieldTest.kt` draws these rows.
    #[test]
    fn a_page_with_each_kind_of_mark_has_these_rows() {
        let page = include_str!("jvm/markdown-page.md");
        let text = units(page);
        let mut table = String::new();
        for row in rows(&text, Some(Range::new(0, text.len() as u32))).chunks(3) {
            let [start, end, look] = [row[0], row[1], row[2]];
            let covered = String::from_utf16_lossy(&text[start as usize..end as usize]);
            table += &format!("{start} {end} {look} {covered:?}\n");
        }
        assert_eq!(table, include_str!("jvm/markdown-page.rows"));
    }
}
