#[test]
fn only_apple_hosts_take_face_options() {
    let marker = exact_plan::code_links::FACE_OPTIONS;
    for (name, attribute) in [
        ("font_variant_caps", r#"font-variant-caps="small-caps""#),
        ("symbol_variant", r#"-exact-symbol-variant="fill""#),
        ("allows_tightening", "-exact-allows-tightening=true"),
    ] {
        let page = |attribute: &str| {
            let source = format!(
                "component App:\n  view:\n    column:\n      text \"Read Later\" {attribute}\n"
            );
            contract::compile(&source).unwrap()
        };
        let plan = page(attribute);
        for (plan, linked) in [(&plan, true), (&page(""), false)] {
            for product in [
                exact_core_link::emit_uikit(plan, false, false, true, false),
                exact_core_link::emit_appkit(plan, false, false, true, false),
            ] {
                assert_eq!(product.unwrap().contains(marker), linked, "{name}");
            }
        }
        for refusal in [
            exact_core_link::emit_android(&plan)
                .unwrap_err()
                .to_string(),
            exact_core_link::emit(&plan).unwrap_err().to_string(),
        ] {
            assert!(refusal.contains(&format!("style.{name}")), "{refusal}");
        }
    }
}

/// The text of a Mac app has one size, so only UIKit's product limits it.
#[test]
fn only_uikit_links_a_text_size_limit() {
    let marker = exact_plan::code_links::TEXT_SIZE_LIMIT;
    let page = |attribute: &str| {
        let source =
            format!("component App:\n  view:\n    column font-size=16:\n      row {attribute}:\n        button \"1x\"\n");
        contract::compile(&source).unwrap()
    };
    let plan = page(r#"-exact-max-text-size="xxx-large""#);
    let uikit = |plan| exact_core_link::emit_uikit(plan, false, false, true, false).unwrap();
    let linked = uikit(&plan);
    let plain = uikit(&page(""));
    for link in [marker, "BODY_READERS"] {
        assert!(linked.contains(link), "{link}");
        assert!(!plain.contains(link), "{link}");
    }
    let mac = exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
    assert!(!mac.contains(marker));
    assert!(!mac.contains("BODY_READERS"));
    for refusal in [
        exact_core_link::emit_android(&plan)
            .unwrap_err()
            .to_string(),
        exact_core_link::emit(&plan).unwrap_err().to_string(),
    ] {
        assert!(refusal.contains("style.max_text_size"), "{refusal}");
    }
}

#[test]
fn symbol_replacement_is_an_apple_image_effect() {
    let plan = |face: &str| {
        contract::compile(&format!(
            r#"component App:
  state playing = false
  action toggle:
    playing = !playing
  view:
    button press=toggle aria-label=(playing ? "Pause" : "Play"):
      {face}
"#
        ))
        .unwrap()
    };
    let image = r#"image (playing ? "symbol:pause-fill" : "symbol:play-fill") -exact-symbol-effect="replace""#;
    let play = plan(image);
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        let linked = emit(&play, true, true, true, true).unwrap();
        assert!(linked.contains("symbol_replace(1)"));
        for face in [
            image.replace("replace", "bounce"),
            r#"text "Play" -exact-symbol-effect="replace""#.into(),
        ] {
            let error = emit(&plan(&face), true, true, true, true).unwrap_err();
            assert!(error.to_string().contains("style.symbol_effect"), "{error}");
        }
    }
    assert!(exact_core_link::emit_android(&play)
        .unwrap_err()
        .to_string()
        .contains("style.symbol_effect"));
}

#[test]
fn variable_symbols_take_literals_and_live_values_only_on_apple_images() {
    let plan = |node: &str, value: &str| {
        contract::compile(&format!(
            "component App:\n  state level = 0\n  view:\n    {node} -exact-symbol-value={value}\n"
        ))
        .unwrap()
    };
    let wifi = r#"image "symbol:sf/wifi" alt="Wi-Fi""#;
    let live = plan(wifi, "level");
    for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
        let linked = emit(&live, true, true, true, true).unwrap();
        assert!(!linked.contains("parse_scalar_open"));
        for value in ["0", "0.5", "1", r#""none""#] {
            let linked = emit(&plan(wifi, value), true, true, true, true).unwrap();
            assert!(linked.contains("symbol_value("), "{value}");
        }
        let error = emit(&plan(r#"text "Wi-Fi""#, "1"), true, true, true, true).unwrap_err();
        assert!(error.to_string().contains("style.symbol_value"), "{error}");
    }
    let error = exact_core_link::emit_android(&live).unwrap_err();
    assert!(error.to_string().contains("style.symbol_value"), "{error}");
}

#[test]
fn numeric_transition_selects_only_the_apple_text_reader() {
    let page = |style: &str| {
        contract::compile(&format!(
            "component App:\n  view:\n    text \"99\" {style}\n"
        ))
        .unwrap()
    };
    let plan = page(r#"-exact-content-transition="numeric-countdown""#);
    for (plan, expected) in [(&plan, true), (&page(""), false)] {
        let archive = exact_core_link::archive_code(plan);
        assert_eq!(
            archive.links(exact_plan::code_links::NUMERALS),
            expected,
            "{archive}"
        );
        for product in [
            exact_core_link::emit_uikit(plan, false, false, true, false),
            exact_core_link::emit_appkit(plan, false, false, true, false),
        ] {
            assert_eq!(
                product.unwrap().contains(exact_plan::code_links::NUMERALS),
                expected
            );
        }
    }
    for refusal in [
        exact_core_link::emit_android(&plan)
            .unwrap_err()
            .to_string(),
        exact_core_link::emit(&plan).unwrap_err().to_string(),
    ] {
        assert!(refusal.contains("style.content_transition"), "{refusal}");
    }
}

#[test]
fn scaled_fonts_link_the_reader_only_where_a_size_can_use_it() {
    for (size, scaled) in [
        (r#""-exact-headline""#, false),
        (r#""-exact-scaled(21px, -exact-headline)""#, true),
        (r#"(on ? 14 : "-exact-scaled(20px, -exact-title2)")"#, true),
    ] {
        let page = format!(
            "component App:\n  state on = true\n  view:\n    text \"Station\" font-size={size}\n"
        );
        let plan = contract::compile(&page).unwrap();
        for product in [
            exact_core_link::emit_uikit(&plan, false, false, true, false),
            exact_core_link::emit_appkit(&plan, false, false, true, false),
        ] {
            let links = product.unwrap();
            assert_eq!(links.contains("SCALED_STYLES"), scaled, "{size}");
            assert_eq!(links.contains("ScaledFont("), scaled, "{size}");
        }
        if scaled {
            for refusal in [
                exact_core_link::emit_android(&plan),
                exact_core_link::emit(&plan),
            ] {
                assert!(refusal.unwrap_err().contains("-exact-scaled"));
            }
        }
    }
}

#[test]
fn symbol_modes_are_apple_image_styles() {
    for (property, values) in [
        ("symbol-variable-value-mode", &["color", "draw"][..]),
        (
            "symbol-color-rendering-mode",
            &["flat", "gradient", "preferred"][..],
        ),
    ] {
        let field = property.replace('-', "_");
        for (index, value) in values.iter().enumerate() {
            let plan = contract::compile(&format!(
                "component App:\n  view:\n    image \"symbol:star\" -exact-{property}=\"{value}\"\n"
            ))
            .unwrap();
            for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
                let linked = emit(&plan, true, true, true, true).unwrap();
                assert!(linked.contains(&format!("{field}({})", index + 1)));
            }
            for emit in [exact_core_link::emit_android, exact_core_link::emit] {
                let error = emit(&plan).unwrap_err().to_string();
                assert!(error.contains(&format!("style.{field}")), "{error}");
            }
        }
    }
}
