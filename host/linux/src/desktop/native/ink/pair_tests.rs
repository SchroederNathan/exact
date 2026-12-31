//! Windows with signed updates, live activities or a drawing keep the range of a comment on its
//! characters while a person types in front of it, and still do their own work.
use crate::desktop::layers::tests::Hand;
use gtk4::{glib, pango, prelude::*, TextView, Widget};
use std::time::Duration;

pub(in crate::desktop) const STYLE: &str =
    "decoration comment color=\"#15803d\" font-style=\"italic\"\n";
pub(in crate::desktop) const STATE: &str = r#"  state draft = "// note"
  derive start = draft.indexOf("//")
  action edit(next: string):
    draft = next
"#;
pub(in crate::desktop) const FIELD: &str = r#"textarea value=draft input=edit decorations=TextDecorations(value=draft, spans=[TextDecorationSpan(name="comment", start=start, end=draft.length)]) width=240 height=80 aria-label="Source"
"#;

fn area(widget: &Widget) -> Option<TextView> {
    if let Some(area) = widget.downcast_ref::<TextView>() {
        return Some(area.clone());
    }
    std::iter::successors(widget.first_child(), |w| w.next_sibling()).find_map(|w| area(&w))
}

/// The text of the field, and the part of it that is green and italic.
fn comment(window: &gtk4::Window) -> Option<(String, String)> {
    let buffer = area(window.upcast_ref())?.buffer();
    let green = gtk4::gdk::RGBA::parse("#15803d").unwrap();
    let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
    let inked = text.chars().enumerate().filter(|(at, _)| {
        let tags = buffer.iter_at_offset(*at as i32).tags();
        let mut inks = tags.iter();
        inks.any(|t| t.foreground_rgba() == Some(green) && t.style() == pango::Style::Italic)
    });
    let inked = inked.map(|(_, c)| c).collect();
    Some((text.into(), inked))
}

pub(in crate::desktop) async fn paints(hand: &Hand, before: &str) {
    let wanted = Some((format!("{before}// note"), "// note".into()));
    for _ in 0..250 {
        if comment(&hand.0) == wanted {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("the window shows {:?}, not {wanted:?}", comment(&hand.0));
}

/// Type `text` in front of the comment and of what is `before` it.
pub(in crate::desktop) async fn types(hand: &Hand, text: &str, before: &str) {
    paints(hand, before).await;
    let field = area(hand.0.upcast_ref()).unwrap();
    hand.click_in("1", field.upcast_ref(), 0.5).await;
    hand.key("ctrl+Home").await;
    hand.run(&["type", text]).await;
    paints(hand, &format!("{text}{before}")).await;
}

#[cfg(all(
    feature = "activity-trial",
    feature = "signed-live",
    feature = "signed-network"
))]
mod windows {
    use super::*;
    use crate::desktop::{
        activity,
        layers::tests::alone,
        updates::tests::{app, handoff, renew, updated_bytes},
    };
    use exact_linux_api::Provider;
    use std::{future::Future, rc::Rc};

    fn opens(
        name: &str,
        hand: impl Future<Output = ()> + 'static,
        run: impl FnOnce() -> Result<(), String>,
    ) {
        alone(
            &format!("native::ink::pair_tests::windows::{name}"),
            hand,
            |_| run(),
        );
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_an_app_updated_at_its_next_launch_paints_ranges() {
        let release = |text: &str| {
            let view = format!("    column:\n      text \"{text}\"\n      {FIELD}");
            updated_bytes(&format!("{STYLE}component App:\n{STATE}  view:\n{view}"))
        };
        let (f, install) = app(Provider::Plain, release("Morning"));
        // The windows write in the folder of the installation, also after the last step.
        let (next, files) = (install.clone(), Rc::new(f));
        let f = files.clone();
        let hand = async move {
            let hand = Hand::opened("Morning").await;
            types(&hand, "ab ", "").await;
            renew(&f, &next, &release("Evening"));
            paints(&hand, "ab ").await;
            hand.0.close();
            let hand = Hand::opened("Evening").await;
            types(&hand, "ab ", "").await;
            hand.0.close();
        };
        let _files = files;
        opens(
            "seeded_an_app_updated_at_its_next_launch_paints_ranges",
            hand,
            || {
                install.clone().run()?;
                install.run()
            },
        );
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_an_app_updated_while_it_runs_keeps_its_ranges() {
        let place = "      button \"Increment\"";
        let source = handoff::SOURCE
            .replacen("component App:\n", &format!("{STYLE}component App:\n"), 1)
            .replacen("  view:\n", &format!("{STATE}  view:\n"), 1)
            .replacen(place, &format!("      {FIELD}{place}"), 1);
        let slots = [handoff::SLOTS, &[("draft", "board.draft.v1")]].concat();
        let release = handoff::package(&source, &slots).unwrap();
        let update = handoff::package(&source.replace("Morning", "Evening"), &slots).unwrap();
        let (f, install) = app(Provider::Live, release);
        // The windows write in the folder of the installation, also after the last step.
        let (next, files) = (install.clone(), Rc::new(f));
        let f = files.clone();
        let hand = async move {
            let hand = Hand::opened("Morning").await;
            types(&hand, "ab ", "").await;
            handoff::publish(&f, &next, 2, &update);
            // A release is taken only once the one before it has run for 30 seconds.
            glib::timeout_future(Duration::from_secs(31)).await;
            hand.click("1", "Check").await;
            hand.click("1", "Update now").await;
            hand.shows("Evening").await;
            // The window takes no input until it has drawn the update.
            hand.eventually(|window| window.is_sensitive()).await;
            types(&hand, "c ", "ab ").await;
            hand.0.close();
        };
        let _files = files;
        opens(
            "seeded_an_app_updated_while_it_runs_keeps_its_ranges",
            hand,
            || install.run(),
        );
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn seeded_an_app_with_live_activities_paints_ranges() {
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/trials/gtk/departure");
        let root = tempfile::tempdir().unwrap();
        for file in ["app.json", "activities.contract"] {
            std::fs::copy(format!("{from}/{file}"), root.path().join(file)).unwrap();
        }
        let owner = std::fs::read_to_string(format!("{from}/app.contract")).unwrap();
        let column = "    column gap=12 padding=24:\n";
        let owner = owner
            .replacen("component App:\n", &format!("{STYLE}component App:\n"), 1)
            .replacen("  view:\n", &format!("{STATE}  view:\n"), 1)
            .replacen(column, &format!("{column}      {FIELD}"), 1);
        std::fs::write(root.path().join("app.contract"), owner).unwrap();
        let hand = async {
            let hand = Hand::opened("Follow train").await;
            types(&hand, "ab ", "").await;
            hand.click("1", "Follow train").await;
            hand.shows("Tracking confirmed").await;
            paints(&hand, "ab ").await;
            hand.0.close();
        };
        opens(
            "seeded_an_app_with_live_activities_paints_ranges",
            hand,
            || activity::run(root.path()),
        );
    }
}
