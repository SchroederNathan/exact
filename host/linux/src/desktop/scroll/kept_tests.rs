//! A row that `keep-mounted` names lives on outside its list's port (LLP 1172.002 E3).
use super::keyed_tests::{port_of, press};
use super::*;
use crate::desktop::layers::{
    bounds,
    tests::{in_window, labelled, Hand},
};

/// The row whose field has the focus is kept. `Typed` counts the edits of its own row.
const PAGE: &str = r#"component App
  state rows: number[] = range(200)
  state editing = -1
  action begin(id: number)
    editing = id
  action done
    editing = -1
  action enter
    focus("field-5")
  action add
    rows = [999].concat(rows)
  action remove
    rows = rows.filter(n => n != 5)
  view
    column width=300
      text `Editing ${editing}`
      row
        button "Enter" press=enter
        button "Add" press=add
        button "Remove" press=remove
      list virtualized=true listStyle="none" height=240 estimated-item-height=40 KEEP
        for id in rows key=id
          Entry(id=id, begin=begin, done=done)
component Entry(id: number, begin: action(number), done: action())
  state typed = 0
  action more(value: string)
    typed = typed + 1
  view
    row height=40
      text `Row ${id}` width=60
      input id=`field-${id}` aria-label=`Field ${id}` width=100 focus=begin(id) blur=done input=more
      text `Typed ${typed}`
"#;

/// The numbers of the rows that have widgets.
fn built(widget: &Widget) -> Vec<i32> {
    let own = widget.downcast_ref::<gtk4::Label>();
    let number = own.and_then(|l| l.text().strip_prefix("Row ")?.parse().ok());
    let below = std::iter::successors(widget.first_child(), WidgetExt::next_sibling);
    let mut all: Vec<_> = (number.into_iter())
        .chain(below.flat_map(|w| built(&w)))
        .collect();
    all.sort();
    all
}

fn focus(hand: &Hand) -> Option<gtk4::Text> {
    gtk4::prelude::GtkWindowExt::focus(&hand.0).and_downcast()
}

/// Wait until exactly the rows of the port and its lead have widgets, besides these.
async fn settles(hand: &Hand, port: &ScrolledWindow, kept: &[i32]) {
    let first = (port.vadjustment().value() / 40.) as i32;
    hand.eventually(|_| {
        let mut rows = built(port.upcast_ref());
        rows.retain(|row| !kept.contains(row) || (first..first + 6).contains(row));
        let near = rows
            .iter()
            .all(|row| (first - 12..first + 18).contains(row));
        near && (first..first + 6).all(|row| rows.contains(&row))
    })
    .await;
    for row in kept {
        assert!(built(port.upcast_ref()).contains(row), "row {row} is gone");
    }
}

/// Type into row 5 and leave the caret after the first letter. Returns the field.
async fn edits(hand: &Hand) -> gtk4::Text {
    press(hand, "Enter");
    hand.shows("Editing 5").await;
    for key in ["a", "b", "c", "Left", "Left"] {
        hand.key(key).await;
    }
    hand.shows("Typed 3").await;
    hand.eventually(|_| focus(hand).is_some_and(|field| field.position() == 1))
        .await;
    focus(hand).unwrap()
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_kept_row_goes_on_outside_the_port() {
    in_window(
        "scroll::kept_tests::seeded_a_kept_row_goes_on_outside_the_port",
        contract::compile(&PAGE.replace("KEEP", "keep-mounted=[editing]")).unwrap(),
        async {
            let hand = Hand::opened("Row 0").await;
            let port = port_of(&hand, "Row 0");
            let axis = port.vadjustment();
            let field = edits(&hand).await;
            axis.set_value(55. * 40.);
            settles(&hand, &port, &[5]).await;
            assert_eq!(
                axis.value(),
                55. * 40.,
                "the field does not pull the list back"
            );
            assert_eq!(focus(&hand), Some(field.clone()));

            // The rows that are built stay in view until the next ones arrive, on the way to the
            // kept row too.
            let layer = labelled(port.upcast_ref(), "Row 55").unwrap();
            let layer = layer.ancestor(Layer::static_type()).unwrap();
            let rows = layer.downcast::<Layer>().unwrap().imp().rows.clone();
            axis.set_value(25. * 40.);
            let shown = rows.visible(&axis, false);
            assert!((40. * 40.0..=55. * 40.).contains(&shown), "{shown}");
            settles(&hand, &port, &[5]).await;

            axis.set_value(0.);
            settles(&hand, &port, &[]).await;
            assert_eq!(focus(&hand), Some(field.clone()));
            assert_eq!((field.text().as_str(), field.position()), ("abc", 1));
            hand.shows("Typed 3").await;

            // A key typed far away reaches the field, which comes back into view.
            axis.set_value(55. * 40.);
            settles(&hand, &port, &[5]).await;
            hand.key("x").await;
            hand.eventually(|_| field.text() == "axbc" && axis.value() < 6. * 40.)
                .await;
            hand.shows("Typed 4").await;

            // The row keeps its field when others arrive in front, and goes when the data drops it.
            axis.set_value(55. * 40.);
            settles(&hand, &port, &[5]).await;
            press(&hand, "Add");
            hand.eventually(|_| axis.value() == 56. * 40.).await;
            assert_eq!(focus(&hand), Some(field.clone()));
            press(&hand, "Remove");
            hand.eventually(|_| !built(port.upcast_ref()).contains(&5))
                .await;
            assert_ne!(focus(&hand), Some(field));
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_ordinary_row_starts_again() {
    in_window(
        "scroll::kept_tests::seeded_an_ordinary_row_starts_again",
        contract::compile(&PAGE.replace("KEEP", "")).unwrap(),
        async {
            let hand = Hand::opened("Row 0").await;
            let port = port_of(&hand, "Row 0");
            edits(&hand).await;
            port.vadjustment().set_value(55. * 40.);
            settles(&hand, &port, &[]).await;
            assert!(!built(port.upcast_ref()).contains(&5));
            port.vadjustment().set_value(0.);
            settles(&hand, &port, &[]).await;
            assert!(labelled(port.upcast_ref(), "Typed 3").is_none());
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_kept_row_beside_its_list_takes_no_press() {
    let page = PAGE
        .replace("height=240", "height=40")
        .replace("KEEP", "keep-mounted=[9]");
    in_window(
        "scroll::kept_tests::seeded_a_kept_row_beside_its_list_takes_no_press",
        contract::compile(&page).unwrap(),
        async {
            let hand = Hand::opened("Row 0").await;
            let port = port_of(&hand, "Row 0");
            hand.eventually(|_| built(port.upcast_ref()).contains(&9))
                .await;
            assert!(!built(port.upcast_ref()).contains(&8), "row 9 stands apart");
            // The window has room where the row would show below the list.
            let row = labelled(port.upcast_ref(), "Row 9").unwrap();
            let [x, y, w, h] = bounds(&row, &hand.0).unwrap().map(f64::from);
            let (x, y) = (x + w / 2., y + h / 2.);
            assert!(y < f64::from(hand.0.height()));
            let hit = hand.0.pick(x, y, gtk4::PickFlags::DEFAULT).unwrap();
            assert!(!hit.is_ancestor(&port), "{hit:?}");
            hand.0.close();
        },
    );
}
