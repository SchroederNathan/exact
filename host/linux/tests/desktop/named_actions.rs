//! What a screen reader can do on an element with `aria-actions` (LLP 1114.008).
use super::{semantics::button_window, *};

const APP: &str = r#"component App:
  state step = 0
  state boxes = 2
  action advance:
    step = step + 1
  action add:
    boxes = boxes + 1
  action adjust(key: string):
    boxes = boxes + 1
  view:
    column width=240 height=400:
      button "Advance" testId="advance" press=advance height=20
      list role="list" aria-label="Words" height=200:
        for word in ["cat", "dog"] key=word:
          column role="group" a11y-merge=true aria-actions="hear open":
            text word
          button (step == 0 ? "Hear" : "Hear again") id="hear" testId=`hear ${word}` press=add disabled=(step == 1 && word == "dog")
          if step < 2:
            button "Open Dr. Who" id="open" press=advance
      row:
        column role="spinbutton" tabindex=0 keydown=adjust aria-label="Boxes" aria-actions="add twin" testId="boxes":
          text `${boxes}`
        button "+" id="add" press=add aria-label="Add a box"
        button "+" id="twin" press=advance aria-label="Add a box"
      text "Plain" testId="plain"
"#;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_element_offers_the_presses_of_the_buttons_that_it_names() {
    let plan = contract::compile(APP).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let advance = target(&host, "advance");
    let mut actions = vec![Action::Presented(1)];
    for step in 2..4 {
        actions.extend([Action::Press(advance), Action::Presented(step)]);
    }
    actions.push(Action::End);
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let expected: [[&[&str]; 3]; 3] = [
        [
            &["Hear.", "Open Dr. Who"],
            &["Hear.", "Open Dr. Who"],
            &["Add a box.", "Add a box.."],
        ],
        // A disabled button is not offered.
        [
            &["Hear again.", "Open Dr. Who"],
            &["Open Dr. Who"],
            &["Add a box.", "Add a box.."],
        ],
        [
            &["Hear again."],
            &["Hear again."],
            &["Add a box.", "Add a box.."],
        ],
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), expected.len());
    for (frame, expected) in frames.into_iter().zip(expected) {
        let find = |name: &str| {
            let c = frame.controls.iter().find(|c| c.name == name && c.group);
            c.unwrap_or_else(|| panic!("no {name}")).target
        };
        let owners = ["cat", "dog", "Boxes"].map(find);
        let titled = |title: &str| {
            let found = frame.controls.iter().filter(|c| c.title == title);
            found.map(|c| c.target).collect::<Vec<_>>()
        };
        let (hear, plain) = (
            [titled("Hear"), titled("Hear again")].concat(),
            titled("Plain"),
        );
        state.present(frame).unwrap();
        let widget = |target: Target| native::spoken(&state.widgets[&target].widget);
        for (owner, names) in owners.into_iter().zip(expected) {
            let mut offered = state.actions.names(&widget(owner));
            offered.sort();
            assert_eq!(offered, names);
        }
        assert_eq!(state.actions.names(&widget(plain[0])), [""; 0]);

        // A screen reader runs an action by the name that it read.
        let cat = widget(owners[0]);
        cat.activate_action(expected[0][0], None).unwrap();
        let sent: Vec<_> = pressed.try_iter().collect();
        assert!(matches!(sent[..], [Action::Press(t)] if t == hear[0]));
        // The button can go out of use after the reader has read the name.
        state.widgets[&hear[0]].widget.set_sensitive(false);
        let _ = cat.activate_action(expected[0][0], None);
        assert_eq!(pressed.try_iter().count(), 0);
        assert!(!state.actions.names(&cat).contains(&expected[0][0].into()));
        state.widgets[&hear[0]].widget.set_sensitive(true);
    }
    state.window.destroy();
}

/// A box whose role the host does not pass on, a label, on which GTK has actions of its own, and an
/// element that a dialog covers.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_plain_box_a_label_and_a_dialog_offer_what_they_name() {
    const APP: &str = r#"component App:
  state runs = 0
  action run:
    runs = runs + 1
  action ask:
    showModal("note")
  action leave:
    close("note")
  view:
    column width=240 height=400:
      view role="slider" aria-label="Speed" aria-actions="env":
        text "1"
      view role="slider" aria-label="Bare":
        text "2"
      text "Words" aria-actions="env clip link"
      button ".env" id="env" press=run
      button "clipboard" id="clip" press=run
      button "link. Copy" id="link" press=run
      button "Ask" testId="ask" press=ask
      dialog id="note" aria-label="Note":
        text "Inside" aria-actions="leave"
        button "Leave" id="leave" press=leave
"#;
    let plan = contract::compile(APP).unwrap();
    let host = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let ask = target(&host, "ask");
    // The dialog has a visit of its own.
    let leave = Target {
        visit: 2,
        ..target(&host, "leave")
    };
    let presses = [ask, leave].into_iter();
    let actions = (1..)
        .zip(presses)
        .flat_map(|(step, press)| [Action::Presented(step), Action::Press(press)]);
    let frames = replies(host, actions.chain([Action::Presented(3), Action::End]));
    let (tx, pressed) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let page: [(&str, &[&str]); 3] = [
        ("Speed", &[".env"]),
        ("Words", &[".env", "clipboard.", "link. Copy"]),
        ("Inside", &[]),
    ];
    // The dialog covers the page.
    let dialog: [(&str, &[&str]); 3] = [("Speed", &[]), ("Words", &[]), ("Inside", &["Leave."])];
    let expected = [page, dialog, page];
    assert_eq!(frames.len(), expected.len());
    for (frame, expected) in frames.into_iter().zip(expected) {
        let find = |name: &str| {
            let mut controls = frame.controls.iter();
            controls.find(|c| c.name == name).map(|c| c.target)
        };
        // A box without actions stays out of the tree.
        assert!(find("Bare").is_none());
        let owners = expected.map(|(name, _)| find(name));
        state.present(frame).unwrap();
        for (owner, (name, actions)) in owners.into_iter().zip(expected) {
            let Some(owner) = owner else {
                assert_eq!(actions, [""; 0], "{name} has no widget");
                continue;
            };
            let widget = native::spoken(&state.widgets[&owner].widget);
            let mut offered = state.actions.names(&widget);
            offered.sort();
            assert_eq!(offered, actions, "{name}");
            for action in actions {
                widget.activate_action(action, None).unwrap();
                assert_eq!(pressed.try_iter().count(), 1, "{name}: {action}");
            }
            // The names share the first part of GTK's own actions, which still work.
            if let Some(label) = widget.downcast_ref::<Label>() {
                label.set_selectable(true);
                label.select_region(0, 0);
                widget
                    .activate_action("selection.select-all", None)
                    .unwrap();
                assert!(label.selection_bounds().is_some(), "{name}");
                widget.activate_action("clipboard.copy", None).unwrap();
                let copied = widget
                    .clipboard()
                    .content()
                    .and_then(|c| c.value(glib::Type::STRING).ok());
                assert_eq!(copied.unwrap().get::<String>().unwrap(), label.text());
                widget.clipboard().set_text("");
            }
        }
    }
    state.window.destroy();
}
