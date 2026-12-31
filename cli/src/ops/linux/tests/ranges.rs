//! An app is copied from a presenter, or links one, that paints `decorations` only if it has some.
use super::super::{api, app_code::app_code_host, compile, feature, presenter};
use std::{fs, path::Path};

const RANGES: (&str, &str) = (api::DECORATIONS, api::DECORATIONS_REPAIR);

/// Compiles the app as it is and with `decorations`.
fn both(files: &[(&str, &str)], check: impl Fn(&api::App, &exact_plan::Plan, bool)) {
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in files {
        fs::write(dir.path().join(file), text).unwrap();
    }
    let source = fs::read_to_string(dir.path().join("app.contract")).unwrap();
    for (ranges, source) in [
        (false, source.clone()),
        (true, super::with(&source, "ranges")),
    ] {
        fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(dir.path(), false, None).unwrap();
        check(&app, &plan, ranges);
    }
}

fn trip(change: impl Fn(String) -> String, check: impl Fn(&api::App, &exact_plan::Plan, bool)) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../host/linux/trials/gtk/departure");
    let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
    let code = "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { exact_answer_greeting(c, exact_str_lit(\"C\")); }\nEXACT_EXPORT(App, greeting);\n";
    let source = change(read("app.contract"));
    let (json, placement) = (read("app.json"), read("activities.contract"));
    let mut files = vec![
        ("app.contract", source.as_str()),
        ("app.json", &json),
        ("activities.contract", &placement),
    ];
    if source.contains("greeting()") {
        files.push(("app.c", code));
    }
    both(&files, check);
}

#[test]
fn seeded_an_app_asks_its_presenter_to_paint_ranges_only_for_decorations() {
    // With the uniform renderer the build links the presenter with this feature.
    assert_eq!(feature(&RANGES), "field-decorations");
    trip(
        |source| source,
        |app, plan, ranges| {
            let (runner, _, needs) = presenter(app, plan, false);
            assert_eq!(runner, "exact-linux-activities");
            assert_eq!(needs.contains(&RANGES), ranges);
            // An app with signed updates opens in the update presenter, which has the same part.
            let (runner, _, needs) = presenter(app, plan, true);
            assert_eq!(runner, api::Provider::Live.runner());
            assert_eq!(needs.contains(&RANGES), ranges);
        },
    );
}

#[test]
fn seeded_app_code_beside_activities_links_the_ranges_only_for_decorations() {
    let read = "  resource words = greeting() as shape string\n  view:\n";
    trip(
        |source| {
            source.replacen("  view:\n", read, 1).replacen(
                "text \"Mountain View\"",
                "text words",
                1,
            )
        },
        |app, plan, ranges| {
            let (features, _) = app_code_host(app, plan, false).unwrap();
            assert!(features.contains(&"activities"), "{features:?}");
            assert_eq!(
                features.contains(&"field-decorations"),
                ranges,
                "{features:?}"
            );
        },
    );
}
