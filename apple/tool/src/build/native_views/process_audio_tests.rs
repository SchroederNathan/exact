use super::*;

#[test]
fn system_audio_records_and_keeps_speech_sources_separate() {
    run_provider(
        concat!(
            include_str!("../../../tests/SpeechTest.swift"),
            include_str!("../../../tests/SystemAudioTest.swift"),
            include_str!("../../../tests/ProcessSpeechTest.swift"),
        ),
        &(provider_source("speech") + &provider_source("process-speech")),
    );
}

#[test]
fn system_audio_builds_without_microphone_access() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (file, content) in local::install::files("system-audio").unwrap() {
        let path = app.join("modules/system-audio").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        r#"use openProcessAudio, readProcessAudio, ProcessAudioRead, closeProcessAudio, startProcessRecording, stopProcessRecording from "local/system-audio"

component App:
  mutation started as shape bool
  mutation recording as shape bool
  mutation opened as shape bool
  mutation level as shape ProcessAudioRead
  mutation closed as shape bool
  action monitor:
    send opened = openProcessAudio(pid=123)
  action sample:
    send level = readProcessAudio()
  action release:
    send closed = closeProcessAudio()
  action start:
    send started = startProcessRecording(pid=123)
  action stop:
    send recording = stopProcessRecording()
  view:
    column:
      button "Monitor" press=monitor
      button "Read" press=sample
      button "Close" press=release
      button "Record" press=start
      button "Stop" press=stop
"#,
    )
    .unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
        "app":{"id":"dev.exact.meeting","name":"Meeting"},
        "packages":["local/system-audio"],
        "grants":["device.system-audio-recording"],
        "apple":{"permissions":{"NSAudioCaptureUsageDescription":"Record the meeting."}}
    }"#,
    )
    .unwrap();
    let selected = packages_for(app, "macos");
    assert_eq!(selected.purposes.len(), 1);
    assert_eq!(
        selected.purposes["NSAudioCaptureUsageDescription"],
        "Record the meeting."
    );
    compile("macos", &selected);
}

#[test]
fn process_speech_shares_recording_without_microphone_access() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for name in ["process-speech", "speech"] {
        for (file, content) in local::install::files(name).unwrap() {
            let path = app.join("modules").join(name).join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
    }
    let meeting =
        include_str!("../../../../../modules/schema/src/local/install/speech/meeting.contract");
    let mut manifest = serde_json::json!({
        "app":{"id":"dev.exact.meeting","name":"Meeting"},
        "packages":["local/process-speech"],
        "grants":["device.system-audio-recording","speech.recognize"],
        "apple":{"permissions":{"NSAudioCaptureUsageDescription":"Hear the call.",
        "NSSpeechRecognitionUsageDescription":"Caption the call."}}
    });
    fs::write(app.join("app.contract"), meeting).unwrap();
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let selected = packages_for(app, "macos");
    assert_eq!(selected.purposes.len(), 2);
    compile("macos", &selected);

    manifest["packages"]
        .as_array_mut()
        .unwrap()
        .push("local/speech".into());
    manifest["grants"]
        .as_array_mut()
        .unwrap()
        .push("media.microphone".into());
    manifest["apple"]["permissions"]["NSMicrophoneUsageDescription"] = "Hear me.".into();
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let both = include_str!("../../../../../modules/schema/src/local/install/speech/both.contract");
    fs::write(app.join("app.contract"), both).unwrap();
    let selected = packages_for(app, "macos");
    assert_eq!(selected.purposes.len(), 3);
    compile("macos", &selected);
}
