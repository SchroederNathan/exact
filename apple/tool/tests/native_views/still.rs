use super::{check_native_fixture, fs, repo_root, Simulator};
use exact_apple_tool::{build::native_views::local, run, run_swift, strings, Result};

#[test]
#[ignore = "answers the camera prompt on an owned iOS simulator"]
fn still_camera_permission() -> Result<()> {
    check_native_fixture(
        "still",
        "../../../modules/packages/media/tests/still/app.contract",
        "testStillPermission",
        include_str!("../../../../modules/packages/media/tests/ios-still/Observe.swift"),
    )
}

#[test]
#[ignore = "runs the viewfinder over substitute camera frames on an owned iOS simulator"]
fn still_camera_frames() -> Result<()> {
    let media = repo_root().join("modules/packages/media");
    let app = media.with_file_name("vision").join("tests/camera");
    let fixture = tempfile::tempdir()?;
    let source = fs::read_to_string(app.join("app.contract"))?
        .replace("takePhoto from", "CameraReport, startVideoRecording, takePhoto from")
        .replace("  view:", "  state fps = 60\n  action report(info: CameraReport):\n    fps = info.settings.frameRate ?? 30\n  action record:\n    startVideoRecording()\n  view:")
        .replace("camera-preview(src=", "camera-preview(frameRate=fps, settingschange=report, src=")
        + "      button \"Record\" press=record\n";
    let config = fs::read_to_string(app.join("app.json"))?
        .replace(r#""media.camera""#, r#""media.camera", "media.microphone""#)
        .replace(
            r#""permissions": {"#,
            r#""permissions": { "NSMicrophoneUsageDescription": "Record a label.","#,
        );
    fs::write(fixture.path().join("app.json"), config)?;
    let app = fixture.path();
    fs::write(app.join("app.contract"), source)?;
    let built = contract::compile_path_for_build(
        &app.join("app.contract"),
        Default::default(),
        Some("ios"),
    )
    .unwrap();
    let plan = built.compiled.0.unwrap().0;
    let dir = tempfile::tempdir()?;
    let out = dir.path();
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios16.0-simulator";
    local::ios(&plan, app)?.attach(
        &local::Build {
            out,
            cache: out,
            resources: out,
            sdk: &sdk,
            sdk_name: "iphonesimulator",
            triple,
            has_exact_modules: false,
        },
        &mut vec![],
    )?;
    // A window in a simulator command has no scene. Give it one the test can turn and background.
    let view = fs::read_to_string(media.join("swift/Viewfinder.swift"))?;
    fs::write(
        out.join("Viewfinder.swift"),
        view.replace("window?.windowScene", "window?.testScene"),
    )?;
    // A command cannot ask for permission.
    let video = fs::read_to_string(media.join("swift/VideoProvider.swift"))?;
    fs::write(
        out.join("VideoProvider.swift"),
        video
            .replace("try await context.request(.camera, for: call)", "true")
            .replace("try await context.request(.microphone, for: call)", "true"),
    )?;
    let binary = out.join("frames");
    let mut args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "6",
        "-target",
        triple,
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-D",
        "EXACT_CAMERA_SHOTS",
        "-D",
        "EXACT_PREVIEW_RATE",
        "-D",
        "EXACT_PREVIEW_REPORT",
        "-lExactVision",
        "-lExactAppModules",
        "-lExactModules",
        out.join("ExactMediaBindings.swift").to_str().unwrap(),
        out.join("Viewfinder.swift").to_str().unwrap(),
        out.join("VideoProvider.swift").to_str().unwrap(),
        media.join("tests/ios-still/Frames.swift").to_str().unwrap(),
        "-o",
        binary.to_str().unwrap(),
    ]);
    for name in ["ExactMedia", "RecordingProvider", "Movie", "MovieProvider"] {
        args.push(
            media
                .join(format!("swift/{name}.swift"))
                .display()
                .to_string(),
        );
    }
    run_swift(&args, out)?;
    let mut device = Simulator::named("still-frames")?;
    let output = device.run_probe(&binary);
    device.delete()?;
    let output = output?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    Ok(())
}
