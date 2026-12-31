//! The commands example of `local/speech`, and the optional arguments of `local/speech-synthesis`.

use super::*;

#[test]
fn an_optional_enum_argument_takes_mixed_choices() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.cards","name":"Cards"}}"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        let args: Vec<_> = args.iter().map(|s| s.to_string()).collect();
        exact_cli::run(&args, app)
    };
    let out = run(&["module", "install", "speech-synthesis"]);
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let entry = app.join("app.contract");
    let page = |value: &str| {
        format!(
            r#"use speak, SpeechUtteranceInfo from "local/speech-synthesis"
enum Mode = Auto | Manual
component Cards:
  state mode = Mode.Auto
  state enabled = true
  state policy: enum<"ambient", "voicePrompt">? = none
  mutation reading as shape SpeechUtteranceInfo
  action listen:
    send reading = speak(text="tea", lang="en-US", audioSession=({value}))
  view:
    button "Listen" press=listen
"#
        )
    };
    for (value, sent) in [
        (r#"enabled ? "ambient" : none"#, r#""ambient""#),
        (r#"enabled ? policy : "ambient""#, "none"),
        (
            r#"match mode { case Auto => "ambient", case Manual => none }"#,
            r#""ambient""#,
        ),
        (
            r#"match mode { case Auto => "ambient", case Manual => "voicePrompt" }"#,
            r#""ambient""#,
        ),
        (r#"policy ?? "ambient""#, r#""ambient""#),
    ] {
        fs::write(&entry, page(value)).unwrap();
        fs::write(
            app.join("app.test.contract"),
            format!(
                r#"test "policy":
  answer call "speak" with {{"id": "a"}}
  tap "Listen"
  clock settle
  expect sent speak.0.audioSession == {sent}
"#
            ),
        )
        .unwrap();
        for args in [&["check", "ios"][..], &["test"]] {
            let out = run(args);
            assert_eq!(
                out.verdict,
                Verdict::Pass,
                "{value}: {:?} {}",
                out.findings,
                out.result
            );
        }
    }
    for value in [
        r#"enabled ? "loud" : none"#,
        r#"enabled ? policy : "loud""#,
        r#"match mode { case Auto => "loud", case Manual => none }"#,
        r#"policy ?? "loud""#,
    ] {
        let source = page(value);
        let (before, _) = source.split_once(r#""loud""#).unwrap();
        let column = before.lines().last().unwrap().len() + 1;
        fs::write(&entry, &source).unwrap();
        let error = contract::compile_path(&entry).unwrap_err();
        assert_eq!(error.id, "type-argument", "{value}: {error}");
        assert!(
            error.message.contains(r#""loud" is not a declared member"#),
            "{value}: {error}"
        );
        assert_eq!(
            (error.span.line, error.span.col),
            (9, column as u32),
            "{value}: {error}"
        );
    }
}

#[test]
fn the_commands_example_runs_on_apple_android_and_web() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let run = |arguments: &str| {
        let arguments: Vec<_> = arguments.split(' ').map(String::from).collect();
        let out = exact_cli::run(&arguments, app);
        let said = format!("{:?} {}", out.findings, out.result);
        (out.verdict == Verdict::Pass, said)
    };
    let write = |name: &str, text: &str| fs::write(app.join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"example.commands","name":"Commands"}}"#,
    );
    let (passed, said) = run("module install speech");
    assert!(passed, "{said}");
    write(
        "app.contract",
        include_str!("../../../modules/schema/src/local/install/speech/commands.contract"),
    );
    let (passed, said) = run("check web");
    assert!(!passed && said.contains("speech.recognize"), "{said}");
    write(
        "app.json",
        r#"{"app":{"id":"example.commands","name":"Commands"},"packages":["local/speech"],
"grants":["speech.recognize","media.microphone"],"android":{"permissions":["android.permission.RECORD_AUDIO"]},
"apple":{"permissions":{"NSMicrophoneUsageDescription":"Hear a command.","NSSpeechRecognitionUsageDescription":"Recognize a command."}}}"#,
    );
    for host in ["ios", "macos", "android", "web"] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(passed, "{host}: {said}");
    }
    write(
        "app.test.contract",
        r#"test "a command is heard":
  answer call "speechAvailability" with "available"
  answer call "startListening" with true
  answer call "stopListening" with "play again"
  clock settle
  tap "Listen"
  tap "Stop"
  clock settle
  expect text "status" == "play again"
test "the browser has no recognizer":
  answer call "speechAvailability" with "unavailable"
  clock settle
  expect text "status" == "No speech recognizer here"
  tap "Listen" expect refusal
"#,
    );
    let (passed, said) = run("test");
    assert!(passed, "{said}");

    write(
        "app.contract",
        r#"use microphoneTranscript, MicrophoneTranscript from "local/speech"

component App:
  resource me = microphoneTranscript() as shape MicrophoneTranscript
  view:
    text me.text
"#,
    );
    let (passed, said) = run("check macos");
    assert!(passed, "{said}");
    for host in ["ios", "android", "web"] {
        let (passed, said) = run(&format!("check {host}"));
        assert!(
            !passed && said.contains("microphoneTranscript") && said.contains("stopListening"),
            "{host}: {said}"
        );
    }
}
