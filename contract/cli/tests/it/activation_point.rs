//! Where VoiceOver's touch starts in an element (LLP 1172.015 E3).

const RECORDING: &str = r#"component App:
  state progress = 80
  action play:
    progress = 0
  view:
    column role="button" aria-label="Recording" press=play -exact-accessibility-activation-point=`${progress}% 50%`:
      text "Waveform"
"#;

#[test]
fn only_ios_places_the_touch_of_a_screen_reader() {
    check_ios_only(RECORDING, "-exact-accessibility-activation-point");
}

fn check_ios_only(source: &str, name: &str) {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if host == "ios" {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
            continue;
        }
        let refusal = &checked.err().unwrap()[0];
        assert_eq!(refusal.span.line, 6);
        assert!(refusal.message.contains(name));
        assert!(refusal.message.ends_with("or use it in an iOS entry."));
        assert_eq!(saved.unwrap_err()[0].message, refusal.message);
        assert_eq!(built.unwrap_err()[0].message, refusal.message);
    }
}

#[test]
fn the_point_has_the_form_of_a_transform_origin() {
    let computed = "`${progress}% 50%`";
    for point in [
        "\"right 8px\"",
        "\"0 -2.5px\"",
        "\"top left\"",
        "\"bottom\"",
        "(progress > 0 ? \"80% 50%\" : \"center\")",
    ] {
        contract::compile(&RECORDING.replace(computed, point)).unwrap();
    }
    for (from, to, named) in [
        (computed, "\"0.8, 0.5\"", "such as \"80% 50%\""),
        (computed, "\"80 50\"", "is not a point"),
        (computed, "\"8px left\"", "is not a point"),
        (computed, "\"left right\"", "is not a point"),
        (computed, "\"1px 2px 0\"", "is not a point"),
        (
            computed,
            "(progress > 0 ? \"80% 50%\" : \"middle\")",
            "=\"middle\"` is not a point",
        ),
        (computed, "0.8", "string"),
        (
            "-exact-accessibility-activation-point",
            "accessibilityActivationPoint",
            "-exact-accessibility-activation-point",
        ),
    ] {
        let error = contract::compile(&RECORDING.replace(from, to))
            .unwrap_err()
            .to_string();
        assert!(error.contains(named), "{to}: {error}");
    }
}

#[test]
fn voiceover_locations_are_named_and_ios_only() {
    for (kind, native) in [
        ("drag", "accessibilityDragSourceDescriptors"),
        ("drop", "accessibilityDropPointDescriptors"),
    ] {
        let name = format!("-exact-accessibility-{kind}-points");
        let source = RECORDING
            .replace("-exact-accessibility-activation-point", &name)
            .replace(
                "`${progress}% 50%`",
                "\"5%: Insert before; right center: Insert after\"",
            );
        check_ios_only(&source, &name);
        let error = contract::compile(&source.replace(&name, native)).unwrap_err();
        assert!(error.to_string().contains(&name), "{error}");
        for bad in ["left", "left: ", "80 50: End", "top: A; nowhere: B"] {
            let error = contract::compile(
                &source.replace("5%: Insert before; right center: Insert after", bad),
            )
            .unwrap_err();
            assert!(error.to_string().contains("named point"));
        }
    }
}
