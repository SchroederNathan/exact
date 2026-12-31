//! A virtualized list that scrolls sideways in a real window (LLP 1070 H6).
use super::keyed_tests::{port_of, press};
use super::*;
use crate::desktop::layers::{
    bounds,
    tests::{in_window, labelled, Hand},
};

const PORT: i32 = 390;
const GAP: i32 = 14;

/// Card 40 holds a field. `add` puts a card in front, and `widen` changes the width of every card.
const PAGE: &str = r#"component App
  state before = 0
  state w = 100
  state heard = 0
  action add
    before = before + 1
  action widen
    w = 150
  action start
    scrollIntoView("shelf", 1500, inline="start")
  action center
    scrollIntoView("shelf", 700, inline="center")
  action end
    scrollIntoView("shelf", 1200, inline="end")
  action near
    scrollIntoView("shelf", 1201)
  action offset
    scrollIntoView("shelf", 300, inline="start", offset=-20)
  action enter
    scrollIntoView("shelf", 40, inline="center")
    focus("field")
  action moved(x: number, y: number)
    heard = x
  view
    column width=390
      row
        button "Add" press=add
        button "Widen" press=widen
        button "Start" press=start
        button "Center" press=center
      row
        button "End" press=end
        button "Near" press=near
        button "Offset" press=offset
        button "Enter" press=enter
      text `Heard ${heard}`
      list id="shelf" virtualized=true listStyle="none" display="flex" gap=14 height=(w * 1.3) estimated-item-width=w overflow-x="scroll" overflow-y="hidden" OPTIONS
        for i in range(2000 + before) key=i - before
          view width=w height="100%" scroll-snap-align="start"
            text `Card ${i - before}`
            if i - before == 40
              input value="Field" id="field" aria-label="Field" width=80
"#;

fn page(options: &str) -> exact_plan::Plan {
    contract::compile(&PAGE.replace("OPTIONS", options)).unwrap()
}

/// The numbers of the cards that have widgets, from left to right.
fn built(widget: &Widget) -> Vec<i32> {
    let own = widget.downcast_ref::<gtk4::Label>();
    let number = own.and_then(|l| l.text().strip_prefix("Card ")?.parse().ok());
    let below = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
    let mut all: Vec<_> = number
        .into_iter()
        .chain(below.flat_map(|w| built(&w)))
        .collect();
    all.sort();
    all
}

/// How far a card stands from the left edge of the strip.
fn place(hand: &Hand, port: &ScrolledWindow, card: i32) -> Option<i32> {
    let label = labelled(port.upcast_ref(), &format!("Card {card}"))?;
    Some(bounds(&label, &hand.0)?[0] - bounds(port.upcast_ref(), &hand.0)?[0])
}

/// Wait until a card rests at a place, with cards of this width all over the strip and few others.
async fn rests(hand: &Hand, port: &ScrolledWindow, card: i32, at: i32, width: i32) {
    let stride = width + GAP;
    let covered = || {
        let cards = built(port.upcast_ref());
        let first = card - (at + GAP).div_euclid(stride);
        let last = (card + (PORT - 1 - at).div_euclid(stride)).min(1999);
        cards.len() < 20
            && (first..=last).all(|n| {
                cards.contains(&n) && place(hand, port, n) == Some(at + (n - card) * stride)
            })
    };
    let mut still = 0;
    for _ in 0..150 {
        glib::timeout_future(std::time::Duration::from_millis(20)).await;
        still = if covered() { still + 1 } else { 0 };
        if still == 5 {
            return;
        }
    }
    panic!(
        "card {card} is at {:?}, not {at}, among {:?}",
        place(hand, port, card),
        built(port.upcast_ref())
    );
}

async fn use_a_strip(hears: bool) {
    let hand = Hand::opened("Card 0").await;
    let port = port_of(&hand, "Card 0");
    let axis = port.hadjustment();
    let press = |text: &str| press(&hand, text);
    rests(&hand, &port, 0, 0, 100).await;
    assert_eq!(port.height(), 130);
    assert_eq!(axis.upper(), 2000. * 114. - 14., "no gap after the last");
    // A jump of the scroll bar, small steps on, and both ends.
    axis.set_value(100_000.);
    // The cards that are built stay in view until the next ones arrive.
    let layer = labelled(port.upcast_ref(), "Card 0").unwrap();
    let layer = layer.ancestor(Layer::static_type()).unwrap();
    let rows = layer.downcast::<Layer>().unwrap().imp().rows.clone();
    let (start, end) = rows.bounds.get().unwrap().bounds;
    let shown = rows.visible(&axis, true);
    assert!(f64::from(start) <= shown && shown + f64::from(PORT) <= f64::from(end));
    rests(&hand, &port, 877, -22, 100).await;
    for step in 1..=12 {
        axis.set_value(100_000. + f64::from(step) * 40.);
        glib::timeout_future(std::time::Duration::from_millis(5)).await;
    }
    rests(&hand, &port, 881, -46, 100).await;
    if hears {
        hand.shows("Heard 100480").await;
    }
    axis.set_value(axis.upper());
    rests(&hand, &port, 1999, PORT - 100, 100).await;
    axis.set_value(0.);
    rests(&hand, &port, 0, 0, 100).await;
    press("Start");
    rests(&hand, &port, 1500, 0, 100).await;
    press("Center");
    rests(&hand, &port, 700, (PORT - 100) / 2, 100).await;
    press("End");
    rests(&hand, &port, 1200, PORT - 100, 100).await;
    press("Near");
    rests(&hand, &port, 1201, PORT - 100, 100).await;
    press("Offset");
    rests(&hand, &port, 300, 20, 100).await;
    // The field keeps the focus and its place while cards arrive in front and all get wider.
    press("Enter");
    rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    hand.focused("Field").await;
    let field = gtk4::prelude::GtkWindowExt::focus(&hand.0).unwrap();
    let before = axis.value();
    for n in 1..=3 {
        press("Add");
        hand.eventually(|_| axis.value() == before + f64::from(n * 114))
            .await;
        rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
    }
    assert_eq!(axis.upper(), 2003. * 114. - 14.);
    assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), Some(field));
    // The first card in view keeps its place.
    press("Widen");
    let first = 40 - (145 + 99) / 114;
    rests(&hand, &port, first, 145 - (40 - first) * 114, 150).await;
    hand.focused("Field").await;
    assert_eq!(port.height(), 195);
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_builds_the_cards_near_its_port() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_builds_the_cards_near_its_port",
        page(""),
        use_a_strip(false),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_tells_a_scroll_action_how_far_it_moved() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_tells_a_scroll_action_how_far_it_moved",
        page("scroll=moved"),
        use_a_strip(true),
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_snapping_strip_stops_at_a_card_that_was_not_built() {
    in_window(
        "scroll::strip_tests::seeded_a_snapping_strip_stops_at_a_card_that_was_not_built",
        page(r#"scroll-snap-type="x mandatory""#),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, 100).await;
            for (to, card) in [(100_000., 877), (100_100., 878), (50., 0)] {
                port.hadjustment().set_value(to);
                rests(&hand, &port, card, 0, 100).await;
            }
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_pager_builds_the_pages_near_its_port() {
    let source = PAGE
        .replace("OPTIONS", r#"scroll-snap-type="x mandatory""#)
        .replace("view width=w height", r#"view width="100%" height"#);
    in_window(
        "scroll::strip_tests::seeded_a_pager_builds_the_pages_near_its_port",
        contract::compile(&source).unwrap(),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, PORT).await;
            press(&hand, "Start");
            rests(&hand, &port, 1500, 0, PORT).await;
            let axis = port.hadjustment();
            axis.set_value(axis.value() + 250.);
            rests(&hand, &port, 1501, 0, PORT).await;
            hand.0.close();
        },
    );
}

/// A wheel, a fling and `scrollBy` over full-width pages.
fn swipe_a_pager(stop: &'static str, name: &'static str) {
    let source = PAGE
        .replace("OPTIONS", r#"scroll-snap-type="x mandatory""#)
        .replace("view width=w height", r#"view width="100%" height"#)
        .replace(
            r#"scroll-snap-align="start""#,
            &format!(r#"scroll-snap-align="start" scroll-snap-stop="{stop}""#),
        )
        .replace(
            r#"scrollIntoView("shelf", 700, inline="center")"#,
            r#"scrollBy("shelf", 1200, 0)"#,
        );
    let always = stop == "always";
    in_window(name, contract::compile(&source).unwrap(), async move {
        let hand = Hand::opened("Card 0").await;
        let port = port_of(&hand, "Card 0");
        rests(&hand, &port, 0, 0, PORT).await;
        // Button 7 turns the wheel to the right, about 53 pixels each time.
        let wheel = ["click", "--repeat", "30", "--delay", "8", "7"];
        hand.over(port.upcast_ref(), 0.5, &wheel).await;
        let axis = port.hadjustment();
        if always {
            rests(&hand, &port, 1, 0, PORT).await;
        } else {
            glib::timeout_future(std::time::Duration::from_millis(600)).await;
            assert!(axis.value() >= f64::from(3 * PORT), "{}", axis.value());
        }
        if always {
            // A turn back before the pause is a swipe of its own, from the card that it leaves.
            let resting = axis.value();
            glib::timeout_future(2 * crate::snap::QUIET).await;
            let there = ["click", "--repeat", "10", "--delay", "8", "7"];
            let back = ["click", "--repeat", "12", "--delay", "8", "6"];
            hand.over(port.upcast_ref(), 0.5, &[&there[..], &back[..]].concat())
                .await;
            rests(&hand, &port, 1, 0, PORT).await;
            assert_eq!(axis.value(), resting);
        }
        // A turn that ends in momentum, which GTK runs from a speed in turns per second.
        let resting = || {
            let mut cards = built(port.upcast_ref()).into_iter();
            cards.find(|card| place(&hand, &port, *card) == Some(0))
        };
        let from = resting().unwrap();
        // The next turn starts another swipe.
        glib::timeout_future(2 * crate::snap::QUIET).await;
        hand.over(port.upcast_ref(), 0.5, &["click", "7"]).await;
        let controllers = port.observe_controllers();
        let wheels = controllers.iter::<glib::Object>().flatten();
        let wheel = wheels
            .filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok())
            .next()
            .unwrap();
        wheel.emit_by_name::<()>("decelerate", &[&100f64, &0f64]);
        let (mut last, mut still) = (f64::NAN, 0);
        while still < 15 {
            glib::timeout_future(std::time::Duration::from_millis(20)).await;
            still = if axis.value() == last { still + 1 } else { 0 };
            last = axis.value();
        }
        let page = resting().unwrap();
        if always {
            assert_eq!(page, from + 1);
        } else {
            assert!(page > from + 1, "{from} to {page}");
        }
        rests(&hand, &port, page, 0, PORT).await;
        press(&hand, "Center");
        rests(&hand, &port, page + if always { 1 } else { 3 }, 0, PORT).await;
        // A reveal goes where the app says, past the pages between.
        press(&hand, "Start");
        rests(&hand, &port, 1500, 0, PORT).await;
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_swipe_ends_at_the_first_page_that_stops_it() {
    swipe_a_pager(
        "always",
        "scroll::strip_tests::a_swipe_ends_at_the_first_page_that_stops_it",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_swipe_passes_pages_that_do_not_stop_it() {
    swipe_a_pager(
        "normal",
        "scroll::strip_tests::a_swipe_passes_pages_that_do_not_stop_it",
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_strip_keeps_the_card_that_it_names() {
    in_window(
        "scroll::strip_tests::seeded_a_strip_keeps_the_card_that_it_names",
        page("keep-mounted=[40]"),
        async {
            let hand = Hand::opened("Card 0").await;
            let port = port_of(&hand, "Card 0");
            rests(&hand, &port, 0, 0, 100).await;
            press(&hand, "Enter");
            rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
            hand.focused("Field").await;
            let field = gtk4::prelude::GtkWindowExt::focus(&hand.0);
            press(&hand, "Start");
            rests(&hand, &port, 1500, 0, 100).await;
            assert!(built(port.upcast_ref()).contains(&40));
            assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), field);

            // Until the worker supplies the new cards, the strip must still show built cards.
            let card = labelled(port.upcast_ref(), "Card 1500").unwrap();
            let layer = card.ancestor(Layer::static_type()).unwrap();
            let rows = layer.downcast::<Layer>().unwrap().imp().rows.clone();
            let axis = port.hadjustment();
            let stride = f64::from(100 + GAP);
            axis.set_value(36. * stride);
            let shown = rows.visible(&axis, true);
            assert!(
                (1480. * stride..=1500. * stride).contains(&shown),
                "{shown}"
            );
            rests(&hand, &port, 36, 0, 100).await;

            // The field now lies just beyond the right edge, inside the window.
            let field_widget = field.as_ref().unwrap();
            let [x, y, w, h] = bounds(field_widget, &hand.0).unwrap();
            let (x, y) = (x + w / 2, y + h / 2);
            assert!(x >= PORT && x < hand.0.width());
            let hit = hand
                .0
                .pick(x.into(), y.into(), gtk4::PickFlags::DEFAULT)
                .unwrap();
            assert!(!hit.is_ancestor(&port), "{hit:?}");

            press(&hand, "Enter");
            rests(&hand, &port, 40, (PORT - 100) / 2, 100).await;
            assert_eq!(gtk4::prelude::GtkWindowExt::focus(&hand.0), field);
            hand.0.close();
        },
    );
}
