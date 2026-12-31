use super::*;

#[test]
fn seeded_each_missing_need_is_refused_by_name() {
    let views = [
        (
            "appearance",
            r##"column background-color="#ff0000":
      text "A""##,
        ),
        ("heading", r#"text "Title" role="heading""#),
        ("text_styles", r#"text "A" font-size=20"#),
        ("typography", r#"text "A" letter-spacing=2"#),
        ("button", r#"button "Save""#),
        ("field", r#"input aria-label="Name" submit=go"#),
        ("padded_fields", r#"input aria-label="Name" padding=8"#),
        (
            "spaced_fields",
            r#"input aria-label="Code" letter-spacing=2"#,
        ),
        (
            "field_input",
            r#"input aria-label="Name" value=text input=edit"#,
        ),
        (
            "field_keys",
            r#"column keydown=edit:
      text "A""#,
        ),
        ("textarea", r#"textarea aria-label="Note""#),
        (
            "growing_textarea",
            r#"textarea aria-label="Note" field-sizing="content""#,
        ),
        (
            "native_hints",
            r#"input aria-label="Code" value=text input=edit maxlength=4"#,
        ),
        ("images", r#"image "a.png" width=8 height=8"#),
        (
            "material",
            r#"column backgroundMaterial="regular":
      text "A""#,
        ),
        (
            "box_shadow",
            r#"column box-shadow="0 1px 2px black":
      text "A""#,
        ),
        (
            "transform",
            r#"column rotate="4deg":
      text "A""#,
        ),
        (
            "hover",
            r#"column hover=over:
      text "A""#,
        ),
        ("visual_effects", r#"text "A" opacity=0.6"#),
        ("test_identifiers", r#"text "A" testId="a""#),
        ("scene_content", ALERT),
        (
            "accessibility",
            r#"column role="status":
      text "A""#,
        ),
        (
            "row_recycle",
            r#"list height=200:
      for i in range(40) key=i:
        text "A""#,
        ),
        (
            "scroll",
            r#"scroll height=80:
      text "A""#,
        ),
        (
            "scroll_touch",
            r#"scroll height=80:
      button "Save""#,
        ),
        ("viewport", r#"text vp.safeAreaTop.toString()"#),
        ("fold_env", r#"text vp.keyboardHeight.toString()"#),
        (
            "clock",
            r#"column rotate=(open ? "4deg" : "0deg") transition="rotate 1s":
      text "A""#,
        ),
        ("alerts", ALERT),
        (
            "apple_backdrop",
            r#"dialog aria-label="Edit":
      ::backdrop:
        background-color="red"
      text "A""#,
        ),
        (
            "gestures",
            r#"column gesture="pan(x)":
      text "A""#,
        ),
        (
            "gesture_commits",
            r#"column gesture="long-press" longpress=go:
      text "A""#,
        ),
        (
            "layout_pan",
            r#"column pan=shift:
      text "A""#,
        ),
        (
            "command_drain",
            r#"column:
      input id="a" aria-label="A"
      button "Find" press=find"#,
        ),
        (
            "reports",
            r#"list height=200:
      for i in range(40) key=i:
        text "A""#,
        ),
        (
            "navigation",
            r#"column:
      for entry in stack(nav) key=entry.id:
        text entry.name"#,
        ),
    ];
    assert_eq!(views.map(|(method, _)| method), METHODS);
    for (method, view) in views {
        let plan = plan(view);
        let missing = refusals(host_without(method), &plan);
        assert_eq!(missing.len(), 1, "{method}: {missing:?}");
        assert_eq!(missing[0].0, method);
        let full = host_without("").emit(&plan).unwrap();
        // The message names a file that exists, and the define that the full host returns.
        for word in missing[0].1.split_whitespace() {
            if word.ends_with(".swift") {
                assert!(crate::root().join(word).is_file(), "{method}: {word}");
            } else if word.len() > 1 && !word.contains(|c: char| c.is_lowercase()) {
                let flags = &full.required_flags;
                assert!(flags.iter().any(|f| f == word), "{method}: {word}");
            }
        }
        let mut files = full.required_sources;
        assert!(files.iter().all(|file| file.is_file()), "{files:?}");
        let count = files.len();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), count, "{method} repeats a file");
    }
}

#[test]
fn seeded_a_presenter_without_its_companion_is_refused_by_name() {
    let plain = plan("text \"Ready\"");
    assert!(Host::default().emit(&plain).is_ok());
    for (host, companions) in [
        (Host::default().hover(), &["appearance", "native_hints"][..]),
        (Host::default().field_input(), &["field"]),
        (Host::default().field_keys(), &["native_hints"]),
        (Host::default().growing_textarea(), &["field", "textarea"]),
        (Host::default().padded_fields(), &["field", "native_hints"]),
        (Host::default().gestures(), &["appearance", "native_hints"]),
        (
            Host::default().gesture_commits(),
            &["appearance", "native_hints", "gestures"],
        ),
        (
            Host::default().layout_pan(),
            &["appearance", "native_hints", "transform"],
        ),
        (Host::default().scroll_touch(), &["scroll"]),
        (
            Host::default().alerts(),
            &["native_hints", "scene_content", "accessibility"],
        ),
        (
            Host::default().apple_backdrop(),
            &[
                "appearance",
                "native_hints",
                "scene_content",
                "accessibility",
                "alerts",
            ],
        ),
    ] {
        let named = refusals(host, &plain).into_iter().map(|(method, _)| method);
        assert_eq!(named.collect::<Vec<_>>(), companions);
    }
}

#[test]
fn embedded_open_find_needs_a_linked_editor() {
    for (view, remedy) in [
        (
            r#"textarea id="body" -exact-find=true aria-label="Body""#,
            "textarea()",
        ),
        (
            r#"iframe "/chapter.html" id="body" sandbox="""#,
            "standalone",
        ),
        (r#"text "Empty""#, "-exact-find"),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state target = "body"
  action search:
    openFind(target)
  view:
    column:
      button "Find" press=search
      {view}
"#
        ))
        .unwrap();
        let host = if remedy == "textarea()" {
            Host::default()
                .field()
                .button()
                .command_drain()
                .native_hints()
        } else {
            host_without("")
        };
        let error = host.emit(&plan).err().expect(remedy).to_string();
        assert!(error.contains(remedy), "{error}");
    }
}
