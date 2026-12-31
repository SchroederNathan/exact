//! A `role="menu"` popover on the web and Android: beside its opener, with items that look like
//! items and a mark on the checked ones, under every row that the app writes. The other hosts
//! present a menu of their own.

use super::button_role::each_target;
use crate::exact_runner::{DataError, DataSource, Kernel, Runner, Value};
use exact_core_plan::BindingKey as _;

const WEB: &str = r#"position-area="block-end span-inline-end" position-try-fallbacks="flip-block, flip-inline, flip-block flip-inline""#;
const ANDROID: &str = r#"position-area="block-end span-inline-end""#;
const MENU: &str = r#"width="max-content" max-width="100%" padding="4px" border="1px solid -exact-separator" border-radius="12px""#;
const ITEM: &str =
    r#"appearance="none" padding="10px 12px" border-radius="8px" text-align="start" class=Touched"#;

fn app(menu: &str, items: &str) -> String {
    format!(
        r#"style Touched:
  :hover:
    background-color="rgba(128, 128, 128, 0.18)"
  :active:
    background-color="rgba(128, 128, 128, 0.3)"
style Card:
  background-color="white"
  padding=6
component App:
  state by = "name"
  state x = 0
  action sort:
    by = "date"
  view:
    column:
      button "Sort" popovertarget="sort"
      column {menu} id="sort" popover="auto" role="menu":
{items}
      text by
"#
    )
}

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

/// Whether both sources make one page for a host: the same nodes, with the same rows in each state.
fn same(host: &str, bare: &str, written: &str) {
    let page = |source: &str| {
        let mut built = each_target(source).into_iter();
        let (_, plan) = built.find(|(name, _)| *name == host).unwrap();
        let plan = plan.unwrap_or_else(|e| panic!("{host}: {e}\n{source}"));
        let mut rows: Vec<_> = plan.bindings.iter().map(|b| (b.kind, b.id)).collect();
        rows.sort();
        let kernel = Kernel::with_monospace();
        let runner = Runner::boot(plan, NoData, kernel, Default::default(), "/").unwrap();
        let kernel = runner.kernel();
        let (mut nodes, mut next) = (Vec::new(), kernel.roots());
        while let Some(id) = next.pop() {
            let n = kernel.node(id).unwrap();
            next.extend(n.children());
            // Which rows the author wrote is the one difference.
            let style = format!("{:?}", n.style);
            let (head, tail) = style.split_once("written: ").unwrap();
            let tail = tail.split_once("relative: ").unwrap().1;
            nodes.push(format!("{:?} {:?} {head}{tail}", n.node_type, n.props));
        }
        (rows, nodes)
    };
    let (bare, written) = (page(bare), page(written));
    assert_eq!(bare.1.len(), written.1.len(), "{host}");
    for (bare, written) in bare.1.iter().zip(&written.1) {
        let mut both = bare.chars().zip(written.chars());
        let at = both.position(|(a, b)| a != b).unwrap_or(0);
        let part = |s: &str| {
            s.chars()
                .skip(at.max(80) - 80)
                .take(200)
                .collect::<String>()
        };
        assert_eq!(part(bare), part(written), "{host}");
    }
    assert_eq!(bare.0, written.0, "{host}");
}

#[test]
fn a_bare_menu_is_placed_and_drawn_where_the_page_draws_it() {
    let bare = app(
        "",
        r#"        button "Date" press=sort
        column role="group" aria-label="More":
          for word in ["a", "b"] key=word:
            button word press=sort"#,
    );
    for (host, place) in [("web", WEB), ("android", ANDROID)] {
        let items = format!(
            r#"        button "Date" {ITEM} press=sort
        column role="group" aria-label="More":
          for word in ["a", "b"] key=word:
            button word {ITEM} press=sort"#
        );
        same(host, &bare, &app(&format!("{place} {MENU}"), &items));
    }
    for (host, plan) in each_target(&bare) {
        let area = exact_kernel_style::StyleId::PositionArea;
        let placed = plan.unwrap().bindings.iter().any(|b| b.is_style(area));
        assert_eq!(placed, matches!(host, "web" | "android"), "{host}");
    }
}

#[test]
fn a_checked_item_has_a_mark() {
    let item =
        r#"        button "Date" role="menuitemradio" aria-checked=(by == "date") press=sort"#;
    for (host, place) in [("web", WEB), ("android", ANDROID)] {
        let written = format!(
            r#"        button display="flex" align-items="center" gap="8px" {ITEM} role="menuitemradio" aria-checked=(by == "date") press=sort:
          text "✓" aria-hidden=true opacity=(by == "date" ? 1 : 0)
          text "Date""#
        );
        same(
            host,
            &app("", item),
            &app(&format!("{place} {MENU}"), &written),
        );
    }
}

#[test]
fn symbols_stand_before_the_words_of_an_item() {
    let words = [r#"text "Name""#, r#"text "A to Z""#];
    let bare = format!(
        r#"        button press=sort:
          image "symbol:add"
          {}
          {}
        button press=sort:
          image "symbol:add"
          {}"#,
        words[0], words[1], words[0]
    );
    let line = format!(r#"display="flex" align-items="center" gap="8px" {ITEM}"#);
    for (host, place) in [("web", WEB), ("android", ANDROID)] {
        let written = format!(
            r#"        button {line} press=sort:
          image "symbol:add"
          column:
            {}
            {}
        button {line} press=sort:
          image "symbol:add"
          {}"#,
            words[0], words[1], words[0]
        );
        same(
            host,
            &app("", &bare),
            &app(&format!("{place} {MENU}"), &written),
        );
    }
}

#[test]
fn what_the_app_writes_stays() {
    // An item with a look of its own, and the parts of a panel that is no menu.
    let own = r#"        button "Date" height=30 press=sort
        button "Date" class=Card role="menuitemradio" aria-checked=(by == "date") press=sort"#;
    for (host, place) in [("web", WEB), ("android", ANDROID)] {
        same(
            host,
            &app("class=Card", own),
            &app(&format!("{place} class=Card"), own),
        );
        let high = r#"position-area="top""#;
        same(host, &app(high, own), &app(&format!("{MENU} {high}"), own));
        // A menu at a point of the window.
        let menu = r#"position="fixed" left=x top=x"#;
        if host == "web" {
            same(host, &app(menu, own), &app(&format!("{MENU} {menu}"), own));
        }
    }
    let panel = app("", own).replace(r#" role="menu""#, "");
    for (host, plan) in each_target(&panel) {
        let area = exact_kernel_style::StyleId::PositionArea;
        if let Ok(plan) = plan {
            assert!(!plan.bindings.iter().any(|b| b.is_style(area)), "{host}");
        }
    }
}
