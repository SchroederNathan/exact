#[test]
fn advisory_updates_use_the_selected_property() {
    let plan = contract::compile(
        r#"component App:
  state count = 0
  state hint = "First"
  state enabled = true
  action step:
    hint = count == 0 ? "Second" : ""
    count = count + 1
  view:
    column:
      button "Share" testId="button" title=(count == 0 ? "Share" : "Send") aria-description=hint press=step
      input aria-label="Name" testId="field" title="Editor" aria-description=hint
      input type="checkbox" switch bind=enabled aria-label="Daily reminder" testId="switch" aria-description=hint
      text "Guide" href="/guide" testId="link" aria-description=hint
      column role="img" aria-label="Chart" testId="image" aria-description=hint
      image "symbol:star" alt="Star" testId="star" aria-description=hint
      image "symbol:star" alt="" testId="decoration" aria-description=hint
"#,
    )
    .unwrap();
    let names = [
        "button",
        "field",
        "switch",
        "link",
        "image",
        "star",
        "decoration",
    ];
    let (mut engine, mut scene, nodes) = mount(plan, &names);
    for (step, hint) in [Some("First"), Some("Second"), None]
        .into_iter()
        .enumerate()
    {
        if step > 0 {
            assert_eq!(
                engine.post(Event::Press { node: nodes[0] }),
                Verdict::Queued
            );
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        for (&node, name) in nodes.iter().zip(names) {
            let title = match name {
                "button" => Some(if step == 0 { "Share" } else { "Send" }),
                "field" => Some("Editor"),
                _ => None,
            };
            let expected = if !cfg!(exact_advisory) {
                title.map(str::to_owned)
            } else if cfg!(exact_host_appkit) {
                let both = hint.map(|hint| format!("{}\0{hint}", title.unwrap_or_default()));
                both.or(title.map(str::to_owned))
            } else {
                hint.filter(|_| name != "decoration").map(str::to_owned)
            };
            let actual = scene
                .row::<exact_scene::AdvisoryTitle>(node)
                .map(|r| r.1.as_str());
            assert_eq!(actual, expected.as_deref(), "{name} at step {step}");
        }
    }
}

#[cfg(exact_access_options)]
#[test]
fn the_other_names_of_a_button_follow_its_description() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/input-labels.contract"
    ))
    .unwrap();
    let names = ["play", "clear", "next"];
    let (mut engine, mut scene, nodes) = mount(plan, &names);
    let hint = if cfg!(exact_host_appkit) {
        "\0Word audio"
    } else {
        "Word audio"
    };
    let first = "\u{1}Play%20pronunciation\nListen%2C%20now%3A%20100%25\n\
        %E3%82%82%E3%81%86%E4%B8%80%E5%BA%A6\n";
    for (press, labels) in [(None, first), (Some(0), "\u{1}Stop\n"), (Some(1), "")] {
        if let Some(button) = press {
            let press = Event::Press {
                node: nodes[button],
            };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        assert_eq!(row(nodes[0]), Some(format!("{hint}{labels}")));
        assert_eq!(row(nodes[1]).as_deref(), Some("\u{1}Plain%20names\n"));
        assert_eq!(row(nodes[2]), None);
    }
}

#[cfg(exact_access_options)]
#[test]
fn the_value_of_a_button_leaves_its_name_alone() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/button-value.contract"
    ))
    .unwrap();
    let (mut engine, mut scene, nodes) = mount(plan, &["edit", "meaning", "next"]);
    for (value, meaning) in [("せい", "raw"), ("なま, 100%", ""), ("", "")] {
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        // An empty value keeps its part, so that a host drops the last one.
        assert_eq!(row(nodes[0]), Some(format!("\u{1}\u{1}\u{1}{value}")));
        assert_eq!(row(nodes[1]), Some(format!("\u{1}\u{1}\u{1}{meaning}")));
        assert_eq!(row(nodes[2]), None);
        let label = scene.row::<exact_scene::Label>(nodes[0]);
        assert_eq!(label.unwrap().1, "Edit reading for 生");
        if !value.is_empty() {
            let press = Event::Press { node: nodes[0] };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[cfg(all(exact_access_options, not(exact_host_appkit)))]
#[test]
fn the_start_of_a_touch_follows_the_page() {
    let plan = contract::compile(include_str!(
        "../../../../apple/tool/tests/accessibility/activation-point.contract"
    ))
    .unwrap();
    let (mut engine, mut scene, nodes) = mount(plan, &["wave", "marker", "back", "take"]);
    for share in ["0.8", "0.25"] {
        let row = |node| {
            let row = scene.row::<exact_scene::AdvisoryTitle>(node);
            row.map(|r| r.1.to_string())
        };
        let wave = format!("\u{1}\u{1}{share} 0 0.4 0");
        assert_eq!(row(nodes[0]), Some(wave));
        assert_eq!(row(nodes[1]).as_deref(), Some("\u{1}\u{1}1 0 0 8"));
        assert_eq!(row(nodes[2]), None);
        // A plain text has its own access row, and a place that is no point leaves the middle.
        let take = (share == "0.8").then_some("\u{1}\u{1}0 0 1 0");
        assert_eq!(row(nodes[3]).as_deref(), take);
        assert!(scene.row::<exact_scene::Authored>(nodes[3]).is_some());
        if share == "0.8" {
            let press = Event::Press { node: nodes[2] };
            assert_eq!(engine.post(press), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
    }
}

#[test]
fn a_stepper_moves_by_whole_steps_and_stops_at_the_last() {
    use exact_scene::{FormControl, Text};
    let plan = contract::compile(
        r#"component Deck:
  state perDay = 10
  state log = ""
  action choose(n: number):
    perDay = n
  action commit(n: number):
    log = `${log}${n} `
  view:
    column:
      input type="range" appearance="-exact-stepper" min=5 max=32 step=5 value=perDay input=choose change=commit aria-label="New cards" aria-valuetext=`${perDay} cards` testId="deck"
      text log testId="log"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["deck", "log"]);
    let deck = scene.item(ids[0]).unwrap().node;
    assert_eq!(Kind::of(deck.kind), Some(Kind::Stepper));
    for (sent, kept, spoken) in [("15", 15., "15 cards"), ("32", 30., "30 cards")] {
        for kind in [NativeEvent::ControlInput, NativeEvent::ControlChange] {
            let event = Event::Native {
                target: Target::new(scene.header.revision, deck.node, deck.generation),
                kind,
                request: 0,
                value: sent.into(),
            };
            assert_eq!(engine.post(event), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            apply_next(&mut engine, &mut scene);
        }
        let row = scene.row::<FormControl>(deck.node).unwrap().0;
        assert_eq!((row.value, row.min, row.max, row.step), (kept, 5., 32., 5.));
        assert_eq!(scene.row::<Text>(deck.node).unwrap().1, spoken);
    }
    assert_eq!(scene.row::<Text>(ids[1]).unwrap().1, "15 30 ");
}

/// A host has no native control to read the number of a spinbutton that the app draws.
#[test]
fn an_own_spinbutton_speaks_its_text_or_its_number() {
    use exact_scene::Text;
    let plan = contract::compile(
        r#"component Order:
  state quantity = 1
  action adjust(key: string):
    quantity = key == "ArrowUp" ? quantity + 1 : quantity - 1
  view:
    column:
      column role="spinbutton" tabindex=0 keydown=adjust aria-label="Boxes" aria-valuenow=quantity aria-valuetext=(quantity == 1 ? "1 box" : "") testId="boxes":
        text "Boxes"
      column role="group" aria-valuetext="Other" testId="group":
        text "Other"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["boxes", "group"]);
    engine.install_key_receiver();
    let boxes = scene.item(ids[0]).unwrap().node;
    assert_eq!(scene.row::<Text>(boxes.node).unwrap().1, "1 box");
    assert!(scene.row::<Text>(ids[1]).is_none());
    for (key, spoken) in [("ArrowUp", "2"), ("ArrowUp", "3"), ("ArrowDown", "2")] {
        let event = Event::Native {
            target: Target::new(scene.header.revision, boxes.node, boxes.generation),
            kind: NativeEvent::Key,
            request: 0,
            value: format!("{key}\n{key}\nfalse\nfalse"),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(scene.row::<Text>(boxes.node).unwrap().1, spoken);
    }
}

#[test]
fn only_an_alert_that_asks_for_it_is_critical() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      dialog id="plain" role="alertdialog" aria-label="Delete?" testId="plain":
        text "The row goes."
        button "Cancel" commandfor="plain" command="close"
      dialog id="lost" role="alertdialog" -exact-severity="critical" aria-label="Quit?" testId="lost":
        text "The last save failed."
        button "Cancel" commandfor="lost" command="close"
"#,
    )
    .unwrap();
    let (_, scene, nodes) = mount(plan, &["plain", "lost"]);
    let critical = |node: u32| {
        let row = scene.row::<exact_scene::Authored>(node).unwrap().0;
        row.state & exact_scene::state::CRITICAL != 0
    };
    assert_eq!([0, 1].map(|i| critical(nodes[i])), [false, true]);
}

/// Bit 9 says that there is a neutral value, and bits 10 to 31 say where on the track it is.
#[test]
fn slider_neutral_value_follows_its_bounds_and_clears_without_moving_the_thumb() {
    use exact_scene::FormControl;
    let plan = contract::compile(
        r#"component Player:
  state slowest = 0.5
  state anchor = "1"
  action widen:
    slowest = 0
  action leave:
    anchor = "5"
  action clear:
    anchor = ""
  view:
    column:
      input type="range" min=slowest max=2 step=0.25 value=1.25 -exact-neutral-value=anchor aria-label="Speed" testId="speed"
      button "Widen" press=widen testId="widen"
      button "Leave" press=leave testId="leave"
      button "Clear" press=clear testId="clear"
"#,
    )
    .unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["speed", "widen", "leave", "clear"]);
    let neutral = |scene: &Snapshot| {
        let row = scene.row::<FormControl>(ids[0]).unwrap().0;
        assert_eq!((row.value, row.max, row.step), (1.25, 2., 0.25));
        assert_eq!(row.flags & 511, 4);
        let part = f64::from(row.flags >> 10) / f64::from(u32::MAX >> 10);
        (row.flags & (1 << 9) != 0).then_some((part * 1e6).round())
    };
    assert_eq!(neutral(&scene), Some(333_333.));
    for (button, expected) in [(1, Some(500_000.)), (2, Some(1_000_000.)), (3, None)] {
        assert_eq!(
            engine.post(Event::Press { node: ids[button] }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        assert_eq!(neutral(&scene), expected);
    }
}

#[test]
fn slider_value_text_follows_the_page_and_clears_without_moving_the_thumb() {
    use exact_scene::{FormControl, Text};
    let plan = contract::compile(
        r#"component Seek:
  state page = 2
  state describe = true
  action choose(n: number):
    page = n
  action clear:
    describe = false
  view:
    column:
      input type="range" min=1 max=5 step=1 value=page input=choose aria-label="Page" aria-valuetext=(describe ? `${page} of 5` : "") testId="page"
      button "Clear" press=clear testId="clear"
"#,
    ).unwrap();
    let (mut engine, mut scene, ids) = mount(plan, &["page", "clear"]);
    let page = scene.item(ids[0]).unwrap().node;
    assert_eq!(scene.row::<Text>(page.node).unwrap().1, "2 of 5");
    let choose = Event::Native {
        target: Target::new(scene.header.revision, page.node, page.generation),
        kind: NativeEvent::ControlInput,
        request: 0,
        value: "3".into(),
    };
    let clear = Event::Press { node: ids[1] };
    for (event, expected) in [(choose, Some("3 of 5")), (clear, None)] {
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        apply_next(&mut engine, &mut scene);
        let text = scene.row::<Text>(page.node).map(|r| r.1.as_str());
        assert_eq!(text, expected);
        assert_eq!(scene.row::<FormControl>(page.node).unwrap().0.value, 3.);
    }
}
