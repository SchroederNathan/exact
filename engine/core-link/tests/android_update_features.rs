//! An APK with signed updates lists what `plan-features.sh` answers for its plan, and an
//! installed app refuses an update whose list has a feature that its own lacks (LLP 1030.006
//! §7). The general engine admits these plans without the code that draws them, so an update
//! would open undrawn if the list named nothing new.
use std::process::Command;

/// The features that the build script asks about, without those that also read `app.json`.
fn features(view: &str) -> Vec<String> {
    let source = format!("component App:\n  state n = 1\n  action go:\n    n = 2\n  view:\n    column:\n      text \"Home\"\n      button \"Go\" press=go\n      {view}\n");
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{view}: {e}"));
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("android-update.plan");
    std::fs::write(&path, plan.encode()).unwrap();
    let script = include_str!("../../../android/hybrid/plan-features.sh");
    let queries: Vec<&str> = script
        .lines()
        .filter_map(|line| line.trim().strip_suffix(" \\"))
        .filter(|word| word.starts_with("--has-"))
        .collect();
    let run = Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .args(&queries)
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{view}: {run:?}");
    let answers = String::from_utf8(run.stdout).unwrap();
    let answers: Vec<&str> = answers.split_whitespace().collect();
    assert_eq!(answers.len(), queries.len(), "{view}");
    let linked = queries
        .iter()
        .zip(answers)
        .filter(|(_, answer)| *answer != "0");
    linked.map(|(query, _)| query.to_string()).collect()
}

#[test]
fn an_update_lists_each_feature_that_its_apk_would_leave_undrawn() {
    let own = features("text \"More\"");
    for (view, feature) in [
        ("box width=40 height=40 box-shadow=\"0 2px 4px #000000\"", "--has-box-shadows"),
        ("box width=40 height=40 border-width=2 border-style=\"dashed\" border-color=\"#000000\"", "--has-border-patterns"),
        ("button \"b\" press=go -exact-hit-slop=\"10px\"", "--has-hit-slop"),
        ("box width=40 height=40 filter=\"blur(4px)\"", "--has-image-blur"),
        ("button \"b\" press=go -exact-press-opacity=0.5", "--has-press-feedback"),
        ("box width=40 height=40:\n        :hover:\n          opacity=0.5", "--has-hover-look"),
        ("text \"b\" text-decoration=\"underline\"", "--has-text-decoration"),
        ("text \"b\" text-box-trim=\"trim-both\"", "--has-text-box"),
        ("text \"b\" letter-spacing=3", "--has-font-typography"),
        ("text:\n        text \"a\"\n        text \"b\" padding-left=8", "--has-paragraphs"),
        ("text \"b\" user-select=\"text\"", "--has-text-selection"),
        ("button \"b\" press=go contextmenu=go", "--has-context-menus"),
        ("text \"**b**\" markup=\"markdown\"", "--has-markdown"),
    ] {
        assert!(!own.iter().any(|name| name == feature), "{feature}");
        assert!(features(view).iter().any(|name| name == feature), "{view}");
    }
}
