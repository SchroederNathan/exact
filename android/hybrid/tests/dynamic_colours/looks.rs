//! The words after a grouped list's style, and a section's prominent heading, on Android.
use super::wire::Mirror;
use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

const DAYS: &str = r#"component App:
  view:
    list listStyle="STYLE" width=390 height=844 testId="list":
      section:
        header testId="heading":
          LABEL "Today"
        row testId="today":
          text "One"
      section:
        header:
          text "Yesterday"
        row testId="yesterday":
          text "Two"
      section:
        row testId="monday":
          text "Three"
"#;

/// The top and height of each row, and the height of the first heading.
fn days(style: &str, label: &str) -> ([[f32; 2]; 3], f32) {
    let source = DAYS.replace("STYLE", style).replace("LABEL", label);
    let plan = contract::compile(&source).unwrap().encode();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let mut session =
        Session::boot(&plan, 1, viewport, SafeAreaInsets::default(), FixedMeasure).unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let frame = |id| mirror.absolute(mirror.by_test_id(id).unwrap());
    let row = |id| {
        let [_, top, _, height] = frame(id);
        [top, height]
    };
    (
        [row("today"), row("yesterday"), row("monday")],
        frame("heading")[3],
    )
}

#[test]
fn a_grouped_list_draws_compact_sections_and_a_prominent_heading() {
    let gaps = |rows: [[f32; 2]; 3]| [0, 1].map(|at| rows[at + 1][0] - rows[at][0] - rows[at][1]);
    let (ordinary, heading) = days("inset-grouped", "text");
    let (compact, _) = days("inset-grouped compact", "text");
    assert_eq!(compact[0], ordinary[0], "the first row moved");
    let saved: Vec<_> = (gaps(ordinary).iter().zip(gaps(compact)))
        .map(|(ordinary, compact)| ordinary - compact)
        .collect();
    // Before a heading, and between two cards with no label.
    for (saved, expected) in saved.iter().zip([11.33, 23.]) {
        assert!((saved - expected).abs() < 0.05, "{saved}, not {expected}");
    }
    let (_, prominent) = days("inset-grouped", "strong");
    assert!(prominent > heading, "{prominent} beside {heading}");
}

#[test]
fn a_number_before_the_title_keeps_its_width_and_the_row_stays_on_one_line() {
    let source = r##"component App:
  view:
    list listStyle="inset-grouped" width=390 height=844:
      section:
        row testId="row":
          text "1" flex="0 0 24px" testId="number"
          text "Waltz" flex=1 color="-exact-label" testId="title"
          text "3:40" testId="value"
"##;
    let plan = contract::compile(source).unwrap().encode();
    let mut session = Session::boot(
        &plan,
        1,
        Viewport {
            width: 390.,
            height: 844.,
            font: 16.,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let node = |id| mirror.by_test_id(id).unwrap();
    let [row, number, title, value] =
        ["row", "number", "title", "value"].map(|id| mirror.absolute(node(id)));
    assert_eq!([title[1], value[1]], [number[1]; 2], "not on one line");
    assert_eq!(number[2], 24.);
    assert!(title[0] > number[0] + 24. && title[0] < number[0] + 48.);
    // The title takes the free width, so the value stands at the row's end.
    assert!(value[0] > title[0] + title[2] && value[0] + value[2] > row[0] + row[2] - 24.);
    let ink = |id| mirror.nodes[&node(id)].text_color;
    assert!(ink("title") == ink("number") && ink("title") != ink("value"));
}
