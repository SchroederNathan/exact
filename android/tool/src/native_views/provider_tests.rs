use super::{android_plan, stage_package};

#[test]
fn a_reminder_asks_for_its_permission_beside_a_position() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.both","name":"Both"},"packages":["@exact/location","@exact/notifications"],
"grants":["geolocation","notifications.deliver"],"permissions":{"android.permission.ACCESS_COARSE_LOCATION":"Shows what is near you.",
"android.permission.POST_NOTIFICATIONS":"Tells you about an alarm."},
"host":{"android":{"notificationChannels":[{"id":"quiet","name":"Fire \"A\" $1","importance":"min"},{"id":"other","name":"Other"}]}}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use getCurrentPosition, GeolocationResult from "@exact/location"
use scheduleLocal from "@exact/notifications"
component App:
  mutation place as shape GeolocationResult
  action locate:
    send place = getCurrentPosition()
  action remind:
    scheduleLocal(id="a", title="Look", requestPermission=true)
  view:
    column:
      button "Find me" press=locate
      button "Remind" press=remind
"#,
    )
    .unwrap();
    let both = dir.path().join("both");
    stage_package(&app, &both);
    let read = |name: &str| std::fs::read_to_string(both.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.POST_NOTIFICATIONS"));
    // The provider posts at once and needs no alarm.
    assert!(!manifest.contains("<receiver"), "{manifest}");
    let calls = read("calls.kt");
    assert!(calls.contains("reminders.close()"));
    for channel in [
        r#"ReminderChannel("quiet", "Fire \"A\" \$1", 1)"#,
        r#"ReminderChannel("other", "Other", 3)"#,
    ] {
        assert!(calls.contains(channel), "{calls}");
    }
    for prompt in [
        r#""local/@exact/location/getCurrentPosition" -> setOf("android.permission.ACCESS_COARSE_LOCATION")"#,
        r#""local/@exact/notifications/scheduleLocal" -> setOf("android.permission.POST_NOTIFICATIONS")"#,
    ] {
        assert!(calls.contains(prompt), "{calls}");
    }
}

#[test]
fn an_app_that_only_removes_reminders_asks_for_no_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    std::fs::create_dir(app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.clear","name":"Clear"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use cancelLocal from "@exact/notifications"
component App:
  action clear:
    cancelLocal(id="old")
  view:
    button "Clear" press=clear
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(!read("AndroidManifest.xml").contains("POST_NOTIFICATIONS"));
    assert!(!read("calls.kt").contains("POST_NOTIFICATIONS"));
    assert!(read("ReminderBindings.kt").contains("cancelLocal"));
}

#[test]
fn push_names_what_is_missing_in_the_firebase_settings() {
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/alarm");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for name in ["app.json", "app.contract"] {
        std::fs::copy(sample.join(name), app.join(name)).unwrap();
    }
    let plan = super::android_plan(app);
    let check = || crate::check_manifests(&plan, app, 28);
    let good = std::fs::read_to_string(sample.join("google-services.json")).unwrap();
    let absent = check().unwrap_err();
    assert!(
        absent.contains("google-services.json beside app.json"),
        "{absent}"
    );
    for (from, to, message) in [
        (
            "dev.exact.alarm",
            "dev.exact.else",
            "has no client for dev.exact.alarm",
        ),
        (
            "alarm-key-for-tests",
            "",
            "has no valid google_api_key for dev.exact.alarm",
        ),
        (
            "100000000001\", \"project_id",
            "1<b>\", \"project_id",
            "has no valid gcm_defaultSenderId",
        ),
        (
            "project_info\"",
            "project\"",
            "has no valid gcm_defaultSenderId",
        ),
        ("{", "", "google-services.json: "),
    ] {
        assert!(good.contains(from), "{from}");
        std::fs::write(app.join("google-services.json"), good.replacen(from, to, 1)).unwrap();
        let error = check().unwrap_err();
        assert!(error.contains(message), "{error}");
        assert!(error.contains("dev.exact.alarm"), "{error}");
    }
    let record = |settings: &str| {
        std::fs::write(app.join("google-services.json"), settings).unwrap();
        check().unwrap();
        crate::native_views::push::record(app, &plan)
            .unwrap()
            .unwrap()
    };
    let other = good.replace("alarm-key-for-tests", "alarm-key-changed");
    assert_ne!(record(&good), record(&other));
}

#[test]
fn an_app_with_push_opens_a_window_beside_its_launcher() {
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/alarm");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(sample.join("app.json"), dir.path().join("app.json")).unwrap();
    let source = std::fs::read_to_string(sample.join("app.contract")).unwrap();
    let window = r#"      link "Open" href="/alarms/1" target="_blank"
      text token"#;
    for (calls, opens) in [
        (source.clone(), false),
        (source.replacen("      text token", window, 1), true),
    ] {
        std::fs::write(dir.path().join("app.contract"), calls).unwrap();
        let plan = super::android_plan(dir.path());
        let document = crate::native_views::protocol::validate(&plan, &Default::default());
        assert_eq!(document.unwrap(), opens);
    }
}

#[test]
fn a_meter_and_network_changes_share_one_module_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    std::fs::create_dir(app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.both","name":"Both"},"packages":["@exact/device","@exact/media"],
"grants":["media.microphone"],"permissions":{"android.permission.RECORD_AUDIO":"Shows the level.",
"android.permission.ACCESS_NETWORK_STATE":"Shows the network."}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use audioLevel from "@exact/media"
use networkChanges, NetworkState from "@exact/device"
component App:
  resource level = audioLevel() as shape number
  resource link = networkChanges() as shape NetworkState
  view:
    text `${level} ${link.connection}`
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(app, &out);
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    for permission in ["ACCESS_NETWORK_STATE", "RECORD_AUDIO"] {
        assert!(manifest.contains(permission), "{manifest}");
    }
    let copies = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|file| std::fs::read_to_string(file.unwrap().path()).ok())
        .filter(|text| text.contains("enum class CallOrigin"))
        .count();
    assert_eq!(copies, 1);
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls.contains("override fun close() { device.close(); recorder.close() }"));
}

#[test]
fn an_app_links_only_the_clipboard_calls_that_it_makes() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/paste");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("paste");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(read("ReadText.kt").contains("ClipboardManager"));
    // The host runs a presentation only for a press in the foreground.
    let press = r#""local/@exact/clipboard/readText" -> setOf<String>()"#;
    assert!(read("calls.kt").contains(press));
    assert!(!read("calls.kt").contains("writeText"));
    for writes in [
        "Write.kt",
        "WriteOptions.kt",
        "WriteClip.kt",
        "WriteHtml.kt",
        "Sanitizer.kt",
    ] {
        assert!(!out.join(writes).exists(), "{writes}");
    }

    let writer = dir.path().join("writer");
    std::fs::create_dir(&writer).unwrap();
    std::fs::copy(app.join("app.json"), writer.join("app.json")).unwrap();
    let entry = |options: &str| {
        let text = format!(
            r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one"{options})
  view:
    button "Copy" press=copy
"#
        );
        std::fs::write(writer.join("app.contract"), text).unwrap();
        android_plan(&writer)
    };
    let plan = entry("");
    assert!(exact_module_schema::local::provider_ids(&plan)
        .next()
        .is_none());

    entry(", sensitive=true");
    let out = dir.path().join("sensitive");
    stage_package(&writer, &out);
    assert!(out.join("Write.kt").exists() && out.join("WriteClip.kt").exists());
    for unused in ["ReadText.kt", "WriteHtml.kt", "Sanitizer.kt"] {
        assert!(!out.join(unused).exists(), "{unused}");
    }
    let calls = std::fs::read_to_string(out.join("bindings_0.kt")).unwrap();
    assert!(calls.contains("`writeText`(") && !calls.contains("`writeHtml`("));
}

#[test]
fn a_contact_pick_adds_no_permission() {
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("invite");
    stage_package(&packages.join("contacts/tests/invite"), &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(!manifest.contains("CONTACTS"), "{manifest}");
    let calls = read("calls.kt");
    let pick = r#""local/@exact/contacts/selectContacts" -> setOf<String>()"#;
    assert!(calls.contains(pick), "{calls}");
}

#[test]
fn the_level_of_a_sound_adds_no_permission_and_goes_beside_a_recorder() {
    use exact_module_schema::local::media::PACKAGE_ID;
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, manifest: &str, body: &str| {
        let app = dir.path().join(name);
        std::fs::create_dir(&app).unwrap();
        std::fs::write(app.join("app.json"), format!(
            r#"{{"app":{{"id":"dev.exact.{name}","name":"Note"}},"packages":["{PACKAGE_ID}"]{manifest}}}"#
        ))
        .unwrap();
        std::fs::write(
            app.join("app.contract"),
            body.replace("PACKAGE", PACKAGE_ID),
        )
        .unwrap();
        app
    };
    let play = |id: &str| {
        format!(
            r#"use playbackLevel from "PACKAGE"
component App:
  resource level = playbackLevel(id="{id}") as shape number
  view:
    column:
      audio "assets/note.mp3" id="note"
      text `${{level}}`
"#
        )
    };
    let app = write("play", "", &play("note"));
    let out = dir.path().join("play-out");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(!read("AndroidManifest.xml")
        .contains("uses-permission android:name=\"android.permission.RECORD_AUDIO"));
    assert!(read("PlaybackBindings.kt")
        .contains("exact.modules.exact_media.`playbackLevel`(context, a0)"));
    assert!(read("calls.kt").contains("-> exact.modules.exact_media.invokeExact("));
    assert!(!out.join("RecordingProvider.kt").exists());

    let other = android_plan(&write("other", "", &play("song")));
    let error = super::super::check_manifests(&other, &dir.path().join("other"), 26).unwrap_err();
    assert!(error.contains("playbackLevel needs a sound."), "{error}");

    let voice = write(
        "voice",
        r#","grants":["media.microphone"],"permissions":{"android.permission.RECORD_AUDIO":"Records a note."}"#,
        &play("note")
            .replace(
                "use playbackLevel",
                "use playbackLevel, startAudioRecording",
            )
            .replace(
                "  view:\n",
                "  action record:\n    startAudioRecording()\n  view:\n",
            )
            .replace(
                "      text",
                "      button \"Record\" press=record\n      text",
            ),
    );
    let out = dir.path().join("voice-out");
    stage_package(&voice, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    // Both files are in one package, which the recorder's file gives its types.
    assert!(read("MediaSlice.kt").contains("class RecordingOutput("));
    assert!(!read("PlaybackBindings.kt").contains("class "));
    let calls = read("calls.kt");
    assert!(
        calls.contains(
            r#"if (operation == "playbackLevel") exact.modules.exact_media.invokeExact("#
        ),
        "{calls}"
    );
    assert!(calls.contains("else recorder.invokeExact("), "{calls}");
    assert!(!out.join("RecordingLevel.kt").exists());
}

#[test]
fn only_an_app_that_hears_the_microphone_asks_to_record() {
    let dir = tempfile::tempdir().unwrap();
    let stage = |name: &str, manifest: &str, body: &str| {
        let app = dir.path().join(name);
        let module = app.join("modules/microphone");
        for (file, text) in exact_module_schema::local::install::files("microphone").unwrap() {
            let file = module.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let head = r#"{"app":{"id":"dev.exact.hear","name":"Hear"}"#;
        std::fs::write(app.join("app.json"), format!("{head}{manifest}}}")).unwrap();
        std::fs::write(app.join("app.contract"), body).unwrap();
        let out = dir.path().join(format!("{name}-out"));
        stage_package(&app, &out);
        out
    };
    let hears = stage(
        "hears",
        r#","packages":["local/microphone"],"grants":["media.microphone"],"android":{"permissions":["android.permission.RECORD_AUDIO"]}"#,
        r#"use openMicrophone from "local/microphone"
component App:
  mutation access as shape string
  action listen:
    send access = openMicrophone(echoCancellation=false)
  view:
    button "Listen" press=listen
"#,
    );
    let read = |name: &str| std::fs::read_to_string(hears.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(
        manifest.contains("android.permission.RECORD_AUDIO"),
        "{manifest}"
    );
    let calls = read("calls.kt");
    let prompt =
        r#""local/microphone/openMicrophone" -> setOf<String>("android.permission.RECORD_AUDIO")"#;
    assert!(calls.contains(prompt), "{calls}");

    let silent = stage("silent", "", "component App:\n  view:\n    text \"Hi\"\n");
    for entry in std::fs::read_dir(silent).into_iter().flatten() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default();
        assert!(
            !text.contains("RECORD_AUDIO") && !text.contains("microphone"),
            "{text}"
        );
    }
}
