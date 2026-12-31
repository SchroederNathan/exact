use super::*;

#[test]
fn edits_at_wraps_include_joining_letters_and_whole_graphemes() {
    let cluster = "e\u{301}";
    let word = "كتَب";
    let text = format!("{cluster}{word}  z");
    let state = ParagraphState::new(
        text,
        TextStyle {
            overflow_wrap: OverflowWrap::Anywhere,
            ..Default::default()
        },
        Settings {
            width: LayoutUnit::from_raw(64),
            ..Default::default()
        },
        Epoch(0),
        &mut DeterministicShaper { em: 1. },
        None,
    )
    .unwrap();
    let first = cluster.len();
    let inside = first + "ك".len();
    let end = first + word.len();
    assert!(state.lines().iter().any(|l| l.source.start == inside));
    assert_eq!(state.expanded_edge(1, false), first);
    assert_eq!(state.expanded_edge(first, true), 0);
    assert_eq!(state.expanded_edge(inside, true), first);
    assert_eq!(state.expanded_edge(inside, false), end);
    assert_eq!(state.expanded_edge(end + 1, true), end);
    assert_eq!(state.expanded_edge(end + 1, false), end + 2);
}

#[test]
fn an_edit_moves_the_lines_after_it_by_their_height_and_the_room_between_them() {
    let new = |text: &str| {
        let properties = TextProperties {
            line_room: LayoutUnit::from_raw(4),
            ..Default::default()
        };
        let style = TextStyle {
            properties: Some(properties.into()),
            ..Default::default()
        };
        let settings = Settings {
            width: LayoutUnit::from_raw(8 * 64),
            ..Default::default()
        };
        let shaper = &mut DeterministicShaper { em: 1. };
        ParagraphState::new(text.into(), style, settings, Epoch(0), shaper, None).unwrap()
    };
    let text = "One two three four five six seven eight nine ten";
    for (range, new_text) in [(0..3, "O"), (0..0, "One two "), (4..8, ""), (3..3, "\n")] {
        let mut state = new(text);
        let edit = EditReceipt {
            epoch: Epoch(1),
            range: range.clone(),
            new_text: new_text.into(),
        };
        state
            .apply(edit, &mut DeterministicShaper { em: 1. }, None)
            .unwrap();
        let mut edited = text.to_string();
        edited.replace_range(range, new_text);
        let fresh = new(&edited);
        assert!(fresh.lines().len() > 3);
        let places = |state: &ParagraphState| -> Vec<_> {
            let lines = state.lines().iter();
            lines.map(|it| (it.source.clone(), it.block)).collect()
        };
        assert_eq!(places(&state), places(&fresh), "{edited:?}");
        let apart = fresh.lines().windows(2);
        assert!(apart
            .into_iter()
            .all(|it| it[1].block == it[0].block + it[0].height + LayoutUnit::from_raw(4)));
    }
}

#[test]
fn seeded_numbered_restarts_require_a_resolved_prefix() {
    let permits = |prefix: &str| {
        let p = Prepared::new_editable(
            &Items::plain(&format!("{prefix}עברית tail")),
            &[TextStyle {
                white_space: WhiteSpace::PreWrap,
                ..Default::default()
            }],
            Settings::default(),
            &mut DeterministicShaper { em: 1. },
        )
        .unwrap();
        restart(&p, prefix.len()).is_some()
    };
    assert!(permits("L0042  "));
    for prefix in [
        "א0042 ",
        "ب0042 ",
        "L١٢ ",
        "L0,2 ",
        "L0\u{301}2 ",
        "L0042",
        "(L0042 ",
        "\u{2066}L0042 ",
    ] {
        assert!(!permits(prefix), "{prefix:?}");
    }
}

#[test]
fn typing_inside_one_style_keeps_a_single_text_run() {
    let mut source = StyledSource::new("az", &Items::plain("az"));
    for i in 1..=64 {
        source.apply(&EditReceipt {
            epoch: Epoch(i as u64),
            range: i..i,
            new_text: "b".into(),
        });
    }
    let text = format!("a{}z", "b".repeat(64));
    let mut items = Items::default();
    source.window(&mut items, &text, 0..text.len());
    assert_eq!(items.text(), text);
    assert_eq!(items.items().len(), 1);
}

fn edited_and_new_lines(
    text: &str,
    edit: Range<usize>,
    new: &str,
    settings: &Settings,
    shaper: &mut dyn Shaper,
) -> [Vec<Line>; 2] {
    let mut paragraph = |text: String| {
        let style = TextStyle::default();
        ParagraphState::new(text, style, settings.clone(), Epoch(0), shaper, None).unwrap()
    };
    let mut whole = text.to_owned();
    whole.replace_range(edit.clone(), new);
    let fresh = paragraph(whole).lines().to_vec();
    let mut state = paragraph(text.to_owned());
    let edit = EditReceipt {
        range: edit,
        new_text: new.to_owned(),
        epoch: Epoch(1),
    };
    state.apply(edit, shaper, None).unwrap();
    [state.lines().to_vec(), fresh]
}

#[test]
fn only_the_first_line_of_an_edited_paragraph_has_the_indent() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let settings = Settings {
            width: LayoutUnit::from_raw(30 * 64),
            indent: LayoutUnit::from_raw(5 * 64),
            direction,
            ..Default::default()
        };
        let mut shaper = DeterministicShaper { em: 10. };
        let [edited, fresh] =
            edited_and_new_lines("aa bb cc dd", 7..8, "x", &settings, &mut shaper);
        assert_eq!(edited, fresh);
    }
}

/// Glyphs are wider in Cyrillic, so that a line shows the script it was shaped with.
struct WideCyrillic;
impl Shaper for WideCyrillic {
    fn shape(&mut self, r: &ShapeRequest<'_>) -> ShapedRun {
        let em = if r.script.0 == UcdScript::Cyrillic as u32 {
            2.
        } else {
            1.
        };
        DeterministicShaper { em }.shape(r)
    }
    fn metrics(&mut self, f: FontId) -> FontMetrics {
        DeterministicShaper { em: 1. }.metrics(f)
    }
    fn fallback(&mut self, t: &str, s: &FontStyle, l: Lang) -> Vec<(Range<usize>, FontId)> {
        DeterministicShaper { em: 1. }.fallback(t, s, l)
    }
    fn fallback_is_edit_local(&self) -> bool {
        true
    }
    fn word_boundaries(&mut self, _: &str, _: Lang) -> Option<Segmentation> {
        None
    }
    fn capabilities(&self) -> ShaperCapabilities {
        DeterministicShaper::default().capabilities()
    }
}

#[test]
fn a_line_of_private_use_characters_keeps_the_script_before_it() {
    let text = "Ж \u{e000} a";
    let settings = Settings {
        width: LayoutUnit::from_raw(64),
        ..Default::default()
    };
    let end = text.len();
    let [edited, fresh] = edited_and_new_lines(text, end..end, "b", &settings, &mut WideCyrillic);
    assert_eq!(edited, fresh);
}
