//! Offer other buttons' presses on an element (LLP 1114.008).

const PLAYER: &str = r#"component App:
  state playing = false
  action play:
    playing = !playing
  view:
    column:
      text "Example sentence" aria-actions="listen"
      button "Listen" id="listen" press=play
      text (playing ? "Playing" : "Paused")
"#;

#[test]
fn hosts_without_element_actions_refuse_the_attribute() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, PLAYER).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, PLAYER);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if host != "tvos" {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
            continue;
        }
        let refusal = &checked.err().unwrap()[0];
        assert_eq!(refusal.span.line, 7);
        assert!(
            refusal.message.contains("Remove `aria-actions`"),
            "{refusal}"
        );
        assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        assert_eq!(built.unwrap_err()[0].message, refusal.message);
    }
}

/// GTK tells AT-SPI only of the click of a button.
#[test]
fn linux_refuses_actions_on_an_element_that_is_pressed() {
    let path = std::path::Path::new("app.contract");
    let listen = r#"text "Example sentence" aria-actions"#;
    for (element, refused) in [
        (r#"button "Example sentence" press=play aria-actions"#, true),
        (r#"link "Example sentence" href="/" aria-actions"#, true),
        (
            r#"view role="option" aria-label="Example" press=play aria-actions"#,
            true,
        ),
        // A `summary` is the button that opens its `details`.
        (
            "details open=playing toggle=play:\n        summary \"More\" aria-actions",
            true,
        ),
        (
            r#"view role="option" aria-label="Example" tabindex=0 aria-actions"#,
            false,
        ),
        (
            r#"view role="spinbutton" aria-label="Speed" aria-valuenow=1 aria-actions"#,
            false,
        ),
    ] {
        let source = PLAYER.replace(listen, element);
        assert_ne!(source, PLAYER);
        let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
        for host in ["linux", "windows"] {
            for map in [Some(&map), None] {
                let checked = contract::check_plan_target(&plan, host, map, path);
                if !refused || host == "windows" {
                    checked.unwrap_or_else(|e| panic!("{host}: {element}: {}", e[0]));
                    continue;
                }
                let refusal = &checked.unwrap_err()[0];
                assert!(
                    refusal.message.contains("Move `aria-actions` to a `text`"),
                    "{refusal}"
                );
                let line = 7 + element.matches('\n').count() as u32;
                assert!(map.is_none() || refusal.span.line == line);
            }
        }
    }
}

#[test]
fn every_named_button_presses_and_shares_the_component_and_row() {
    let rows = r#"component App:
  state plays = 0
  action play:
    plays = plays + 1
  view:
    column:
      for label in ["a", "b"] key=label:
        Row(label=label)
      for label in ["c", "d"] key=label:
        view:
          text label aria-actions="listen share"
          if label == "c":
            button "Listen" id="listen" press=play
          else:
            button "Listen again" id="listen" press=play
          button "Share" id="share" press=play
component Row(label: string):
  state plays = 0
  action play:
    plays = plays + 1
  view:
    column:
      text label aria-actions="play"
      button "Play" id="play" press=play
"#;
    contract::compile(rows).unwrap();
    contract::compile(&PLAYER.replace(
        "text \"Example sentence\"",
        "view role=\"spinbutton\" aria-label=\"Speed\" aria-valuenow=1",
    ))
    .unwrap();

    let button = "button \"Listen\" id=\"listen\" press=play";
    for (from, to, says) in [
        ("=\"listen\"\n", "=\"other\"\n", "names `other`"),
        ("=\"listen\"\n", "=\"\"\n", "one or more literal button ids"),
        (
            "aria-actions=\"listen\"",
            "aria-actions=(playing ? \"listen\" : \"listen\")",
            "one or more literal button ids",
        ),
        (button, "button \"Listen\" id=\"listen\"", "names `listen`"),
        (button, "text \"Listen\" id=\"listen\"", "names `listen`"),
        (
            button,
            "button \"A\" id=\"listen\" press=play\n      button \"B\" id=\"listen\" press=play",
            "two buttons",
        ),
        (
            button,
            "for label in [\"a\", \"b\"] key=label:\n        button label id=\"listen\" press=play",
            "share the row",
        ),
        (
            "text \"Example sentence\"",
            "column",
            "does not stop on this element",
        ),
    ] {
        let source = PLAYER.replacen(from, to, 1);
        assert_ne!(source, PLAYER, "{from}");
        let error = contract::compile(&source).unwrap_err().to_string();
        assert!(error.contains(says), "{to}: {error}");
    }
}

#[test]
fn actions_need_a_reachable_owner() {
    let nested = |parent: &str| {
        PLAYER.replace(
            "text \"Example sentence\"",
            &format!("{parent}:\n        text \"Example sentence\""),
        )
    };
    for parent in [
        r#"view role="button" aria-label="Play" press=play"#,
        r#"view role="group" a11y-merge=true"#,
        r#"view aria-hidden="true""#,
        r#"view role="switch" aria-label="Player" aria-checked="false""#,
        r#"view role="img" aria-label="Player""#,
        r#"view role="tab" aria-label="Play""#,
        r#"view role="checkbox" aria-label="Play""#,
        r#"view role=(playing ? "button" : "link") aria-label="Play" press=play"#,
    ] {
        let Err(error) = contract::compile(&nested(parent)) else {
            panic!("accepted actions under {parent}");
        };
        let error = error.to_string();
        assert!(error.contains("Move `aria-actions`"), "{parent}: {error}");
    }
    contract::compile(&nested(r#"view role="group" aria-label="Player""#)).unwrap();
    contract::compile(&nested("view aria-hidden=playing")).unwrap();
    contract::compile(&nested(
        r#"view role=(playing ? "button" : "group") aria-label="Play""#,
    ))
    .unwrap();
    let hidden_box = PLAYER.replace(r#"text "Example sentence""#, r#"column aria-hidden="true""#);
    let error = contract::compile(&hidden_box).unwrap_err().to_string();
    assert!(error.contains("does not stop on this element"), "{error}");
    contract::compile(&nested(r#"view role="group" a11y-merge=true"#).replace(
        "text \"Example sentence\"",
        "text \"Summary\"\n        button \"Read\" press=play",
    ))
    .unwrap();
    for parent in [
        r#"view role="button" aria-label="Play" press=play"#,
        r#"view role="group" a11y-merge=true"#,
    ] {
        let source = nested(parent)
            .replace(" aria-actions=\"listen\"", "")
            .replace(parent, &format!("{parent} aria-actions=\"listen\""));
        contract::compile(&source).unwrap();
    }
}
