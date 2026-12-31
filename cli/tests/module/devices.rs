use super::*;

#[test]
fn live_watch_pulse() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = app.join("app.json");
    fs::write(&manifest, r#"{
      "app":{"id":"org.example.workout","name":"Workout"},
      "grants":["device.health-read","device.workout-processing"],
      "apple":{"permissions":{"NSHealthShareUsageDescription":"Show heart rate during your workout."}},
      "watch":{"source":"watch.contract","component":"Workout"}
    }"#).unwrap();
    let run = |args: &str| {
        exact_cli::run(
            &args
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>(),
            app,
        )
    };
    for module in ["watch-pulse", "watch-workout"] {
        let result = run(&format!("module install {module}"));
        assert_eq!(result.verdict, Verdict::Pass, "{result:?}");
    }
    let guide = include_str!("../../../modules/AUTHORING.md");
    for (file, source) in [
        (
            "watch.contract",
            include_str!("../../../modules/schema/src/local/install/watch-workout/watch.contract"),
        ),
        (
            "app.contract",
            include_str!("../../../modules/schema/src/local/install/watch-pulse/app.contract"),
        ),
    ] {
        assert!(guide.contains(source), "{file}");
        fs::write(app.join(file), source).unwrap();
    }
    let check = || run("check ios --strict");
    let result = check();
    assert_eq!(result.verdict, Verdict::Pass, "{result:?}");
    let wrong_host = run("check android --strict");
    assert!(
        wrong_host
            .findings
            .iter()
            .any(|f| f.message.contains("watch-pulse")),
        "{wrong_host:?}"
    );
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    doc["watch"]["sync"] = serde_json::json!({"state":["saved"]});
    fs::write(manifest, doc.to_string()).unwrap();
    let conflict = check();
    assert!(
        conflict
            .findings
            .iter()
            .any(|f| f.message.contains("watch.sync") && f.message.contains("WatchConnectivity")),
        "{conflict:?}"
    );
}

#[test]
fn only_ios_accepts_a_speech_audio_session() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.cards","name":"Cards"}}"#,
    )
    .unwrap();
    let install = ["module", "install", "speech-synthesis"].map(String::from);
    let out = exact_cli::run(&install, app);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let check = |host: &str, refusal: Option<&str>| {
        let out = exact_cli::run(&["check".into(), host.into()], app);
        let said = format!("{:?}", out.findings);
        match refusal {
            None => assert_eq!(out.verdict, Verdict::Pass, "{host}: {said}"),
            Some(why) => assert!(
                out.verdict != Verdict::Pass && said.contains(why),
                "{host}: {said}"
            ),
        }
    };
    let guide = include_str!("../../../modules/AUTHORING.md");
    let (_, section) = guide
        .split_once(r#"pass `audioSession="ambient"`"#)
        .unwrap();
    let (_, example) = section.split_once("```contract\n").unwrap();
    let (page, _) = example.split_once("```").unwrap();
    let entry = app.join("app.contract");
    fs::write(&entry, page).unwrap();
    check("ios", None);
    for host in ["macos", "android", "web"] {
        check(host, Some("Omit `audioSession`"));
    }
    let (_, status) = section
        .split_once("subscribe to `speechSynthesisAudioStatus()`")
        .unwrap();
    let (_, example) = status.split_once("```contract\n").unwrap();
    let (card, _) = example.split_once("```").unwrap();
    fs::write(&entry, card).unwrap();
    check("ios", None);
    for host in ["macos", "android", "web"] {
        check(
            host,
            Some("Remove `speechSynthesisAudioStatus` from `local/speech-synthesis`"),
        );
    }
    fs::write(&entry, page.replace("ambient", "recording")).unwrap();
    check("ios", Some("recording"));
    fs::write(&entry, "component Cards:\n  view:\n    text \"Tea\"\n").unwrap();
    let ts = app.join("app.ts");
    let call = r#"import { speak as say } from "local/speech-synthesis"
async function listen() {
  return say({ text: "tea", lang: "en-US", rate: null, queue: null, voice: null, audioSession: "voicePrompt" })
}"#;
    fs::write(&ts, call).unwrap();
    check("ios", None);
    check("web", Some("Omit `audioSession` in Contract or TypeScript"));
    fs::write(&ts, call.replace(r#""voicePrompt""#, "null")).unwrap();
    check("web", None);
}
