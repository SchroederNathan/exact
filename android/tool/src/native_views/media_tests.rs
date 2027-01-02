use super::{activity_types, android_plan, run_staged, stage_package};
use std::path::{Path, PathBuf};

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages/media/tests")
}

const FEATURE: &str =
    r#"<uses-feature android:name="android.hardware.camera" android:required="false"/>"#;

/// Writes an app that records video and, on its own, sound.
fn records_both(dir: &Path) -> PathBuf {
    let both = dir.join("both");
    std::fs::create_dir(&both).unwrap();
    std::fs::copy(tests().join("clip/app.json"), both.join("app.json")).unwrap();
    let source = std::fs::read_to_string(tests().join("clip/app.contract")).unwrap();
    let source = source
        .replace(
            "use start",
            "use startAudioRecording, stopAudioRecording, start",
        )
        .replace(
            "  action finish:",
            "  action note:\n    startAudioRecording()\n  action noted:\n    send clip = stopAudioRecording()\n  action finish:",
        )
        .replace(
            "press=begin",
            "press=begin\n      button \"Note\" press=note\n      button \"Noted\" press=noted",
        );
    std::fs::write(both.join("app.contract"), source).unwrap();
    both
}

#[test]
fn an_app_that_requires_a_camera_keeps_the_requirement_when_it_records_video() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let clip = tests().join("clip");
    std::fs::copy(clip.join("app.contract"), app.join("app.contract")).unwrap();
    let text = std::fs::read(clip.join("app.json")).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&text).unwrap();
    json["host"]["android"]["features"] =
        serde_json::json!([{"name": "android.hardware.camera", "required": true}]);
    std::fs::write(app.join("app.json"), json.to_string()).unwrap();
    let out = dir.path().join("out");
    stage_package(&app, &out);
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains(&FEATURE.replace("false", "true")));
    // Android reads the last declaration of a feature.
    assert!(!manifest.contains(FEATURE), "{manifest}");
}

#[test]
fn only_an_app_that_records_video_links_the_camera() {
    let dir = tempfile::tempdir().unwrap();
    let stage = |app: &Path, name: &str| {
        let out = dir.path().join(name);
        stage_package(app, &out);
        move |file: &str| std::fs::read_to_string(out.join(file)).unwrap_or_default()
    };
    let read = stage(&tests().join("clip"), "clip");
    let manifest = read("AndroidManifest.xml");
    for part in [
        "android.permission.CAMERA",
        "android.permission.RECORD_AUDIO",
        FEATURE,
    ] {
        assert!(manifest.contains(part), "{part}\n{manifest}");
    }
    let calls = read("calls.kt");
    for part in [
        r#"startVideoRecording" -> setOf("android.permission.RECORD_AUDIO", "android.permission.CAMERA")"#,
        r#""local/@exact/media" -> camera.invokeExact("#,
        "camera.close()",
    ] {
        assert!(calls.contains(part), "{part}\n{calls}");
    }
    assert!(read("MovieTake.kt").contains("camera2"));
    assert!(!read("MovieRecorder.kt").is_empty());
    assert!(read("MutingRecorder.kt").is_empty());
    for file in ["MovieTake.kt", "VideoProvider.kt", "calls.kt"] {
        let source = read(file);
        for shared in ["PreviewLease", "borrow", "sharedSession"] {
            assert!(!source.contains(shared), "{file} includes {shared}");
        }
    }
    assert!(read("SharedTake.kt").is_empty() && read("MoviePreview.kt").is_empty());
    assert!(read("RecordingProvider.kt").is_empty());

    let read = stage(&tests().join("meter"), "meter");
    let calls = read("calls.kt");
    assert!(read("VideoProvider.kt").is_empty() && read("MovieTake.kt").is_empty());
    assert!(
        !calls.contains("CAMERA") && !calls.contains("camera"),
        "{calls}"
    );
    assert!(!read("AndroidManifest.xml").contains("camera"));

    // One app records both. Each call goes to its own recorder, and a type is declared once.
    let both = records_both(dir.path());
    add_mute(&both);
    let read = stage(&both, "both-out");
    assert!(read("MovieRecorder.kt").is_empty());
    assert!(!read("MutingRecorder.kt").is_empty());
    let calls = read("calls.kt");
    for part in [
        r#"if (operation == "startVideoRecording" || operation == "stopVideoRecording" || operation == "setVideoRecordingMuted") camera.invokeExact("#,
        "else recorder.invokeExact(",
        r#"if (operation == "startAudioRecording") camera.busy"#,
        r#"startAudioRecording" -> setOf("android.permission.RECORD_AUDIO")"#,
    ] {
        assert!(calls.contains(part), "{part}\n{calls}");
    }

    // Both permissions need their reason.
    let plan = android_plan(&tests().join("clip"));
    let config = std::fs::read_to_string(both.join("app.json")).unwrap();
    for reason in [
        "Records your exercise.",
        "Records the sound of your exercise.",
    ] {
        std::fs::write(both.join("app.json"), config.replace(reason, " ")).unwrap();
        let error = crate::native_views::check_manifests(&plan, &both, 29).unwrap_err();
        assert!(error.contains("Explain android.permission."), "{error}");
    }
}

fn add_mute(app: &Path) {
    let file = app.join("app.contract");
    let source = std::fs::read_to_string(&file)
        .unwrap()
        .replace(
            "startVideoRecording,",
            "setVideoRecordingMuted, startVideoRecording,",
        )
        .replace(
            "  action finish:",
            "  action mute:\n    setVideoRecordingMuted(muted=true)\n  action finish:",
        )
        .replace(
            "press=begin",
            "press=begin\n      button \"Mute\" press=mute",
        );
    std::fs::write(file, source).unwrap();
}

fn add_counter(app: &Path) {
    let counter = app.join("modules/counter");
    std::fs::create_dir_all(counter.join("android")).unwrap();
    for file in ["module.contract", "android/Counter.kt"] {
        std::fs::copy(tests().join("counter").join(file), counter.join(file)).unwrap();
    }
    let config = app.join("app.json");
    let packages = std::fs::read_to_string(&config)
        .unwrap()
        .replace(r#""@exact/media""#, r#""@exact/media", "local/counter""#);
    std::fs::write(config, packages).unwrap();
}

#[test]
fn video_analysis_requires_preview_and_recording() {
    let dir = tempfile::tempdir().unwrap();
    let app = records_both(dir.path());
    add_counter(&app);
    let cases = [
        ("movie", "startVideoRecording", "startVideoRecording()", ""),
        (
            "preview",
            "Viewfinder as camera-view",
            "",
            "camera-view width=320 height=240",
        ),
    ];
    let results = cases.map(|(name, import, action, view)| {
        let source = format!(
            r#"use {import} from "@exact/media"
use countFrames from "local/counter"
component App:
  action begin:
    countFrames()
    {action}
  view:
    column:
      button "Arm" press=begin
      {view}
"#
        );
        std::fs::write(app.join("app.contract"), source).unwrap();
        super::stage_android_native_views(&android_plan(&app), &app, &dir.path().join(name))
    });
    let message =
        "attachVideoAnalyzer requires both Viewfinder and startVideoRecording from @exact/media";
    assert_eq!(results, [Err(message.into()), Err(message.into())]);
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn a_movie_through_generated_calls() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("clip");
    let app = records_both(dir.path());
    let source = app.join("app.contract");
    let preview = std::fs::read_to_string(&source)
        .unwrap()
        .replace("use start", "use Viewfinder as camera-view, CameraReport, takeStillPhoto, start")
        .replace("component App:", "component App:\n  state lens = \"\"\n  action report(info: CameraReport):\n    lens = info.settings.facingMode ?? \"unknown\"")
        .replace("  action begin:", "  mutation shot as shape string\n  action capture:\n    send shot = takeStillPhoto()\n  action begin:")
        .replace("press=begin", "press=begin\n      button \"Photo\" press=capture")
        .replace("column:", "column:\n      camera-view frameRate=60 settingschange=report width=320 height=240");
    std::fs::write(source, preview).unwrap();
    let plain = dir.path().join("plain");
    stage_package(&app, &plain);
    assert!(plain.join("SharedTake.kt").exists());
    assert!(!plain.join("MovieAnalysis.kt").exists());

    add_counter(&app);
    let source = app.join("app.contract");
    let preview = std::fs::read_to_string(&source).unwrap()
        .replace("component App:", "use countFrames, endCount from \"local/counter\"\ncomponent App:\n  mutation count as shape number\n  action arm:\n    countFrames()\n  action detach:\n    send count = endCount()")
        .replace("press=begin", "press=begin\n      button \"Arm\" press=arm\n      button \"Detach\" press=detach");
    std::fs::write(source, preview).unwrap();
    stage_package(&app, &staged);
    add_mute(&app);
    let muted = dir.path().join("muted");
    stage_package(&app, &muted);
    let doubles = [
        tests().join("android-video"),
        tests().join("android-still/Views.kt"),
        tests().join("android-still/Graphics.kt"),
        tests().join("android-still/Widgets.kt"),
        tests().join("android-still/Factory.kt"),
        tests().join("android-still/Reader.kt"),
        tests().join("../../barcode-scanner/tests/android/Json.kt"),
        activity_types(dir.path()),
    ];
    let mut codecs = doubles.to_vec();
    codecs.push(tests().join("clip/MovieSoundTest.kt"));
    codecs.push(tests().join("clip/Codecs.kt"));
    run_staged(
        &muted,
        "exact.modules.exact_media.MovieSoundTestKt",
        &codecs,
    );
    std::fs::remove_dir_all(dir.path().join("classes")).unwrap();
    run_staged(&staged, "exact.modules.exact_media.VideoTestKt", &doubles);
}

#[test]
fn still_camera_links_only_the_view_and_shutter() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join("still");
    stage_package(&tests().join("still"), &staged);
    let read = |name| std::fs::read_to_string(staged.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.CAMERA") && manifest.contains(FEATURE));
    assert!(!manifest.contains("RECORD_AUDIO"));
    assert!(read("nv_entry.kt").contains("exact-viewfinder"));
    assert!(read("calls.kt").contains("local/@exact/media"));
    let preview = read("Viewfinder.kt");
    assert!(!preview.contains("borrowCamera") && !preview.contains("recording"));
    assert!(!staged.join("MoviePreview.kt").exists());
    assert!(!staged.join("SharedTake.kt").exists());
    assert!(!staged.join("CameraReport.kt").exists());
    assert!(!preview.contains("frameRate") && !preview.contains("setRate"));
    assert!(!staged.join("PreviewRate.kt").exists());
    assert!(!staged.join("RecordingFormats.kt").exists());
    assert!(!staged.join("StillPhoto.kt").exists());
    assert!(!staged.join("VideoProvider.kt").exists());
    assert!(!staged.join("RecordingProvider.kt").exists());
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn still_camera_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let staged = stage_still(dir.path());
    let mut doubles = vec![
        activity_types(dir.path()),
        tests().join("android-still"),
        tests().join("../../barcode-scanner/tests/android/Json.kt"),
    ];
    for file in ["App", "Camera2", "Content", "Params", "Util", "View", "Os"] {
        doubles.push(tests().join(format!("android-video/{file}.kt")));
    }
    run_staged(
        &staged,
        "exact.modules.exact_media.photo.StillTestKt",
        &doubles,
    );
}

#[test]
fn still_output_is_optional_and_needs_only_the_camera() {
    let dir = tempfile::tempdir().unwrap();
    let staged = stage_still(dir.path());
    let manifest = std::fs::read_to_string(staged.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android.permission.CAMERA"));
    assert!(!manifest.contains("RECORD_AUDIO"));
    assert!(staged.join("StillPhoto.kt").exists());
}

fn stage_still(dir: &Path) -> PathBuf {
    let app = dir.join("app");
    std::fs::create_dir(&app).unwrap();
    let fixture = tests().join("still");
    std::fs::copy(fixture.join("app.json"), app.join("app.json")).unwrap();
    let source = std::fs::read_to_string(fixture.join("app.contract")).unwrap();
    std::fs::write(
        app.join("app.contract"),
        source.replace("takePhoto", "takeStillPhoto"),
    )
    .unwrap();
    let staged = dir.join("out");
    stage_package(&app, &staged);
    staged
}

#[test]
fn another_views_settings_event_does_not_link_camera_reports() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    let panel = app.join("modules/panel");
    std::fs::create_dir_all(panel.join("android")).unwrap();
    std::fs::write(
        panel.join("android/Panel.kt"),
        "package exact.local.panel\n",
    )
    .unwrap();
    std::fs::write(
        panel.join("module.contract"),
        "module:\n  view settings-panel:\n    event settingschange(value: string)\n",
    )
    .unwrap();
    let manifest = std::fs::read_to_string(tests().join("still/app.json")).unwrap();
    std::fs::write(
        app.join("app.json"),
        manifest.replace("\"@exact/media\"", "\"@exact/media\", \"local/panel\""),
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use Viewfinder as camera-preview from "@exact/media"
use settings-panel from "local/panel"
component App:
  state value = ""
  action update(next: string):
    value = next
  view:
    column:
      camera-preview frameRate=60 height=320
      settings-panel height=40 settingschange=update
      text value
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(&app, &out);
    assert!(out.join("PreviewRate.kt").exists());
    assert!(!out.join("CameraReport.kt").exists());
}
