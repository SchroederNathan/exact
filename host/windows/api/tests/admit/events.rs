use super::{admit, plan, refused, App, Runner};

const RUNNERS: [(&str, Runner); 2] = [
    ("", Runner::Plain),
    ("input aria-label=\"Name\"", Runner::Standard),
];

#[test]
fn windows_admits_stopping_presses_and_keys_but_not_pointer_events() {
    for (extra, runner) in RUNNERS {
        for (binding, parameter) in [
            ("press", ""),
            ("keydown", "(key: string)"),
            ("pointerdown", "(e: PointerEvent)"),
        ] {
            let p = plan(&format!(
                r#"component App:
  action stop{parameter}:
    stopPropagation()
  view:
    column:
      button "Stop" {binding}=stop
      {extra}
"#
            ));
            if binding == "pointerdown" {
                let why = refused(&p);
                assert!(why.contains("stopPropagation"), "{runner:?}: {why}");
            } else {
                let expected = if binding == "keydown" {
                    Runner::Standard
                } else {
                    runner
                };
                assert_eq!(admit(&p, &App::default()).unwrap(), expected, "{binding}");
            }
        }
    }
}

#[test]
fn windows_admits_reachstart_on_a_virtualized_list() {
    for (extra, runner) in RUNNERS {
        let p = plan(&format!(
            r#"component App:
  state visits = 0
  action reach:
    visits = visits + 1
  view:
    column:
      list virtualized=true reachstart=reach estimated-item-height=40 height=80:
        for n in [1,2,3,4] key=n:
          text `${{n}}` height=40
      {extra}
"#
        ));
        assert_eq!(admit(&p, &App::default()).unwrap(), runner);
    }
}

#[test]
fn show_file_never_skips_the_read_grant() {
    let file = plan("component App:\n  action read:\n    showFile(\"app:/data/plan.pdf\")\n  view:\n    button \"Read\" press=read\n");
    let app = App {
        id: "org.example.plan".into(),
        ..App::default()
    };
    let errors = admit(&file, &app).unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("showFile")));
}

#[test]
fn text_fields_report_their_focus_and_nothing_else_does() {
    let page = |control: &str| {
        plan(&format!(
            "component App:\n  state on = false\n  action enter:\n    on = true\n  view:\n    column:\n      {control} aria-label=\"A\"\n"
        ))
    };
    for field in ["input", "input type=\"password\"", "textarea"] {
        admit(
            &page(&format!("{field} focus=enter blur=enter")),
            &App::default(),
        )
        .unwrap();
    }
    for other in [
        "button width=40 height=40",
        "input type=\"color\"",
        "input type=\"checkbox\"",
    ] {
        for event in ["focus", "blur"] {
            let why = refused(&page(&format!("{other} {event}=enter")));
            assert!(why.contains("only from a text `input`"), "{other}: {why}");
        }
    }
    // The number is read as the field loses the focus.
    let source = "component App:\n  state speed = 1.25\n  view:\n    input bind=speed inputmode=\"decimal\" aria-label=\"Speed\"\n";
    admit(&plan(source), &App::default()).unwrap();
}

#[test]
fn a_card_can_stop_a_swipe() {
    for stop in [r#""always""#, r#"(on ? "always" : "normal")"#] {
        let page = plan(&format!(
            "component App:\n  state on = false\n  view:\n    scroll height=100 scroll-snap-type=\"y mandatory\":\n      view height=100 scroll-snap-align=\"start\" scroll-snap-stop={stop}\n"
        ));
        admit(&page, &App::default()).unwrap();
    }
}
