use exact_engine_api::StyledPlatform;
use exact_scene::text::WhiteSpace;

use super::{find, host, present, Engine, Event, Snapshot, Verdict, VIEWPORT};

/// A host that gives a text without words no line, as iPhones and Android do. Like an iPhone, it
/// collapses the white space of a text of one run itself.
struct NoLine(Box<dyn StyledPlatform>);
impl StyledPlatform for NoLine {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> exact_engine_api::Metrics {
        let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
        let collapses = r.runs.len() == 1
            && matches!(
                r.paragraph.white_space,
                WhiteSpace::Normal | WhiteSpace::Nowrap
            );
        if text.is_empty() || collapses && text.trim_ascii().is_empty() {
            return exact_engine_api::Metrics::new(0., 0., 0.);
        }
        self.0.measure(r)
    }
}

/// The top and the height of the page's boxes, those of the empty text and what follows it among
/// them, on a new page and after the text had a word for a while.
fn boxes(page: &str) -> Vec<[f32; 2]> {
    boxes_with("", page)
}

/// The same with `none` in place of the empty text.
fn boxes_with(none: &str, page: &str) -> Vec<[f32; 2]> {
    let source = |word: &str| {
        format!(
            r#"component App:
  state word = "{word}"
  action fill:
    word = "word"
  action clear:
    word = "{none}"
  view:
    view width=200:
      view:
{page}
      view height=10
      button "Fill" press=fill testId="fill" height=20
      button "Clear" press=clear testId="clear" height=20
"#
        )
    };
    let shown_by = |no_line, word: &str, presses: &[&str]| {
        let plan = contract::compile(&source(word)).unwrap();
        let mut host = host(VIEWPORT);
        if no_line {
            host.platform = Box::new(NoLine(host.platform));
        }
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        for id in presses {
            let node = find(&mut engine, id).unwrap();
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
        }
        let root = scene.item(scene.tables().roots[0]).unwrap();
        let mut rows = vec![];
        for &at in &root.children[..2] {
            let item = scene.item(at).unwrap();
            rows.push([item.node.y, item.node.height]);
            let mut inside = item.children.to_vec();
            while !inside.is_empty() {
                let child = scene.item(inside.remove(0)).unwrap();
                rows.push([child.node.y, child.node.height]);
                inside.splice(0..0, child.children.iter().copied());
            }
        }
        rows
    };
    let shown = |word: &str, presses: &[&str]| {
        let rows = shown_by(false, word, presses);
        assert_eq!(shown_by(true, word, presses), rows, "{word:?}{page}");
        rows
    };
    let new = shown(none, &[]);
    assert_eq!(shown(none, &["fill", "clear"]), new, "{none:?}{page}");
    assert_eq!(shown("word", &["clear"]), new, "{none:?}{page}");
    assert_eq!(shown(none, &["fill"]), shown("word", &[]), "{none:?}{page}");
    new
}

/// A text without words has no line, so margins collapse through it (CSS 2.2 §8.3.1). Chromium and
/// Firefox give these boxes: the block, those in it, and the one after it.
#[test]
fn margins_collapse_through_an_empty_text() {
    let a = "        text \"a\" height=20 margin-bottom=6\n";
    let b = "        text \"b\" height=20 margin-top=10\n";
    let pad = "        view height=8\n";
    let empty = |style: &str| format!("        text word {style}\n");
    assert_eq!(
        boxes(&[a, &empty("")].concat()),
        [[0., 20.], [0., 20.], [26., 0.], [26., 10.]]
    );
    assert_eq!(
        boxes(&[a, &empty(""), b].concat()),
        [[0., 50.], [0., 20.], [26., 0.], [30., 20.], [50., 10.]]
    );
    assert_eq!(
        boxes(&[a, &empty("margin-top=3 margin-bottom=12"), b].concat()),
        [[0., 52.], [0., 20.], [26., 0.], [32., 20.], [52., 10.]]
    );
    assert_eq!(
        boxes(&[pad, &empty("margin-top=7 margin-bottom=7")].concat()),
        [[0., 8.], [0., 8.], [15., 0.], [15., 10.]]
    );
    // One with an edge or a height of its own keeps the margins around it apart.
    assert_eq!(
        boxes(&[a, &empty("padding=1"), b].concat()),
        [[0., 58.], [0., 20.], [26., 2.], [38., 20.], [58., 10.]]
    );
    assert_eq!(
        boxes(&[a, &empty("min-height=5"), b].concat()),
        [[0., 61.], [0., 20.], [26., 5.], [41., 20.], [61., 10.]]
    );
    // Two runs without words are no line either. Each has a row of its own, without a size.
    let runs = "        text:\n          text word\n          text word\n";
    assert_eq!(
        boxes(&[a, runs, b].concat()),
        [
            [0., 50.],
            [0., 20.],
            [26., 0.],
            [0., 0.],
            [0., 0.],
            [30., 20.],
            [50., 10.]
        ]
    );
}

/// An item without a baseline has one at its bottom edge (CSS Box Alignment 3 §9.1).
#[test]
fn an_empty_text_stands_with_its_bottom_edge_on_a_baseline() {
    let row = "        view display=\"flex\" align-items=\"baseline\":
          view width=20 height=10
          text word padding-top=5\n";
    assert_eq!(
        boxes(row),
        [[0., 10.], [0., 10.], [0., 10.], [5., 5.], [10., 10.]]
    );
}

/// White space that collapses leaves no line (CSS Text 3 §4.1.2). Other white space is one, 16 high
/// here. Chromium and Firefox give these boxes.
#[test]
fn a_text_of_collapsing_spaces_is_an_empty_text() {
    let page = |text: &str| {
        let a = "        text \"a\" height=20 margin-bottom=6\n";
        let b = "        text \"b\" height=20 margin-top=10\n";
        [a, text, b].concat()
    };
    for (white_space, spaces, line) in [
        ("normal", " ", 0.),
        ("normal", " \\t\\n ", 0.),
        ("nowrap", " ", 0.),
        ("pre-line", " \\t", 0.),
        ("pre-wrap", " ", 16.),
        ("pre", " ", 16.),
        // The host of these tests counts a line after the break too, the browsers do not.
        ("pre-line", " \\n", 32.),
        // No-break and em spaces are letters.
        ("normal", "\\u{a0}", 16.),
        ("normal", "\\u{2003}", 16.),
    ] {
        let text = format!("        text word white-space=\"{white_space}\"\n");
        let next = if line == 0. { 30. } else { 36. + line };
        assert_eq!(
            boxes_with(spaces, &page(&text)),
            [
                [0., next + 20.],
                [0., 20.],
                [26., line],
                [next, 20.],
                [next + 20., 10.]
            ],
            "{white_space} {spaces:?}"
        );
    }
    // The white space of each run counts, and that of the paragraph around it does not.
    for (around, second, height) in [
        ("", "word", 0.),
        ("", "word white-space=\"pre\"", 16.),
        (" white-space=\"pre\"", "word white-space=\"normal\"", 0.),
        ("", "\"w\"", 16.),
    ] {
        let first = "word white-space=\"normal\"";
        let text =
            format!("        text{around}:\n          text {first}\n          text {second}\n");
        assert_eq!(boxes_with(" ", &page(&text))[2], [26., height], "{text}");
    }
    let row = "        view display=\"flex\" align-items=\"baseline\":
          view width=20 height=10
          text word padding-top=5\n";
    assert_eq!(
        boxes_with(" ", row),
        [[0., 10.], [0., 10.], [0., 10.], [5., 5.], [10., 10.]]
    );
}

/// Padding or a border at the left or right of a run keeps its line, though it has no words (CSS 2.2
/// §9.4.2). Chromium and Firefox give these heights of the text and tops of the next.
#[test]
fn a_run_with_room_beside_it_has_a_line_without_words() {
    let paragraph = |none: &str, runs: &[&str]| {
        let runs = runs.iter().map(|run| format!("          text {run}\n"));
        let page = format!(
            "        text \"a\" font-size=10 margin-bottom=6
        text font-size=10 margin-top=2 margin-bottom=10:\n{}\
        \x20       text \"b\" font-size=10 margin-top=4\n",
            runs.collect::<String>()
        );
        let rows = boxes_with(none, &page);
        [rows[2][1], rows[rows.len() - 2][0]]
    };
    for (runs, room) in [
        (&["word padding-left=5"][..], [10., 36.]),
        (&["word padding-right=5"], [10., 36.]),
        (
            &["word border-left-width=1 border-left-style=\"solid\""],
            [10., 36.],
        ),
        (&["word padding-left=5 font-size=20"], [20., 46.]),
        (&["word", "word padding-left=5"], [10., 36.]),
        (&["word"], [0., 20.]),
        (&["word padding-left=0 padding-right=0"], [0., 20.]),
        (&["word padding-top=5"], [0., 20.]),
        (&["word border-left-width=1"], [0., 20.]),
        (&["word padding-left=5 display=\"none\""], [0., 20.]),
        // The padding comes and goes.
        (
            &["\"\" padding-left=(word == \"word\" ? 0 : 5)"],
            [10., 36.],
        ),
        (&["\"\" padding-left=(word == \"word\" ? 5 : 0)"], [0., 20.]),
    ] {
        assert_eq!(paragraph("", runs), room, "{runs:?}");
        assert_eq!(paragraph(" ", runs), room, "spaces, {runs:?}");
    }
}
