//! Several drawn canvases in one session, each with what is its own (LLP 1009).
#![cfg(target_os = "macos")]
use exact_macos::build::{emit_links, SelectedPlan};
use std::{fs, process::Command};

#[path = "../../../apple/tool/tests/fixtures/surface_asset.rs"]
mod surface_asset;

/// A function that the host's build writes.
fn hook<'a>(links: &'a str, name: &str) -> &'a str {
    let from = &links[links.find(&format!("@MainActor func {name}")).unwrap()..];
    &from[..from.find("\n}\n").unwrap() + 3]
}

#[test]
fn canvases_of_one_name_are_apart_and_a_fifth_is_refused() {
    let mut plan = SelectedPlan::default();
    (plan.worlds, plan.surfaces, plan.shaders) = (true, true, true);
    plan.surface_colours = true;
    plan.surface_platform = true;
    plan.scene_admission = true;
    let links = emit_links(&plan).1;
    let (_, members) = links
        .split_once("typealias SurfaceBase = MacWorldView")
        .unwrap();
    let (picture, _) = members.split_once("var takesSurfaceEvents").unwrap();
    let hooks = [
        "turnMacSurfaces",
        "drainMacWorldCommands",
        "forwardMacWorldKey",
    ];
    let world = include_str!("../swift/WorldView.swift");
    let between =
        |start: &str, end: &str| &world[world.find(start).unwrap()..world.find(end).unwrap()];
    let methods = [
        between(
            "  override var acceptsFirstResponder",
            "  override func makeBackingLayer",
        ),
        between("  private func drawablePixels", "  var windowVisible"),
        between("  var pictureScale", "  override func viewDidHide"),
        between(
            "  var shaderVisible",
            "  private func removeLifecycleObservers",
        ),
    ]
    .concat();
    let start = links.find("extension SurfaceView {").unwrap();
    let appearance_hook = &links[start..][..links[start..].find("\n}\n").unwrap() + 3];
    let (panes, platform) = include_str!("SurfacePanes.swift")
        .split_once("// Platform colours")
        .unwrap();
    let source = [
        appearance_hook,
        include_str!("../../../apple/surface/swift/SurfaceView.swift"),
        include_str!("../../../apple/surface/swift/MouseReader.swift"),
        &hooks.map(|name| hook(&links, name)).concat(),
        panes,
        "extension SessionView {",
        between(
            "  func answerMotion",
            "}\n\nextension SessionView {\n  override func flagsChanged",
        ),
        picture,
        "}",
    ]
    .join("\n")
    .replace("  // World view methods", &methods)
    .replace("NSAccessibility.post(", "note(")
    .replace("CACurrentMediaTime()", "heard.now")
    .replace("NSApp.isActive", "heard.active")
    .replace(
        "NSWorkspace.shared.accessibilityDisplayShouldReduceMotion",
        "heard.reduced",
    );
    // Each is the source with one fault, under names of its own.
    let variants = [
        ("Whole", "", ""),
        ("NoAppearance", appearance_hook, ""),
        (
            "NoNotification",
            "center.addObserver(self,",
            "// center.addObserver(self,",
        ),
        (
            "LightOnly",
            "let dark = macAppearanceIsDark(drawing)",
            "let dark = false",
        ),
        (
            "NoAccent",
            "return UInt64(dark ? row.dark : row.light)",
            "return nil",
        ),
        (
            "Once",
            "reader.rows = rows",
            "if reader.text != nil { return }\n    reader.rows = rows",
        ),
        (
            "ArgumentsOfTheFirst",
            "surface_args(session, node,",
            "surface_args(session, 1,",
        ),
        (
            "MessagesOfTheFirst",
            "postSurfaceEvent(node, message",
            "postSurfaceEvent(1, message",
        ),
        (
            "PostsToOne",
            "wv.sendCommand(msg)",
            "wv.sendCommand(msg); break",
        ),
        (
            "AnswersOneAsk",
            "while exact_session_motion_target",
            "if exact_session_motion_target",
        ),
        (
            "AnswersUnready",
            "ready = exact_world_gamepad_ready(handle, &enabled)",
            "ready = true",
        ),
        ("KeepsTheAnswer", "self?.take()", "_ = self"),
        (
            "AnyNumber",
            "running < Self.most",
            "running < Self.most + 1",
        ),
        (
            "UIKitClipping",
            "view.bounds.intersects(view.visibleRect)",
            "true",
        ),
        (
            "DrawOutside",
            "rect = rect.intersection(parent.bounds)",
            "break",
        ),
        ("ResetOnStyle", "if picture == nil", "if true"),
        ("RunSuspended", "visible && !suspended", "visible"),
        ("RunInactive", "shown && active", "shown"),
        ("IgnoreMotion", "&& !reduced", ""),
        ("IgnoreAlpha", "watch(\\.alphaValue)", ""),
        ("JumpAtBind", "(now - at) * rate", "(now - at) * next"),
        ("FullSize", "scale = max", "scale = 1 + 0 * max"),
        (
            "FullSizeOnWake",
            "if visible { updateDrawable(force: true) }",
            "if visible, let handle { exact_world_resize(handle, 200, 100, 1) }",
        ),
        (
            "ReadTwice",
            "if isShader { bindArguments() }",
            "bindArguments()",
        ),
        (
            "TrackPictures",
            "picture = SessionView.ShaderPicture()",
            "picture = SessionView.ShaderPicture(); listen()",
        ),
        (
            "InterceptWheel",
            "isShader && hit === self ? nil : hit",
            "hit",
        ),
        ("SkipChildren", "isShader && hit === self", "isShader"),
        ("UntypedAlpha", r#", type.elementsEqual("string".utf8)"#, ""),
        ("OutOfRange", "ratio <= 1", "ratio <= 2"),
        ("CountsTheEnded", "?.handle != nil }", " != nil }"),
        ("KeysToTheLast", "$0.key < $1.key", "$0.key > $1.key"),
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut compiler = Command::new("xcrun");
    compiler.args(["swiftc", "-swift-version", "5"]);
    let mut add = |name: &str, text: &str| {
        let path = dir.path().join(format!("{name}.swift"));
        fs::write(&path, text).unwrap();
        compiler.arg(path);
    };
    let mut runs =
        String::from("import AppKit\nMainActor.assumeIsolated {\n  _ = NSApplication.shared\n");
    for (name, from, to) in variants {
        assert!(source.contains(from), "{from}");
        let mut seeded = source.replacen(from, to, 1);
        if matches!(name, "Whole" | "NoNotification") {
            seeded.push_str(platform);
        }
        // UIKit relies on ancestor clipping alone. Exercise it without AppKit's visibleRect.
        if name == "DrawOutside" {
            seeded = seeded.replace("view.bounds.intersects(view.visibleRect)", "true");
        }
        let own = [
            "SurfaceView",
            "SurfaceInput",
            "SurfaceReader",
            "SessionView",
            "MacWorldView",
        ];
        for word in own
            .into_iter()
            .chain(hooks)
            .chain(["panesAreApart", "platformInPane"])
        {
            seeded = seeded.replace(word, &format!("{word}{name}"));
        }
        add(name, &seeded);
        if name == "NoNotification" {
            continue;
        }
        let right = matches!(name, "Whole" | "UIKitClipping");
        runs += &format!("  precondition(panesAreApart{name}() == {right}, \"{name}\")\n");
    }
    let drawing = include_str!("../swift/Text.swift");
    let appearance = &drawing[drawing.find("func macViewAppearance(").unwrap()
        ..drawing.find("class SceneDrawingView:").unwrap()];
    add(
        "SurfacePanesC",
        &format!("{}\n{appearance}", include_str!("SurfacePanesC.swift")),
    );
    runs += "  precondition(platformInPaneWhole())\n";
    runs += "  precondition(!platformInPaneNoNotification())\n}\n";
    add("main", &runs);
    surface_asset::compile(dir.path(), "macosx", "14.0");
    let binary = dir.path().join("probe");
    assert!(compiler.arg("-o").arg(&binary).status().unwrap().success());
    for contrast in ["NO", "YES"] {
        assert!(Command::new(&binary)
            .args(["-increaseContrast", contrast])
            .status()
            .unwrap()
            .success());
    }
}

#[test]
fn canvas_png_keeps_alpha_and_answers_in_command_order() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("capture");
    let status = Command::new("xcrun")
        .args([
            "swiftc",
            "-swift-version",
            "5",
            "../../apple/image-pipeline/ExactAppFiles.swift",
            "../../apple/surface/swift/CanvasCapture.swift",
            "tests/CanvasCaptureTest.swift",
            "-o",
        ])
        .arg(&binary)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(binary)
        .arg(dir.path())
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "links four standalone Apple apps with Xcode"]
fn surface_colour_without_scopes() {
    // The hourly guard refuses a compiler wrapper outside the checkout's target directory.
    let dir = tempfile::tempdir_in(exact_apple_tool::root().join("target")).unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{
      "app":{"id":"org.example.board","name":"Board"},
      "host":{"ios":{},"macos":{}},
      "surfaces":{"board":"board_view::Board"}
    }"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r##"component BoardApp:
  view:
    canvas surface=board(background=color("#123456")) width=48 height=48
"##,
    )
    .unwrap();
    let surface = exact_apple_tool::root().join("gpu/surface");
    fs::write(
        app.join("Cargo.toml"),
        format!(
            r#"[workspace]
[package]
name = "board-view"
version = "0.1.0"
edition = "2024"
[dependencies]
exact-gpu-surface = {{ path = {surface:?} }}
"#
        ),
    )
    .unwrap();
    fs::create_dir(app.join("src")).unwrap();
    fs::write(
        app.join("src/lib.rs"),
        r#"use exact_gpu_surface::*;
pub struct Board([f32; 4]);
impl Surface for Board {
    const ARGS: &'static [Arg] = &[Arg::color("background")];
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(_: &mut Cx) -> Result<Self, Refusal> { Ok(Self([0.; 4])) }
    fn device(&mut self, _: &mut Gpu<'_>) -> Result<(), Refusal> { Ok(()) }
    fn args(&mut self, args: &Args, _: &mut Cx) -> Result<(), Refusal> {
        self.0 = args.color("background")?.map(|v| f32::from(v) / 255.);
        Ok(())
    }
    fn draw(&mut self, _: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        gpu.pass(self.0, |_| {})?;
        Ok(Next::Rest)
    }
}
"#,
    )
    .unwrap();
    for release in [false, true] {
        let mac = exact_macos::MacosBuildOptions {
            release,
            unsigned: true,
            ..Default::default()
        };
        exact_macos::build::build_app(app, &mac).unwrap();
        let ios = exact_apple_tool::build::Options {
            simulator: true,
            development: !release,
            reference: false,
        };
        exact_apple_tool::build::build_app_from(ios, "surface-colour", &app.join("app.contract"))
            .unwrap();
    }
}
