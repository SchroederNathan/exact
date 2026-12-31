use super::*;
use layers::tests::{in_app, Hand};
use std::time::Duration;

fn shown(name: &str, source: &str, hand: impl std::future::Future<Output = ()> + 'static) {
    let plan = contract::compile(source).unwrap();
    in_app(name, plan, hand, |app, plan| {
        start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
    });
}

/// Press each key in turn. Each gives the focus to the control beside it.
async fn press(hand: &Hand, steps: &[(&str, &str)]) {
    for &(key, name) in steps {
        hand.key(key).await;
        hand.focused(name).await;
    }
}

/// Go from the first control around the window, and back.
async fn around(hand: &Hand, stops: &[&str]) {
    let forward = stops[1..].iter().chain(&stops[..1]);
    press(
        hand,
        &forward.map(|name| ("Tab", *name)).collect::<Vec<_>>(),
    )
    .await;
    let back = stops.iter().rev();
    press(
        hand,
        &back.map(|name| ("shift+Tab", *name)).collect::<Vec<_>>(),
    )
    .await;
}

async fn unfocused(hand: &Hand) {
    hand.eventually(|window| GtkWindowExt::focus(window).is_none())
        .await;
    // GTK could still give the focus away when it draws.
    glib::timeout_future(Duration::from_millis(200)).await;
    assert!(GtkWindowExt::focus(&hand.0).is_none());
}

/// The columns have no widget of their own, so GTK sees their buttons side by side. "Left 2" is
/// hidden from screen readers only.
const COLUMNS: &str = r#"component App:
  action ask:
    showModal("card")
  view:
    column gap=4:
      row gap=8:
        column width=140:
          button "Left 1"
          button "Left 2" aria-hidden=true
          row role="toolbar" aria-label="Format":
            button "Bold"
            button "Italic"
          button "Left 3"
        column width=140:
          button "Right 1"
          button "Right 2" press=ask
      row gap=8:
        column order=2:
          button "Shown last"
        column order=1:
          button "Shown first"
      dialog id="card" aria-label="Card" width=300:
        row gap=8:
          column width=120:
            button "One"
            button "Two"
          column width=120:
            button "Three"
            button "Four" commandfor="card" command="close"
"#;

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_finishes_a_column_before_the_next_on_gtk() {
    let name = "places::tests::tab_finishes_a_column_before_the_next_on_gtk";
    shown(name, COLUMNS, async {
        let hand = Hand::opened("Left 1").await;
        hand.click("1", "Left 1").await;
        hand.focused("Left 1").await;
        let stops = [
            "Left 1",
            "Left 2",
            "Bold",
            "Left 3",
            "Right 1",
            "Right 2",
            "Shown last",
            "Shown first",
        ];
        around(&hand, &stops).await;
        hand.click("1", "Right 2").await;
        hand.focused("One").await;
        around(&hand, &["One", "Two", "Three", "Four", "Back"]).await;
        hand.click("1", "Four").await;
        hand.focused("Right 2").await;
        press(&hand, &[("Tab", "Shown last")]).await;
        hand.0.close();
    });
}

/// The title bar comes between the end of the page and its start.
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn tab_goes_through_the_title_bar_on_gtk() {
    let source = r#"routes nav:
  home "/" Home:
    note "/note" Note

component App:
  view:
    column:
      outlet

component Home:
  action enter:
    nav = push(nav, "/note")
  view:
    column:
      button "Enter" press=enter

component Note:
  view:
    row gap=8:
      column width=140:
        button "Left 1"
        button "Left 2"
      column width=140:
        button "Right 1"
"#;
    let name = "places::tests::tab_goes_through_the_title_bar_on_gtk";
    shown(name, source, async {
        let hand = Hand::opened("Enter").await;
        hand.click("1", "Enter").await;
        hand.shows("Back").await;
        hand.click("1", "Left 1").await;
        hand.focused("Left 1").await;
        around(&hand, &["Left 1", "Left 2", "Right 1", "Back"]).await;
        hand.0.close();
    });
}

/// Buttons that hide themselves: at once, with their box after a transition, and in a toolbar.
const HIDING: &str = r#"component App:
  state off = ""
  state presses = 0
  action hide(name: string):
    off = name
    presses = presses + 1
  view:
    column gap=4:
      button "First"
      row gap=8:
        column width=140:
          button "At once" visibility=(off == "once" ? "hidden" : "visible") press=hide("once")
          column visibility=(off == "slowly" ? "hidden" : "visible") transition="visibility 200ms":
            button "Slowly" press=hide("slowly")
          button "After"
        column width=140:
          button "Beside 1"
          button "Beside 2"
          button "Beside 3"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic" visibility=(off == "tool" ? "hidden" : "visible") press=hide("tool")
        button "Code"
      text `${presses} presses`
"#;

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_control_that_hides_leaves_its_place_to_tab_on_gtk() {
    let name = "places::tests::seeded_a_control_that_hides_leaves_its_place_to_tab_on_gtk";
    shown(name, HIDING, async {
        let hand = Hand::opened("First").await;
        let steps = [
            ("At once", "Tab", "Slowly"),
            ("Slowly", "Tab", "After"),
            ("At once", "shift+Tab", "First"),
            ("Slowly", "shift+Tab", "At once"),
        ];
        for (at, (gone, key, next)) in steps.into_iter().enumerate() {
            hand.click("1", "First").await;
            hand.focused("First").await;
            hand.click("1", gone).await;
            hand.shows(&format!("{} presses", at + 1)).await;
            unfocused(&hand).await;
            // Nothing hears a key that would press the button again.
            hand.key("space").await;
            hand.key(key).await;
            hand.focused(next).await;
            hand.shows(&format!("{} presses", at + 1)).await;
        }
        // In a toolbar the neighbour takes the focus.
        hand.click("1", "Italic").await;
        hand.focused("Code").await;
        press(&hand, &[("Left", "Bold"), ("shift+Tab", "Beside 3")]).await;
        hand.0.close();
    });
}

/// The window has the pinned button outside the box that it is written in.
const PINNED: &str = r#"component App:
  state gone = false
  action drop:
    gone = true
  view:
    column gap=4:
      button "First"
      column tabindex=0 role="group" aria-label="Card" padding=4 gap=4 background-color="gray":
        if !gone:
          button "Pinned" position="fixed" left=200 top=100 width=80 press=drop
        button "Inside"
      button "Last"
"#;

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pinned_control_leaves_its_place_in_the_tree_to_tab_on_gtk() {
    let name = "places::tests::seeded_a_pinned_control_leaves_its_place_in_the_tree_to_tab_on_gtk";
    shown(name, PINNED, async {
        let hand = Hand::opened("Pinned").await;
        hand.click("1", "Pinned").await;
        unfocused(&hand).await;
        press(&hand, &[("Tab", "Inside")]).await;
        hand.0.close();
    });
}

/// Two scrollers with too much text and a button that goes, above the text or below it.
const EMPTIED: &str = r#"component App:
  state gone = false
  action drop:
    gone = true
  action back:
    gone = false
  view:
    column gap=4:
      button "Before" press=back
      scroll height=60 width=200:
        column:
          if !gone:
            button "Above" press=drop
          box height=100
          text "One"
      button "Between" press=back
      scroll height=60 width=200:
        column:
          text "Two"
          box height=100
          if !gone:
            button "Below" press=drop
      button "After"
"#;

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_scroller_that_lost_its_last_control_is_the_next_stop_on_gtk() {
    let name =
        "places::tests::seeded_a_scroller_that_lost_its_last_control_is_the_next_stop_on_gtk";
    shown(name, EMPTIED, async {
        let hand = Hand::opened("Before").await;
        for (before, gone, key, next) in [
            ("Before", "Above", "Tab", "Between"),
            ("Before", "Above", "shift+Tab", "Before"),
            ("Between", "Below", "Tab", "After"),
            ("Between", "Below", "shift+Tab", "Between"),
        ] {
            hand.click("1", before).await;
            hand.shows(gone).await;
            // A scroller with a control is no stop itself.
            press(
                &hand,
                &[("Tab", gone), ("shift+Tab", before), ("Tab", gone)],
            )
            .await;
            hand.key("space").await;
            unfocused(&hand).await;
            hand.key(key).await;
            hand.eventually(|window| {
                GtkWindowExt::focus(window).is_some_and(|w| w.is::<gtk4::ScrolledWindow>())
            })
            .await;
            press(&hand, &[(key, next)]).await;
        }
        hand.0.close();
    });
}

/// Each dialog hides the button that opened it, before it closes or as it closes.
const HIDDEN_OPENER: &str = r#"component App:
  state off: string[4] = []
  state asked = ""
  action ask(name: string):
    asked = name
    showModal("card")
  action hide:
    off = off.concat([asked])
  action finish:
    off = off.concat([asked])
    close("card")
  view:
    column:
      row role="toolbar" aria-label="Format":
        button "Bold" press=ask("Bold") visibility=(off.includes("Bold") ? "hidden" : "visible")
        button "Italic" press=ask("Italic") visibility=(off.includes("Italic") ? "hidden" : "visible")
        button "Code"
      button "Alone" press=ask("Alone") visibility=(off.includes("Alone") ? "hidden" : "visible")
      button "After"
      text `${off.length} hidden`
      dialog id="card" aria-label="Hide?" width=200:
        button "Hide" press=hide
        button "Finish" press=finish
"#;

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_opener_that_hides_behind_its_dialog_passes_the_focus_on_on_gtk() {
    let name =
        "places::tests::seeded_an_opener_that_hides_behind_its_dialog_passes_the_focus_on_on_gtk";
    shown(name, HIDDEN_OPENER, async {
        let hand = Hand::opened("Bold").await;
        hand.click("1", "Italic").await;
        hand.focused("Hide").await;
        hand.key("space").await;
        hand.shows("1 hidden").await;
        press(&hand, &[("Escape", "Code"), ("Left", "Bold")]).await;
        hand.key("space").await;
        hand.focused("Hide").await;
        press(&hand, &[("Tab", "Finish"), ("space", "Code")]).await;
        // Outside a toolbar no control takes the focus, and Tab goes on from the place.
        hand.click("1", "Alone").await;
        hand.focused("Hide").await;
        hand.key("space").await;
        hand.shows("3 hidden").await;
        hand.key("Escape").await;
        unfocused(&hand).await;
        press(&hand, &[("Tab", "After")]).await;
        hand.0.close();
    });
}
