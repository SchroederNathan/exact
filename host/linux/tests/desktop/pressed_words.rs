//! A word with a `press` of its own inside a text: a control for the pointer, the keys and a screen reader.
use super::{
    semantics::{self, button_window},
    *,
};

/// The widgets of the words in `widget`, in the order of the text.
fn words(widget: &Widget) -> Vec<Widget> {
    let mut found = Vec::new();
    let mut next = widget.first_child();
    while let Some(child) = next {
        next = child.next_sibling();
        if native::word(&child).is_some() {
            found.push(child);
        } else {
            found.extend(words(&child));
        }
    }
    found
}

fn says(widget: &Widget, name: &str) -> bool {
    semantics::label_matches(widget, &std::ffi::CString::new(name).unwrap())
}

const PAGE: &str = r#"component App:
  state log = "Log"
  state off = false
  state open = false
  action run(name: string):
    log = `${log} ${name}`
  action turn:
    off = !off
    open = !open
  view:
    column width=240:
      text testId="text" aria-disabled=off:
        text "Read the "
        text "rules" role="link" testId="rules" press=run("rules")
        text " or "
        text role="button" aria-label="Ask us" aria-expanded=open testId="ask" disabled=off press=run("ask"):
          text "ask "
          text "us" font-weight=700
      button testId="held" press=turn:
        text:
          text "In a "
          text "button" role="link" press=run("inner")
      text log testId="log"
"#;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_screen_reader_finds_and_presses_a_word() {
    use gtk4::{AccessibleRole as Ar, AccessibleState as As};
    let plan = contract::compile(PAGE).unwrap();
    exact_linux_api::describe(tempfile::tempdir().unwrap().path(), &plan, false).unwrap();
    let host: Host<(), _> = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let [text, rules, ask, held, log] =
        ["text", "rules", "ask", "held", "log"].map(|id| target(&host, id));
    let actions = [
        Action::Presented(1),
        Action::Press(rules),
        Action::Presented(2),
        Action::Press(held),
        Action::Presented(3),
        // A word that is off takes no press.
        Action::Press(ask),
        Action::End,
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), 3);
    let (tx, sent) = mpsc::channel();
    let mut state = button_window(tx);
    state.window.present();
    let mut first = None;
    for (step, frame) in frames.into_iter().enumerate() {
        let logged = frame.controls.iter().find(|c| c.target == log).unwrap();
        assert_eq!(logged.title, ["Log", "Log rules", "Log rules"][step]);
        state.present(frame).unwrap();
        let [link, button] = &words(&state.widgets[&text].widget)[..] else {
            panic!("the text has two words");
        };
        assert_eq!(link.accessible_role(), Ar::Link);
        assert_eq!(button.accessible_role(), Ar::Button);
        assert!(says(link, "rules") && says(button, "Ask us"));
        assert!(gtk4::test_accessible_has_state(button, As::Expanded));
        assert!(!gtk4::test_accessible_has_state(link, As::Expanded));
        assert_eq!(button.is_sensitive(), step < 2);
        // The link is unavailable, and it still takes the focus and the press below.
        assert!(semantics::says_off(link, step == 2));
        // A word keeps its widget, and with it the focus.
        let kept = first.get_or_insert_with(|| link.clone());
        assert!(kept == link && link.grab_focus() && link.is_focus());
        for (word, at, presses) in [(link, rules, true), (button, ask, step < 2)] {
            let _ = word.activate_action("click", None);
            let presses = presses.then_some(at);
            let heard = sent.try_iter().filter_map(|action| match action {
                Action::Press(at) => Some(at),
                _ => None,
            });
            assert!(heard.eq(presses));
        }
        // As with the text of any button, a press on it is the button's.
        assert!(words(&state.widgets[&held].widget).is_empty());
    }
    state.window.destroy();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_word_hides_with_what_is_around_it_and_is_named_as_it_shows() {
    let plan = contract::compile(
        r#"component App:
  state hidden = true
  action run:
    hidden = !hidden
  view:
    column width=240:
      button "Turn" testId="turn" press=run
      column aria-hidden=hidden:
        text testId="box":
          text "In a box, "
          text "one" role="link" press=run
      text aria-hidden=hidden testId="whole":
        text "In a text, "
        text "two" role="link" press=run
      text testId="part":
        text aria-hidden=hidden:
          text "In a part, "
          text "three" role="link" press=run
      text testId="names":
        text role="link" press=run:
          text "ask "
          text "us" font-weight=700
        text " or "
        text role="link" press=run:
          text "re"
          text "ad" font-weight=700
"#,
    )
    .unwrap();
    let host: Host<(), _> = Host::boot(plan, "/", (), (), (240, 400)).unwrap();
    let [turn, r#box, whole, part, names] =
        ["turn", "box", "whole", "part", "names"].map(|id| target(&host, id));
    let actions = [
        Action::Presented(1),
        Action::Press(turn),
        Action::Presented(2),
        Action::End,
    ];
    let frames = replies(host, actions);
    assert_eq!(frames.len(), 2);
    let mut state = button_window(mpsc::channel().0);
    state.window.present();
    let mut found = Vec::new();
    for (frame, hidden) in frames.into_iter().zip([true, false]) {
        state.present(frame).unwrap();
        for (text, name) in [(r#box, "one"), (whole, "two"), (part, "three")] {
            let word = words(&state.widgets[&text].widget).remove(0);
            let unread = motion::hidden_from_assistive_technology(&word);
            if (word.is_focusable(), unread) != (!hidden, hidden) {
                found.push(format!("{name} with hidden={hidden}: {unread}"));
            }
        }
        let words = words(&state.widgets[&names].widget);
        for (word, name) in words.iter().zip(["ask us", "read"]) {
            if !says(word, name) {
                found.push(format!("no {name:?}"));
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
    state.window.destroy();
}

#[cfg(feature = "context-menus")]
mod hand {
    use super::*;
    use layers::tests::{in_window, labelled, Hand};

    /// The word that a screen reader calls `name`.
    async fn find(hand: &Hand, name: &str) -> Widget {
        let named = |w: &Window| words(w.upcast_ref()).into_iter().find(|w| says(w, name));
        hand.eventually(|window| named(window).is_some()).await;
        named(&hand.0).unwrap()
    }

    async fn focused(hand: &Hand, name: &str) {
        find(hand, name).await;
        let holds =
            |w: &Window| gtk4::prelude::GtkWindowExt::focus(w).is_some_and(|w| says(&w, name));
        hand.eventually(holds).await;
    }

    /// Click at a place in a widget.
    async fn click(hand: &Hand, widget: &Widget, (x, y): (i32, i32)) {
        hand.drawn().await;
        let at = graphene::Point::new(x as f32, y as f32);
        let at = widget.compute_point(&hand.0, &at).unwrap();
        let (dx, dy) = hand.0.surface_transform();
        let (x, y) = (at.x() as i32 + dx as i32, at.y() as i32 + dy as i32);
        // GTK gives a press that comes before a frame to the widget at the old place.
        for x in [x - 1, x] {
            let (x, y) = (x.to_string(), y.to_string());
            hand.run(&["mousemove", "--window", "%1", &x, &y]).await;
            hand.drawn().await;
        }
        hand.run(&["click", "1"]).await;
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_takes_the_pointer_tab_and_enter_also_over_a_line_break() {
        const APP: &str = r#"component App:
  state log = "Log"
  action run(name: string):
    log = `${log} ${name}`
  action aim:
    focus("rules")
  view:
    column width=200 gap=8:
      button "Aim" press=aim
      text:
        text "Before you enter, please read "
        text "the long house rules" id="rules" role="link" press=run("rules")
        text " and then "
        text "ask" role="button" press=run("ask")
      button "Last" press=run("last")
      text log
"#;
        let name = "worker::tests::pressed_words::hand::a_word_takes_the_pointer_tab_and_enter_also_over_a_line_break";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Aim").await;
            let rules = find(&hand, "the long house rules").await;
            let places = native::word(&rules).unwrap();
            let [first, .., last] = &places[..] else {
                panic!("the word wraps: {places:?}");
            };
            let middle = |r: &Rect| (r.x + r.w / 2, r.y + r.h / 2);
            click(&hand, &rules, middle(first)).await;
            hand.shows("Log rules").await;
            focused(&hand, "the long house rules").await;
            click(&hand, &rules, middle(last)).await;
            hand.shows("Log rules rules").await;
            // The words before it share its first line, and are not in it.
            assert!(first.x > 8, "{places:?}");
            click(&hand, &rules, (first.x - 6, middle(first).1)).await;
            hand.key("Return").await;
            hand.shows("Log rules rules rules").await;
            // Space does not press a link.
            hand.key("space").await;
            hand.key("Tab").await;
            focused(&hand, "ask").await;
            hand.key("space").await;
            hand.shows("Log rules rules rules ask").await;
            hand.key("Tab").await;
            hand.focused("Last").await;
            hand.key("shift+Tab").await;
            focused(&hand, "ask").await;
            hand.key("shift+Tab").await;
            focused(&hand, "the long house rules").await;
            hand.key("shift+Tab").await;
            hand.focused("Aim").await;
            hand.key("Return").await;
            focused(&hand, "the long house rules").await;
            hand.0.close();
        });
    }

    /// As with a box that has a press, `aria-hidden` leaves a word to the pointer.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_passes_over_a_word_that_screen_readers_skip() {
        const APP: &str = r#"component App:
  state log = "Log"
  state hidden = true
  action run(name: string):
    log = `${log} ${name}`
  action turn:
    hidden = !hidden
  view:
    column width=300 gap=8:
      button "Turn" press=turn
      text:
        text "Read or "
        text "skip" role="button" aria-hidden=hidden press=run("skip")
        text " or "
        text "ask" role="button" press=run("ask")
      text log
"#;
        let name =
            "worker::tests::pressed_words::hand::tab_passes_over_a_word_that_screen_readers_skip";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Turn").await;
            let skip = find(&hand, "skip").await;
            hand.drawn().await;
            assert!(motion::hidden_from_assistive_technology(&skip));
            click(&hand, &skip, (skip.width() / 2, skip.height() / 2)).await;
            hand.shows("Log skip").await;
            hand.click("1", "Turn").await;
            hand.eventually(|_| skip.is_focusable()).await;
            hand.key("Tab").await;
            focused(&hand, "skip").await;
            hand.click("1", "Turn").await;
            hand.eventually(|_| !skip.is_focusable()).await;
            hand.key("Tab").await;
            focused(&hand, "ask").await;
            hand.key("shift+Tab").await;
            hand.focused("Turn").await;
            // GTK takes the state away when it shows a window again.
            hand.0.set_visible(false);
            hand.0.set_visible(true);
            hand.eventually(|_| skip.is_mapped()).await;
            hand.drawn().await;
            assert!(motion::hidden_from_assistive_technology(&skip));
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_focus_on_a_word_passes_no_neighbour_of_what_has_gone() {
        const APP: &str = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Code"]
  action remove(tool: string):
    tools = tools.filter(t => t != tool)
    focus("rules")
  view:
    column width=300:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool press=remove(tool)
      text:
        text "Read the "
        text "rules" id="rules" role="link" press=remove("")
"#;
        let name = "worker::tests::pressed_words::hand::a_focus_on_a_word_passes_no_neighbour_of_what_has_gone";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Italic").await;
            let passed = Rc::new(Cell::new(false));
            for tool in ["Bold", "Code"] {
                let label = labelled(hand.0.upcast_ref(), tool).unwrap();
                let passed = passed.clone();
                let button = label.parent().unwrap();
                button.connect_has_focus_notify(move |_| passed.set(true));
            }
            hand.click("1", "Italic").await;
            focused(&hand, "rules").await;
            assert!(!passed.get(), "the focus went by way of a neighbour");
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_moves_only_with_its_text() {
        const APP: &str = r#"component App:
  state log = "Log"
  state right = false
  state lead = "iiii"
  action tick:
    log = `${log} tick`
  action turn:
    right = !right
  action widen:
    lead = "WWWW"
  view:
    column width=300 gap=8:
      button "Tick" press=tick
      button "Turn" press=turn
      button "Widen" press=widen
      text text-align=(right ? "right" : "left"):
        text lead
        text "rules" role="link" press=tick
      text log
"#;
        let name = "worker::tests::pressed_words::hand::a_word_moves_only_with_its_text";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Tick").await;
            let rules = find(&hand, "rules").await;
            hand.drawn().await;
            let x = |w: &Widget| w.compute_bounds(&w.parent().unwrap()).unwrap().x();
            let left = x(&rules);
            hand.click("1", "Turn").await;
            hand.eventually(|_| x(&rules) > left + 50.).await;
            // A word without boxes gets them again when its text places it.
            native::place_word(&rules, Vec::new());
            hand.click("1", "Tick").await;
            hand.shows("Log tick").await;
            hand.drawn().await;
            assert_eq!(native::word(&rules), Some(Vec::new()), "placed again");
            hand.click("1", "Turn").await;
            hand.eventually(|_| native::word(&rules).is_some_and(|p| p.len() == 1))
                .await;
            assert_eq!(x(&rules), left);
            // The word is at the same bytes of the new text.
            hand.click("1", "Widen").await;
            hand.eventually(|_| x(&rules) > left + 5.).await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_dialog_gives_the_focus_to_a_word() {
        const APP: &str = r#"component App:
  state log = "Log"
  action run(name: string):
    log = `${log} ${name}`
  view:
    column width=300 gap=8:
      button "Ask" commandfor="ask" command="show-modal"
      text log
      dialog id="ask" aria-label="Terms" width=280 height=160:
        text:
          text "Read "
          text "nothing" role="link" disabled=true press=run("nothing")
          text " or "
          text "the terms" role="link" press=run("terms")
        button "Done" commandfor="ask" command="close"
"#;
        let name = "worker::tests::pressed_words::hand::a_dialog_gives_the_focus_to_a_word";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Ask").await;
            hand.click("1", "Ask").await;
            focused(&hand, "the terms").await;
            hand.key("Return").await;
            hand.shows("Log terms").await;
            hand.0.close();
        });
    }

    /// The log that every host gives. The tests of the web and of Windows press the same page.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_control_in_a_pressed_box_acts_alone() {
        let name = "worker::tests::pressed_words::hand::a_control_in_a_pressed_box_acts_alone";
        let page =
            include_str!("../../../../engine/core-engine/tests/contract/nested_press.contract");
        in_window(name, contract::compile(page).unwrap(), async {
            let hand = Hand::opened("Log").await;
            hand.click("1", "Share").await;
            hand.shows("Log share").await;
            let terms = find(&hand, "terms").await;
            let place = native::word(&terms).unwrap()[0];
            click(
                &hand,
                &terms,
                (place.x + place.w / 2, place.y + place.h / 2),
            )
            .await;
            hand.shows("Log share terms").await;
            hand.click("1", "Song").await;
            hand.shows("Log share terms card").await;
            // The letters beside the word belong to the box.
            click(&hand, &terms.parent().unwrap(), (4, place.y + place.h / 2)).await;
            hand.shows("Log share terms card card").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_passes_over_a_word_and_a_text_that_ask_for_it() {
        const APP: &str = r#"component App:
  state log = "Log"
  state out = true
  action run(name: string):
    log = `${log} ${name}`
  action aim:
    focus("rules")
  action turn:
    out = !out
  view:
    column width=300 gap=8:
      button "Aim" press=aim
      text:
        text "Read the "
        text "rules" id="rules" role="link" tabindex=-1 press=run("rules")
        text " or "
        text "ask" role="button" tabindex=(out ? -1 : 0) press=run("ask")
      text "Whole" role="button" tabindex=-1 press=run("whole")
      button "Turn" press=turn
      text log
"#;
        let name =
            "worker::tests::pressed_words::hand::tab_passes_over_a_word_and_a_text_that_ask_for_it";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Aim").await;
            hand.click("1", "Turn").await;
            hand.click("1", "Turn").await;
            hand.focused("Turn").await;
            hand.key("shift+Tab").await;
            hand.focused("Aim").await;
            // A script still gives a word the focus, and Tab goes on from it.
            hand.key("Return").await;
            focused(&hand, "rules").await;
            hand.key("Return").await;
            hand.shows("Log rules").await;
            hand.key("Tab").await;
            hand.focused("Turn").await;
            // So does a click.
            for (word, log) in [
                (find(&hand, "ask").await, "Log rules ask"),
                (
                    labelled(hand.0.upcast_ref(), "Whole").unwrap(),
                    "Log rules ask whole",
                ),
            ] {
                click(&hand, &word, (word.width().min(20) / 2, word.height() / 2)).await;
                hand.shows(log).await;
                let on = |w: &Window| {
                    let focus = gtk4::prelude::GtkWindowExt::focus(w);
                    focus.is_some_and(|f| word == f || word.is_ancestor(&f))
                };
                hand.eventually(on).await;
            }
            let ask = find(&hand, "ask").await;
            hand.click("1", "Turn").await;
            hand.eventually(|_| !native::skipped(&ask)).await;
            hand.key("shift+Tab").await;
            focused(&hand, "ask").await;
            hand.key("shift+Tab").await;
            hand.focused("Aim").await;
            hand.0.close();
        });
    }

    const ADDRESSES: &str = r#"routes nav:
  home "/" Home
  rules "/rules" Rules
  terms "/terms" Terms
component App:
  view:
    column:
      outlet
component Rules:
  view:
    text "The rules"
component Terms:
  view:
    text "The terms"
component Home:
  view:
    column width=300 gap=8:
      text "Home"
      text:
        text "Read the "
        text "rules" href="/rules"
        text " or the "
        text "terms" href="/terms" tabindex=-1
      text "All terms" href="/terms"
"#;

    async fn follow_addresses() {
        use gtk4::AccessibleRole as Ar;
        let hand = Hand::opened("Home").await;
        let middle = |w: &Widget| (w.width().min(30) / 2, w.height() / 2);
        let rules = find(&hand, "rules").await;
        assert_eq!(rules.accessible_role(), Ar::Link);
        click(&hand, &rules, middle(&rules)).await;
        hand.shows("The rules").await;
        hand.key("alt+Left").await;
        let terms = find(&hand, "terms").await;
        click(&hand, &terms, middle(&terms)).await;
        hand.shows("The terms").await;
        hand.key("alt+Left").await;
        hand.shows("Home").await;
        let all = labelled(hand.0.upcast_ref(), "All terms").unwrap();
        click(&hand, &all, middle(&all)).await;
        hand.shows("The terms").await;
        hand.key("alt+Left").await;
        // Tab stops at the first link, and passes over the second one.
        let rules = find(&hand, "rules").await;
        rules.grab_focus();
        focused(&hand, "rules").await;
        hand.key("Tab").await;
        hand.focused("All terms").await;
        hand.key("shift+Tab").await;
        focused(&hand, "rules").await;
        hand.key("Return").await;
        hand.shows("The rules").await;
        hand.0.close();
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_text_with_an_address_goes_there() {
        let name = "worker::tests::pressed_words::hand::a_text_with_an_address_goes_there";
        in_window(
            name,
            contract::compile(ADDRESSES).unwrap(),
            follow_addresses(),
        );
    }

    #[cfg(feature = "origin")]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn words_and_boxes_take_a_press_beside_a_collection() {
        const APP: &str = r#"component App:
  state log = "Log"
  action run(name: string):
    log = `${log} ${name}`
  view:
    column width=300 gap=8:
      text log
      text:
        text "Read the "
        text "rules" role="button" press=run("word")
      text "Terms" role="button" press=run("text")
      row role="button" aria-label="Box" press=run("box"):
        text "Inside"
      link "Site" href="https://example.com"
"#;
        let name =
            "worker::tests::pressed_words::hand::words_and_boxes_take_a_press_beside_a_collection";
        crate::desktop::forms::tests::beside_a_collection(name, APP, async {
            let hand = Hand::opened("Log").await;
            let rules = find(&hand, "rules").await;
            click(&hand, &rules, (rules.width() / 2, rules.height() / 2)).await;
            hand.shows("Log word").await;
            hand.click("1", "Terms").await;
            hand.shows("Log word text").await;
            hand.click("1", "Inside").await;
            hand.shows("Log word text box").await;
            rules.grab_focus();
            focused(&hand, "rules").await;
            hand.key("Return").await;
            hand.shows("Log word text box word").await;
            hand.0.close();
        });
    }

    #[cfg(feature = "origin")]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_text_with_an_address_goes_there_beside_a_collection() {
        let name =
            "worker::tests::pressed_words::hand::a_text_with_an_address_goes_there_beside_a_collection";
        crate::desktop::forms::tests::beside_a_collection(name, ADDRESSES, follow_addresses());
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_hears_the_pointer_and_opens_a_context_menu() {
        const APP: &str = r#"component App:
  state log = "Log"
  action tell(name: string, e: PointerEvent):
    log = `${log} ${name}:${e.target}`
  action run(name: string):
    log = `${log} ${name}`
  action clear:
    log = "Log"
  view:
    column width=300 gap=8:
      button "Clear" press=clear
      text id="text" pointerdown=tell("outer"):
        text "Read the "
        text "rules" id="rules" role="link" aria-describedby="hint" press=run("rules") pointerdown=tell("down") pointerup=tell("up") contextmenu=tell("asked") contextPopover="actions"
        text " of "
        text "chess" id="chess" pointerdown=tell("plain")
      text id="more" pointerdowncapture=tell("first"):
        text "Or ask the "
        text "club" id="club" pointerup=tell("lifted")
      text "Opens the book" id="hint"
      text log
      column id="actions" popover="auto" role="menu" position="absolute":
        button "Copy" role="menuitem" press=run("copied") popovertarget="actions" popovertargetaction="hide"
"#;
        let name =
            "worker::tests::pressed_words::hand::a_word_hears_the_pointer_and_opens_a_context_menu";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Clear").await;
            let rules = find(&hand, "rules").await;
            assert!(semantics::description_matches(&rules, c"Opens the book"));
            let middle = |w: &Widget| (w.width() / 2, w.height() / 2);
            // The innermost element that hears a press keeps it.
            click(&hand, &rules, middle(&rules)).await;
            hand.shows("Log down:rules up:rules rules").await;
            hand.click("1", "Clear").await;
            hand.shows("Log").await;
            // A listener around the word names it, and a mouse that left it is over the text.
            let club = find(&hand, "club").await;
            hand.over(&club, 0.5, &["mousedown", "1"]).await;
            hand.shows("Log first:club").await;
            let text = club.parent().unwrap();
            hand.over(&text, 0.05, &["mouseup", "1"]).await;
            hand.shows("Log first:club lifted:more").await;
            hand.click("1", "Clear").await;
            hand.shows("Log").await;
            let chess = find(&hand, "chess").await;
            assert!(!chess.is_focusable());
            click(&hand, &chess, middle(&chess)).await;
            hand.shows("Log plain:chess").await;
            hand.click("1", "Clear").await;
            hand.shows("Log").await;
            // With the mouse, and then with the keys on the word.
            hand.over(&rules, 0.5, &["click", "3"]).await;
            hand.focused("Copy").await;
            hand.shows("Log asked:rules").await;
            hand.key("Return").await;
            hand.shows("Log asked:rules copied").await;
            rules.grab_focus();
            focused(&hand, "rules").await;
            hand.key("shift+F10").await;
            hand.focused("Copy").await;
            hand.shows("Log asked:rules copied asked:rules").await;
            hand.key("Escape").await;
            focused(&hand, "rules").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn the_arrows_of_a_toolbar_reach_its_words() {
        const APP: &str = r#"component App:
  state log = "Log"
  state gone = false
  action run(name: string):
    log = `${log} ${name}`
  action drop:
    gone = true
  view:
    column width=300 gap=8:
      button "Before"
      row role="toolbar" aria-label="Tools" gap=8:
        button "Bold" press=run("bold")
        text:
          text "See "
          text "help" role="link" press=run("help")
          text " or "
          text "off" role="button" disabled=true press=run("off")
          if !gone:
            text "drop" role="button" press=drop
          text " or "
          text "ask" role="button" tabindex=-1 press=run("ask")
        button "Italic"
      button "After"
      text log
"#;
        let name = "worker::tests::pressed_words::hand::the_arrows_of_a_toolbar_reach_its_words";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Before").await;
            find(&hand, "help").await;
            labelled(hand.0.upcast_ref(), "Before")
                .unwrap()
                .parent()
                .unwrap()
                .grab_focus();
            hand.focused("Before").await;
            hand.key("Tab").await;
            hand.focused("Bold").await;
            for (key, word) in [("Right", "help"), ("Right", "drop"), ("Right", "ask")] {
                hand.key(key).await;
                focused(&hand, word).await;
            }
            hand.key("Right").await;
            hand.focused("Italic").await;
            for (key, word) in [("Left", "ask"), ("Left", "drop"), ("Left", "help")] {
                hand.key(key).await;
                focused(&hand, word).await;
            }
            hand.key("Return").await;
            hand.shows("Log help").await;
            // The toolbar is one stop, and Tab comes back to its last member.
            hand.key("Tab").await;
            hand.focused("After").await;
            hand.key("shift+Tab").await;
            focused(&hand, "help").await;
            hand.key("shift+Tab").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            focused(&hand, "help").await;
            // A word that goes leaves the focus to its neighbour.
            hand.key("Right").await;
            focused(&hand, "drop").await;
            hand.key("Return").await;
            focused(&hand, "ask").await;
            hand.0.close();
        });
    }

    /// As on the web, `tabindex=-1` chooses where Tab enters a toolbar first. Afterwards the last
    /// member is its stop.
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_toolbar_stays_a_stop_when_its_last_word_asks_for_none() {
        const APP: &str = r#"component App:
  state count = 0
  action run:
    count = count + 1
  view:
    column width=300 gap=8:
      button "Before"
      row role="toolbar" aria-label="Tools":
        text:
          text "ask" role="button" tabindex=-1 press=run
          text " or "
          text "help" role="link" press=run
      button "Between"
      row role="toolbar" aria-label="More":
        text:
          text "See "
          text "alone" role="button" tabindex=-1 press=run
      button "After"
"#;
        let name = "worker::tests::pressed_words::hand::a_toolbar_stays_a_stop_when_its_last_word_asks_for_none";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            focused(&hand, "help").await;
            hand.key("Left").await;
            focused(&hand, "ask").await;
            hand.key("Tab").await;
            hand.focused("Between").await;
            hand.key("shift+Tab").await;
            focused(&hand, "ask").await;
            hand.key("Tab").await;
            hand.focused("Between").await;
            hand.key("Tab").await;
            focused(&hand, "alone").await;
            hand.key("Tab").await;
            hand.focused("After").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_enters_a_radio_group_at_its_checked_word() {
        const APP: &str = r#"component App:
  state size = "large"
  action pick(name: string):
    size = name
  view:
    column width=300 gap=8:
      button "Before"
      row role="radiogroup" aria-label="Size":
        text:
          text "small" role="radio" aria-checked=(size == "small") press=pick("small")
          text " or "
          text "large" role="radio" aria-checked=(size == "large") press=pick("large")
      text `Now ${size}.`
"#;
        let name =
            "worker::tests::pressed_words::hand::tab_enters_a_radio_group_at_its_checked_word";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            focused(&hand, "large").await;
            hand.key("Left").await;
            focused(&hand, "small").await;
            hand.shows("Now small.").await;
            hand.0.close();
        });
    }

    #[cfg(feature = "origin")]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_link_with_an_action_keeps_the_focus_beside_a_collection() {
        const APP: &str = r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column width=300 gap=8:
      text `Count ${count}.`
      text:
        text "Read "
        text "about" role="link" href="https://example.com" press=add
        text " the "
        text "rules" role="link" href="https://example.com" press=add
      button "After"
"#;
        let name = "worker::tests::pressed_words::hand::a_link_with_an_action_keeps_the_focus_beside_a_collection";
        crate::desktop::forms::tests::beside_a_collection(name, APP, async {
            let hand = Hand::opened("Count 0.").await;
            find(&hand, "rules").await.grab_focus();
            focused(&hand, "rules").await;
            for count in ["Count 1.", "Count 2."] {
                hand.key("Return").await;
                hand.shows(count).await;
                focused(&hand, "rules").await;
            }
            hand.key("Tab").await;
            hand.focused("After").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_hears_a_drag_and_its_end() {
        const APP: &str = r#"component App:
  state log = "Log"
  state moved = ""
  action tell(name: string, e: PointerEvent):
    log = `${log} ${name}:${e.target}`
  action move(e: PointerEvent):
    if e.buttons == 1:
      moved = `Moved ${e.target}.`
  action open(e: PointerEvent):
    showModal("card")
  view:
    column width=300 gap=8:
      text:
        text "Drag the "
        text "handle" id="handle" pointerdown=tell("down") pointermove=move pointerup=tell("up") pointercancel=tell("lost")
        text " or the "
        text "card" id="opens" pointerdown=open pointerup=tell("up") pointercancel=tell("lost")
      text log
      text moved
      dialog id="card" aria-label="Card":
        text "Inside"
"#;
        let name = "worker::tests::pressed_words::hand::a_word_hears_a_drag_and_its_end";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Log").await;
            let handle = find(&hand, "handle").await;
            hand.over(&handle, 0.3, &["mousedown", "1"]).await;
            hand.shows("Log down:handle").await;
            hand.over(&handle, 0.7, &[]).await;
            hand.shows("Moved handle.").await;
            hand.run(&["mouseup", "1"]).await;
            hand.shows("Log down:handle up:handle").await;
            // A dialog that opens ends the press.
            let opens = find(&hand, "card").await;
            hand.over(&opens, 0.5, &["mousedown", "1"]).await;
            hand.shows("Inside").await;
            hand.shows("Log down:handle up:handle lost:opens").await;
            hand.run(&["mouseup", "1"]).await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn a_word_whose_text_turns_off_leaves_the_focus_to_its_neighbour() {
        const APP: &str = r#"component App:
  state off = false
  action turn:
    off = true
    focus("drop")
  view:
    column width=300 gap=8:
      row role="toolbar" aria-label="Tools" gap=8:
        button "Bold"
        text disabled=off:
          text "or "
          text "drop" id="drop" role="button" press=turn
          text " it"
        button "Last"
"#;
        let name = "worker::tests::pressed_words::hand::a_word_whose_text_turns_off_leaves_the_focus_to_its_neighbour";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Bold").await;
            hand.click("1", "Bold").await;
            hand.focused("Bold").await;
            hand.key("Right").await;
            focused(&hand, "drop").await;
            // The action asks for the word, which cannot have the focus any more.
            hand.key("Return").await;
            hand.focused("Last").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn the_keys_pass_over_a_word_whose_role_is_empty() {
        const APP: &str = r#"component App:
  state kind = ""
  action run:
    kind = ""
  view:
    column width=300 gap=8:
      button "Before"
      row role="toolbar" aria-label="Tools" gap=8:
        text:
          text "See "
          text "plain" role=kind press=run
          text " or "
          text "help" role="link" press=run
        button "Italic"
"#;
        let name =
            "worker::tests::pressed_words::hand::the_keys_pass_over_a_word_whose_role_is_empty";
        in_window(name, contract::compile(APP).unwrap(), async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            hand.key("Tab").await;
            focused(&hand, "help").await;
            hand.key("Right").await;
            hand.focused("Italic").await;
            hand.0.close();
        });
    }
}
