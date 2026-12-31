use super::*;

const NATIVE: &str = "exact_canvas_post_native";
const CANVAS_HEADER: &str = include_str!("../../../include/Canvas.h");
const COMMON_HEADER: &str = include_str!("../../../include/Session.h");
const NATIVE_SWIFT: &str = include_str!("../../../swift/NativeInput.swift");
const FIELD_SWIFT: &str = include_str!("../../../swift/Field.swift");

fn check_ordinary(header: &str, swift: &str) -> Result<(), &'static str> {
    // Session.h declares a general native door, not a field observation producer.
    // Canvas uses its own native door with a focus or blur event kind.
    if header.contains(NATIVE) || swift.contains(NATIVE) {
        return Err("an ordinary field selects the Canvas focus entry");
    }
    if [header, swift].iter().any(|text| {
        [
            "_post_composition",
            "_report_composition",
            "_post_focus",
            "_report_focus",
        ]
        .iter()
        .any(|entry| text.contains(entry))
    }) {
        return Err("an ordinary field selects a composition or focus observation entry");
    }
    Ok(())
}

const FIELD_APP: &str = r#"component App
  state text = ""
  action edit(value: string)
    text = value
  action focused
    text = "focus"
  action blurred
    text = "blur"
  view
    column
"#;

#[test]
fn maxlength_selects_the_uikit_edit_policy() {
    for (attribute, limited) in [("", false), ("maxlength=4", true)] {
        let plan = contract::compile(&format!(
            r#"{FIELD_APP}      input value=text input=edit {attribute} aria-label="Draft""#
        ))
        .unwrap();
        assert_eq!(crate::selection::field_length(&plan), limited);
        assert_eq!(crate::selection::native_hints(&plan), limited);
    }
}

#[test]
fn uikit_field_listeners_use_the_shared_native_input_entry() {
    use exact_plan::EventKind::{Blur, Focus};
    let canvas = include_str!("../../../canvas/swift/ResidentCanvas.swift");
    assert!(CANVAS_HEADER.contains(&format!(
        "bool {NATIVE}(void *, const ExactSceneTarget *, const ExactShownIdentity *"
    )));
    assert!(canvas.contains(&format!("let exact_session_native = {NATIVE}")));
    assert!(NATIVE_SWIFT.contains("exact_session_native("));
    assert!(FIELD_SWIFT.contains("textInputFocus(input, focused: true)"));
    assert!(FIELD_SWIFT.contains("endTextInputFocus(UInt32(clamping: field.tag), field)"));
    assert!(FIELD_SWIFT.contains("endTextInputFocus(id, input)"));
    assert!(FIELD_SWIFT.contains("textInputFocus(input, focused: false)"));
    let marked =
        contract::compile(include_str!("../../tests/fields/composition.contract")).unwrap();
    let mut sources = Vec::new();
    assert!(add_composition_sources(&mut sources, &marked, false));
    assert!(sources.iter().any(|p| p.ends_with("MarkedInput.swift")));
    assert!(sources.iter().any(|p| p.ends_with("CompositionEnd.swift")));
    for (from, start) in [("compositionend=", false), ("compositionstart=", true)] {
        let source = include_str!("../../tests/fields/composition.contract");
        let plan = contract::compile(&source.replace("compositionend=", from)).unwrap();
        let mut sources = Vec::new();
        assert!(add_composition_sources(&mut sources, &plan, false));
        for (name, links) in [
            ("CompositionEnd.swift", true),
            ("CompositionStart.swift", start),
        ] {
            let linked = sources.iter().any(|path| path.ends_with(name));
            assert_eq!(linked, links, "{name} for {from}");
        }
    }
    let mut count = 0;
    for (handlers, focus) in [
        ("input=edit", false),
        ("change=edit", false),
        ("input=edit change=edit", false),
        ("type=\"password\" input=edit", false),
        ("input=edit focus=focused blur=blurred", true),
        (
            "input=edit aria-label=\"Draft\"\n      input change=edit",
            false,
        ),
    ] {
        for image in [false, true] {
            let mut source =
                format!("{FIELD_APP}      input value=text {handlers} aria-label=\"Field\"\n");
            if image {
                source.push_str("      image \"assets/sample.png\" aria-label=\"Picture\"\n");
            }
            let plan = contract::compile(&source).unwrap();
            let field = crate::selection::native(&plan, "Field");
            let companion = crate::selection::native(&plan, "Image");
            assert!(field);
            assert!(!crate::selection::marked_input(&plan));
            assert!(!crate::selection::composition(&plan));
            assert_eq!(companion, image);
            assert_eq!(crate::selection::field_handles(&plan, Focus), focus);
            assert_eq!(crate::selection::field_handles(&plan, Blur), focus);
            let mut sources = Vec::new();
            add_event_sources(&mut sources, &plan, field, false, false);
            for name in ["FieldEvents.swift", "NativeInput.swift"] {
                assert_eq!(
                    sources.iter().any(|path| path.ends_with(name)),
                    focus,
                    "{handlers}"
                );
            }
            assert!(crate::selection::kind_refusals(&plan, false).is_empty());
            assert!(crate::selection::style_refusals(&plan).is_empty());
            crate::recorded_canvas::check_plan(&plan).unwrap();

            for (development, clock) in [(false, false), (true, false), (false, true), (true, true)]
            {
                let ((mut header, mut swift), _) =
                    crate::selection::swift_registry(&plan.encode()).unwrap();
                header.insert_str(0, COMMON_HEADER);
                let selected =
                    CapturedInputs::for_plan(&plan, clock, false, companion, false).unwrap();
                selected.emit(
                    &mut header,
                    &mut swift,
                    LinkSelection {
                        native: crate::selection::native_hints(&plan)
                            || crate::selection::field_policy(&plan),
                        development,
                        companion,
                        ..Default::default()
                    },
                );
                if companion {
                    let (image_header, image_swift) =
                        super::super::images::image_api(false, false).unwrap();
                    header += &image_header;
                    swift += &image_swift;
                }
                emit_field_entries(
                    &mut Vec::new(),
                    &mut header,
                    &mut swift,
                    FieldEntries {
                        selected: Some(selected),
                        companion,
                        completion: crate::selection::field_completion(&plan),
                        secure: crate::selection::secure_field_text(&plan),
                        shown: selected.shown,
                        ..Default::default()
                    },
                );
                let prefix = CapturedInputs::publisher(companion);
                if focus {
                    assert!(swift.contains(&format!("let exact_session_native = {prefix}native")));
                }
                assert!(header.contains(&format!("{prefix}text(")));
                assert!(swift.contains(&format!("let exact_session_text = {prefix}text")));
                assert!(swift.contains("func postFieldText"));
                let completion = handlers == "input=edit change=edit" && !companion;
                assert_eq!(
                    header.contains("exact_clock_shown_field_completed"),
                    completion
                );
                assert_eq!(
                    swift.contains("func postFieldCompletion("),
                    completion && !clock
                );
                assert_eq!(
                    header.contains("exact_clock_shown_field_verdict"),
                    completion && clock
                );
                assert_eq!(swift.contains("func readFieldCompletion("), completion);
                check_ordinary(&header, &swift).unwrap_or_else(|reason| {
                    panic!("{handlers}, image={image}, development={development}: {reason}")
                });
                count += 1;
            }
        }
    }
    assert_eq!(count, 48);
    for field in ["input", "textarea"] {
        for handler in ["focus=focused", "blur=blurred"] {
            let plan = contract::compile(&format!(
                "{FIELD_APP}      {field} {handler} aria-label=\"Field\"\n"
            ))
            .unwrap();
            let mut sources = Vec::new();
            add_event_sources(&mut sources, &plan, true, false, true);
            assert!(crate::selection::field_policy(&plan));
            assert_eq!(
                sources
                    .iter()
                    .filter(|s| s.ends_with("NativeInput.swift"))
                    .count(),
                1
            );
            assert!(sources.iter().any(|s| s.ends_with("FieldEvents.swift")));
        }
    }
    let refused = Err("an ordinary field selects the Canvas focus entry");
    assert_eq!(check_ordinary(CANVAS_HEADER, ""), refused);
    assert_eq!(check_ordinary("", canvas), refused);
}

#[test]
fn composition_links_only_for_an_input_record_on_the_editor() {
    for (handler, expected) in [("edit", false), ("read", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state text = ""
  action edit(value: string):
    text = value
  action read(value: string, e: InputEvent):
    text = value
  action moved(e: InputEvent):
    text = e.value
  view:
    input value=text input={handler} selectionchange=moved aria-label="Word"
"#
        ))
        .unwrap();
        let mut sources = Vec::new();
        assert_eq!(
            add_composition_sources(&mut sources, &plan, false),
            expected
        );
        assert_eq!(sources.len(), usize::from(expected));
        assert!(sources.iter().all(|p| p.ends_with("MarkedInput.swift")));
    }
}

#[test]
fn only_a_field_that_can_refuse_an_edit_inserts_its_own_paste() {
    for (attributes, refuses) in [
        ("value=text input=edit", false),
        ("value=text input=edit readonly=false", false),
        ("value=\"Fixed\"", false),
        ("value=text", true),
        ("value=text input=edit readonly=true", true),
        ("value=text input=edit readonly=locked", true),
    ] {
        let source = format!(
            "component App\n  state text = \"\"\n  state locked = false\n  action edit(value: string)\n    text = value\n    locked = true\n  view\n    input {attributes} aria-label=\"Field\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            crate::selection::field_refuses(&plan),
            refuses,
            "{attributes}"
        );
    }
}

#[test]
fn search_controls_link_only_with_their_header() {
    use crate::build::{
        core_product::{Own, Selected},
        BuildAction,
    };
    let search = r#"routes nav:
  home "/"
component App:
  state scope = "all"
  action choose(value: string):
    scope = value
  view:
    main width="100%" height="100%":
      header:
        input id="q" type="search" aria-label="Find"
        select value=scope change=choose aria-controls="q" aria-label="Scope" toolbarPlacement="search":
          option "All" value="all"
"#;
    let plain = search.replace(" toolbarPlacement=\"search\"", "");
    let button = search.split("        select").next().unwrap().to_owned()
        + "        button \"All\" aria-pressed=true aria-controls=\"q\" toolbarPlacement=\"search\" press=choose(\"all\")\n";
    let tokens = search
        .replace(
            "action choose(value: string):",
            "action choose(ids: string[]):",
        )
        .replace("scope = value", "scope = ids.join(\",\")")
        .replace("select value=scope", "select multiple")
        .replace("option \"All\"", "option \"All\" selected=true");
    let dir = tempfile::tempdir().unwrap();
    for (kind, text) in [("range", false), ("date", false), ("search", true)] {
        let value = if kind == "date" { "2026-01-01" } else { "1" };
        let source = format!(
            r#"{tokens}      input type="{kind}" list="items" aria-label="Choice"
      datalist id="items":
        option value="{value}"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let product = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let mut sources = Vec::new();
        let mut hooks = crate::build::swift_link::select_opt_in_hosts(
            &plan,
            dir.path(),
            false,
            false,
            false,
            &mut sources,
            &product,
        )
        .unwrap();
        hooks.owner = crate::build::swift_hooks::owner_policy(&plan);
        hooks.select_editors(true, true, &mut sources);
        assert!(sources.iter().any(|p| p.ends_with("SearchTokens.swift")));
        assert!(sources.iter().any(|p| p.ends_with("Suggestions.swift")));
        assert_eq!(
            sources
                .iter()
                .any(|p| p.ends_with("TokenSuggestions.swift")),
            text,
            "{kind}"
        );
    }
    for (source, placed, select, multiple) in [
        (search, true, true, false),
        (&tokens, true, true, true),
        (&plain, false, true, false),
        (&button, true, false, false),
    ] {
        let plan = contract::compile(source).unwrap();
        let mut product = Selected::of(&BuildAction::LinkOwn(Own::Core));
        product
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        let popup = select && !placed;
        assert_eq!(product.config.uikit.button_metrics, popup, "{source}");
        let mut registry = String::new();
        crate::build::button_metrics::emit_snapshots(&plan, &mut Vec::new(), &mut registry);
        assert_eq!(registry.contains("setPopupTitle"), popup, "{source}");
        let mut hooks = crate::build::swift_hooks::SwiftHooks {
            owner: crate::build::swift_hooks::owner_policy(&plan),
            select_control: select,
            field: true,
            window_host: true,
            ..Default::default()
        };
        let mut sources = vec![];
        hooks.select_editors(crate::selection::header_search(&plan), true, &mut sources);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("SearchControls.swift")),
            placed
        );
        assert_eq!(links.contains("func syncSearchControls("), !placed);
        for file in ["SearchFilters.swift", "SearchTokens.swift"] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(file)),
                multiple,
                "{file}"
            );
        }
        assert_eq!(links.contains("inlineSearchTokens("), multiple);
        for file in [
            "SearchOptions.swift",
            "SearchSegments.swift",
            "HeaderScopes.swift",
        ] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(file)),
                placed && select,
                "{file}"
            );
        }
        assert_eq!(links.contains("func deliverSelectValue("), select);
        assert_eq!(
            links.contains("SearchSegments)?.removeOptions()"),
            placed && select
        );
    }
}
