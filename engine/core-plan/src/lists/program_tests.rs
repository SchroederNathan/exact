use super::*;

const LIST: &str = r##"component Board
  state picked = -1
  action choose(i: number)
    picked = i
  view
    list virtualized=true listStyle="none" estimated-item-height=40 width="100%" height="100%"
      for item, i in ["#aabbcc", "#124", "#ffeecc"] key=i
        button display="flex" press=choose(i) width="100%" height=40 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : item)
          text `Seat ${i} • open` color="#fff" font-size=14 text-align="center"
"##;

#[test]
fn seeded_opening_uses_the_literal_caption_and_declines_unresolved_ink() {
    let open = |ink: &str| {
        let source = LIST.replace("#fff", ink);
        Opening::lower(&contract::compile(&source).unwrap())
    };
    for (ink, rgba) in [
        ("#fff", 0xffffffff),
        ("#7EF", 0x77eeffff),
        ("#12aBcD", 0x12abcdff),
    ] {
        let opening = open(ink).unwrap();
        assert_eq!(opening.ink, rgba);
        assert_eq!(opening.size, 14);
        assert_eq!(opening.table.rows[1].caption, "Seat 1 • open");
    }
    assert!(open("#ffda3780").is_none());
    assert!(open("light-dark(#fff, #000)").is_none());
}

fn build(s: &str) -> Option<Program> {
    Program::compile(&contract::compile(s).unwrap())
}

#[test]
fn seeded_row_program_uses_compiled_bindings_and_committed_selection() {
    let program = build(LIST).unwrap();
    let plain = program.snapshot(|_| Some(&Value::Number(-1.))).unwrap();
    assert_eq!(program.height, 40);
    assert_eq!(plain.rows.len(), 3);
    assert_eq!(plain.rows[1].caption, "Seat 1 • open");
    assert_eq!(plain.rows[1].fill, 0x112244ff);
    assert_eq!(program.selection.as_ref().unwrap().0, "picked");

    let picked = program.snapshot(|_| Some(&Value::Number(1.))).unwrap();
    assert_eq!(plain.height, 40);
    assert_eq!(plain.fill(1), 0x112244ff);
    assert_eq!(picked.fill(1), 0xff0000ff);
    assert_eq!(picked.fill(0), 0xaabbccff);
    assert!(Arc::ptr_eq(&picked.rows, &plain.rows));
    assert!(program.snapshot(|_| None).is_none());

    let spaced =
        build(&LIST.replace("Seat ${i} • open", "    Seat   ${i}    •    open    ")).unwrap();
    let spaced = spaced.snapshot(|_| Some(&Value::Number(-1.))).unwrap();
    assert_eq!(spaced.rows[1].caption, "Seat 1 • open");
    assert_eq!(spaced.rows[1].name(), "    Seat   1    •    open    ");

    let words = LIST
        .replace("Seat ${i} • open", "Name: ${item}")
        .replace("(picked == i ? \"#ff0000\" : item)", "\"#123456\"");
    let names = build(&words).unwrap().snapshot(|_| None).unwrap();
    assert_eq!(names.rows[2].caption, "Name: #ffeecc");
    assert_eq!(names.rows[2].fill, 0x123456ff);
    assert!(names.selected.is_none());
}

#[test]
fn seeded_row_program_keeps_unsafe_templates_on_the_existing_path() {
    for (pattern, replacement) in [
        (
            "height=40 flex-shrink",
            "height=(i == 0 ? 40 : 42) flex-shrink",
        ),
        ("height=40 flex-shrink", "height=41 flex-shrink"),
        ("press=choose(i) ", ""),
        ("#ffeecc", "#ffeecc44"),
        ("Seat ${i}", "Seat ${picked}"),
        ("choose(i) width", "choose(i) disabled=(i == 2) width"),
        (
            "text-align=\"center\"",
            "text-align=\"center\"\n          text \"detail\"",
        ),
        ("font-size=14", "font-size=(i == 0 ? 14 : 16)"),
        ("font-size=14", "font-size=picked"),
        (
            "virtualized=true listStyle=\"none\" estimated-item-height=40",
            "listStyle=\"none\"",
        ),
        ("key=i", "key=item"),
        ("appearance=\"none\"", "appearance=\"none\" opacity=0.8"),
    ] {
        let s = LIST.replace(pattern, replacement);
        assert_ne!(s, LIST);
        assert!(build(&s).is_none(), "{pattern} replaced by {replacement:?}");
    }
}

#[test]
fn seeded_live_rows_reject_ambiguous_data_and_old_inputs() {
    let data = r##"["#aabbcc", "#124", "#ffeecc"]"##;
    let source = LIST
        .replace(&format!("in {data} key=i"), "in colors key=item")
        .replace(
            "  state picked",
            &format!("  state colors = {data}\n  state picked"),
        );
    let program = build(&source).unwrap();
    let values = |items: &[&str]| Value::list(items.iter().map(|s| Value::from(*s)).collect());
    let a = values(&["#123", "#456"]);
    let b = values(&["#456", "#123"]);
    let read = |input: &Value| {
        program.snapshot(|n| {
            if n == "colors" {
                Some(input)
            } else {
                Some(&Value::Number(-1.))
            }
        })
    };
    let first = read(&a).unwrap();
    assert_eq!(
        program.current(&first, |_| Some(&a)).unwrap()[1].as_str(),
        Some("#456")
    );
    assert!(program.current(&first, |_| Some(&b)).is_none());
    let next = read(&b).unwrap();
    assert!(program.current(&first, |_| Some(&a)).is_none());
    assert!(program.current(&next, |_| Some(&b)).is_some());
    assert_eq!(next.fill(0), 0x445566ff);
    assert!(read(&values(&["#abc", "#abc"])).is_none());
    assert!(read(&values(&["#123", "invalid"])).is_none());
    assert!(read(&values(&[])).is_none());
    assert!(read(&Value::list(vec![Value::Number(42.)])).is_none());
    let restored = read(&a).unwrap();
    assert!(!Arc::ptr_eq(&first.rows, &restored.rows));
    assert!(program.current(&first, |_| Some(&a)).is_none());
    assert!(build(&source.replace("key=item", "key=i")).is_none());
}

#[test]
fn seeded_row_colors_keep_computed_channels_and_decline_transparency() {
    let plan = build(
        &LIST
            .replace("#aabbcc", "rgb(17, 34, 51)")
            .replace("#124", "hsl(120, 100%, 50%)"),
    )
    .unwrap();
    let table = plan.snapshot(|_| Some(&Value::Number(-1.))).unwrap();
    assert_eq!(table.fill(0), 0x112233ff);
    assert_eq!(table.fill(1), 0x00ff00ff);
    for bad in ["rgba(255, 0, 0, 0.5)", "transparent"] {
        assert!(build(&LIST.replace("#124", bad)).is_none());
        assert!(build(&LIST.replace("#ff0000", bad)).is_none());
    }
    assert!(build(&LIST.replace("#124", "not-a-color")).is_none());
    assert!(contract::compile(&LIST.replace("#ff0000", "not-a-color")).is_err());
}

#[test]
fn seeded_visible_rows_include_each_exposed_pixel_and_focus_transition() {
    let table = Opening::lower(&contract::compile(LIST).unwrap())
        .unwrap()
        .table;
    assert_eq!(table.visible(-10, 51), 0..2);
    assert_eq!(table.visible(0, 40), 0..1);
    assert_eq!(table.visible(39, 42), 0..3);
    assert_eq!(table.visible(40, 40), 1..2);
    assert_eq!(table.visible(80, 600), 2..3);
    assert!(table.visible(40, 0).is_empty());
    assert!(table.visible(1, 0).is_empty());
    assert!(table.visible(i32::MAX, 40).is_empty());
    assert!(table.stays_offscreen(0, 40, 80, 40));
    assert!(!table.stays_offscreen(0, 39, 80, 40));
    assert!(!table.stays_offscreen(0, 80, 39, 40));
    assert!(!table.stays_offscreen(1, 1, 79, 40));
}

#[test]
fn seeded_caption_alphabet_tracks_the_displayed_text() {
    let latin = |text: &str| {
        let source = LIST.replace("Seat ${i} • open", text);
        let opening = Opening::lower(&contract::compile(&source).unwrap()).unwrap();
        opening.table.rows[0].basic_latin
    };
    assert!(latin("Seat ${i}  available"));
    assert!(!latin("123"));
    assert!(!latin("Seat ${i} • open"));
    assert!(!latin("A界"));
    assert!(!latin("e\u{301}"));
    assert!(!latin("Heading שלום"));
    assert!(latin(&"a".repeat(256)));
    assert!(!latin(&"a".repeat(257)));
}

#[test]
fn seeded_row_expansion_keeps_each_raw_name_and_renders_every_index() {
    let template = [
        Part::Text("Seat ".into()),
        Part::Index,
        Part::Text(" ".into()),
        Part::Item,
        Part::Index,
    ];
    let cases = [
        "A", "   B\t ", "C界", "D", "\u{a0}א", "F", "G", "H", "I", "J", "K",
    ];
    let rows = expand(&template, Some(0xffffffff), cases.into_iter().map(Some)).unwrap();
    assert_eq!(rows[0].caption, "Seat 0 A0");
    assert_eq!(rows[1].caption, "Seat 1 B 1");
    assert_eq!(rows[1].name(), "Seat 1    B\t 1");
    assert_eq!(rows[2].name(), "Seat 2 C界2");
    assert_eq!(rows[4].caption, "Seat 4 \u{a0}א4");
    assert_eq!(rows[10].name(), "Seat 10 K10");
    let long = format!("  {}  ", "x".repeat(257));
    let items = [Some(long.as_str()), Some("ok")];
    let more = expand(&[Part::Item], Some(0xffffffff), items.into_iter()).unwrap();
    assert_eq!(more[0].name(), long);
    assert_eq!(more[0].caption, "x".repeat(257));
    assert_eq!(more[1].name(), "ok");
    assert!(rows[1].basic_latin && !rows[2].basic_latin);
    assert!(expand(
        &template,
        Some(0xffffffff),
        [Some("A"), Some("\0")].into_iter()
    )
    .is_none());
}
