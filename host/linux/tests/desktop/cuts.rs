//! `truncationchange` from the worker, with the answer that the layout has.
use super::sizes::Page;
use super::*;

/// The example of the styles guide.
const GUIDE: &str = r#"component App:
  state meaning = "The hard tissue that supports the body, protects its organs and lets the muscles move it."
  state cut = false
  state open = false
  action check(truncated: bool):
    cut = truncated
  action toggle:
    open = !open
  view:
    column gap=8 padding=16:
      if open:
        text meaning
        button "Show less" press=toggle
      else:
        text meaning line-clamp=2 truncationchange=check
        if cut:
          button "Show full meaning" press=toggle
"#;

/// An app of 200 by 400 whose texts are measured as GTK draws them.
fn host(source: &str) -> Host {
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    api::describe(root.path(), &plan, false).unwrap();
    let links = api::window_links(&plan);
    let font = text::Font {
        row: 24.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    };
    let measure = Box::new(font.measurer());
    Host::boot_measured(plan, "/", (), (), (200, 400), links, measure).unwrap()
}

fn page(states: &str, body: &str) -> Page {
    let source = format!(
        r#"component App:
  state log = ""
  state tick = 0
{states}
  action cut(name: string, truncated: bool):
    log = `${{log}} ${{name}}${{truncated ? "+" : "-"}}`
  action beat:
    tick = tick + 1
  view:
    column width="100%" height="100%":
      text log testId="log"
      button "Beat" press=beat
      text `Tick ${{tick}}`
      {body}
"#
    );
    Page::show(host(&source))
}

#[test]
fn seeded_the_guide_offers_the_full_text_only_while_it_is_cut() {
    let mut page = Page::show(host(GUIDE));
    for (width, more) in [(200, true), (600, false), (200, true)] {
        page.host.resize((width, 400)).unwrap();
        page.draw();
        assert_eq!(page.shows("Show full meaning"), more, "{width}");
    }
    page.press("Show full meaning");
    assert!(page.shows("Show less") && !page.shows("Show full meaning"));
    page.press("Show less");
    assert!(page.shows("Show full meaning"));
}

/// The box keeps its size, so only the answer tells one state from the next.
#[test]
fn seeded_a_text_reports_once_and_after_each_change_of_the_answer() {
    let mut page = page(
        "  state words = \"One\"\n  action more:\n    words = \"One two three four five six seven eight nine\"\n  action fewer:\n    words = \"Two\"",
        r#"button "More" press=more
      button "Fewer" press=fewer
      text words width=100 height=48 flex-shrink=0 line-clamp=2 truncationchange=cut("t")"#,
    );
    assert_eq!(page.log(), " t-");
    page.press("Beat");
    page.host.resize((210, 400)).unwrap();
    page.draw();
    assert_eq!(page.log(), " t-");
    page.press("More");
    page.press("Beat");
    assert_eq!(page.log(), " t- t+");
    page.press("Fewer");
    assert_eq!(page.log(), " t- t+ t-");
}

#[test]
fn seeded_a_larger_text_size_cuts_a_line() {
    let line = r#"text "Pacific Highway" width=140 white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=cut("line")
      text "Pacific Highway" width=140 white-space="nowrap" truncationchange=cut("open")"#;
    let mut page = page("", line);
    assert_eq!(page.log(), " line- open-");
    page.host.resize_scaled((200, 400), 2.).unwrap();
    page.draw();
    assert_eq!(page.log(), " line- open- line+");
    page.host.resize_scaled((200, 400), 1.).unwrap();
    page.draw();
    assert_eq!(page.log(), " line- open- line+ line-");
}

/// An action can change the limit of its own text, which gives the text another answer.
#[test]
fn seeded_a_text_that_is_not_displayed_or_gets_more_lines_is_not_cut() {
    const WORDS: &str = "One two three four five six seven eight nine";
    let hides = "  state shown = true\n  action hide:\n    shown = false";
    let hidden = format!(
        r#"button "Hide" press=hide
      column display=(shown ? "flex" : "none"):
        text "{WORDS}" width=100 line-clamp=1 truncationchange=cut("t")"#
    );
    let mut hidden = page(hides, &hidden);
    hidden.press("Hide");
    assert_eq!(hidden.log(), " t+ t-");
    let grows = "  state open = false\n  action grow(truncated: bool):\n    log = `${log} ${truncated}`\n    open = open || truncated";
    let grown = format!(
        r#"text "{WORDS}" width=100 flex-shrink=0 line-clamp=(open ? 9 : 1) truncationchange=grow"#
    );
    assert_eq!(page(grows, &grown).log(), " true false");
}

/// A row reports when it mounts, also when it takes the place of another row, and nothing after it
/// has gone.
#[test]
fn seeded_each_row_of_a_virtualized_list_reports_for_itself() {
    use exact_engine_api::ScrollPosition;
    let mut page = page(
        "",
        r#"list id="rows" virtualized=true estimated-item-height=20 height=60 flex-shrink=0:
        for n in range(200) key=n:
          row height=20 flex-shrink=0:
            text (n % 2 == 0 ? "One two three four five six" : "One") width=60 white-space="nowrap" overflow="hidden" text-overflow="ellipsis" truncationchange=cut(`${n}`)"#,
    );
    let told =
        |page: &Page| -> Vec<String> { page.log().split_whitespace().map(str::to_owned).collect() };
    let answer = |n: usize| format!("{n}{}", if n % 2 == 0 { "+" } else { "-" });
    let first = told(&page);
    assert!(first.len() >= 3 && first.len() < 100, "{first:?}");
    assert_eq!(first, (0..first.len()).map(answer).collect::<Vec<_>>());
    let list = page.host.find("rows").unwrap();
    let position = ScrollPosition {
        offset: 2001.,
        maximum: 3940.,
    };
    page.host.report_scroll(list, position).unwrap();
    page.draw();
    let after = told(&page).split_off(first.len());
    for n in [100, 101, 102] {
        let count = after.iter().filter(|&row| *row == answer(n)).count();
        assert_eq!(count, 1, "{n}: {after:?}");
    }
    let rows = after.iter().map(|row| &row[..row.len() - 1]);
    assert!(rows.clone().all(|n| n.parse::<usize>().unwrap() > 50));
    let settled = page.log();
    page.press("Beat");
    assert_eq!(page.log(), settled);
}

/// The first answer arrives before any input, once a frame shows the text.
#[test]
fn seeded_worker_reports_a_cut_text_and_a_window_resize() {
    let mut actions: Vec<_> = (1..=2).map(Action::Presented).collect();
    actions.push(Action::Size(600, 400));
    actions.extend((3..=4).map(Action::Presented));
    actions.push(Action::End);
    let more = |frame: &Frame| (frame.controls.iter()).any(|c| c.title == "Show full meaning");
    let mut shown: Vec<_> = replies(host(GUIDE), actions).iter().map(more).collect();
    shown.dedup();
    assert_eq!(shown, [false, true, false]);
}

/// The guide's page, 200 px and 600 px wide in a real window, which is never as narrow as 200 px.
#[cfg(feature = "commands")]
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_window_offers_the_full_text_only_while_it_is_cut() {
    use crate::desktop::layers::tests::{in_window, labelled, Hand};
    let source = GUIDE.replace("padding=16", "padding=16 width=\"50%\"");
    assert_ne!(source, GUIDE);
    in_window(
        "worker::tests::cuts::seeded_window_offers_the_full_text_only_while_it_is_cut",
        contract::compile(&source).unwrap(),
        async {
            let hand = loop {
                glib::timeout_future(Duration::from_millis(20)).await;
                let window = Window::list_toplevels().pop().and_downcast::<Window>();
                if let Some(window) = window.filter(|window| window.width() > 0) {
                    break Hand(window);
                }
            };
            for (width, more) in [(400, true), (1200, false), (400, true)] {
                hand.0.set_default_size(width, 400);
                let deadline = Instant::now() + Duration::from_secs(20);
                loop {
                    let offer = labelled(hand.0.upcast_ref(), "Show full meaning");
                    let now = hand.0.width();
                    if now == width && offer.is_some() == more {
                        break;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "{width} ({now}): expected {more}"
                    );
                    glib::timeout_future(Duration::from_millis(50)).await;
                }
            }
            hand.0.close();
        },
    );
}
