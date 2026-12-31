//! An app is copied from a presenter, or links one, with the video player only if it has a video.
use super::super::{api, app_code::app_code_host, compile, presenter};
use std::{fs, path::Path};

const CLIP: &str = "      video \"assets/clip.mp4\" width=320 height=180\n";
const PLAYER: (&str, &str) = (api::videos::PART, api::videos::REPAIR);
const HELLO: &str = "component App:\n  view:\n    column:\n      text \"Hello\"\n";
const NOTES: &str = r#"{"app":{"id":"dev.example.notes","name":"Notes"}}"#;

fn repository(file: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    fs::read_to_string(root.join(file)).unwrap()
}

/// Compiles the app as it is and with a video before the line that has `place`.
fn both(files: &[(&str, &str)], place: &str, check: impl Fn(&api::App, &exact_plan::Plan, bool)) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/clip.mp4"), "clip").unwrap();
    for (file, text) in files {
        fs::write(root.join(file), text).unwrap();
    }
    let source = fs::read_to_string(root.join("app.contract")).unwrap();
    let line = source.lines().find(|line| line.contains(place)).unwrap();
    let indent = &line[..line.len() - line.trim_start().len()];
    let clip = format!("{indent}{}{line}", CLIP.trim_start());
    for (video, source) in [
        (false, source.clone()),
        (true, source.replacen(line, &clip, 1)),
    ] {
        fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(root, false, None).unwrap();
        check(&app, &plan, video);
    }
}

#[test]
fn seeded_an_app_asks_its_presenter_for_the_player_only_for_a_video() {
    let trip = "host/linux/trials/gtk/departure";
    let [trip, manifest, placement] = ["app.contract", "app.json", "activities.contract"]
        .map(|file| repository(&format!("{trip}/{file}")));
    let trip = [
        ("app.contract", trip.as_str()),
        ("app.json", &manifest),
        ("activities.contract", &placement),
    ];
    let [demo, manifest] =
        ["app.contract", "app.json"].map(|file| repository(&format!("apps/sdui-demo/{file}")));
    let demo = [("app.contract", demo.as_str()), ("app.json", &manifest)];
    let hello = [("app.contract", HELLO), ("app.json", NOTES)];
    for (files, place, signed, wanted) in [
        (&hello[..], "Hello", true, "exact-linux-updates"),
        (
            &trip,
            "Mountain View\" font",
            false,
            "exact-linux-activities",
        ),
        (&demo, "header:", false, "exact-linux-regions"),
    ] {
        both(files, place, |app, plan, video| {
            let (runner, _, needs) = presenter(app, plan, signed);
            assert_eq!(runner, wanted);
            assert_eq!(needs.contains(&PLAYER), video, "{runner}");
        });
    }
}

#[test]
fn seeded_app_code_beside_activities_links_the_player_only_for_a_video() {
    let read = "  resource words = greeting() as shape string\n  view:\n";
    let trip = repository("host/linux/trials/gtk/departure/app.contract")
        .replacen("  view:\n", read, 1)
        .replacen("text \"Mountain View\"", "text words", 1);
    let code = "#include \"exact_types.h\"\ntypedef struct { int unused; } App;\nstatic void greeting(App *a, exact_call *c) { exact_answer_greeting(c, exact_str_lit(\"C\")); }\nEXACT_EXPORT(App, greeting);\n";
    let files = [
        ("app.contract", trip.as_str()),
        (
            "app.json",
            &repository("host/linux/trials/gtk/departure/app.json"),
        ),
        (
            "activities.contract",
            &repository("host/linux/trials/gtk/departure/activities.contract"),
        ),
        ("app.c", code),
    ];
    both(&files, "text words", |app, plan, video| {
        let (features, _) = app_code_host(app, plan, false).unwrap();
        assert!(features.contains(&"activities"), "{features:?}");
        assert_eq!(features.contains(&"videos"), video, "{features:?}");
    });
}
