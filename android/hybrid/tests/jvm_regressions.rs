//! The hybrid JVM check compiles the full host and its stubs against Android 36.
//! The app file reader needs only the JDK and Kotlin.

#[path = "jvm/tools.rs"]
mod tools;

#[cfg(exact_android_open_url)]
mod wire;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn collect_files(dir: &Path, ext: &str, exclude_suffix: Option<&str>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|d| d.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_files(&path, ext, exclude_suffix, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some(ext) {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if exclude_suffix.is_none_or(|suf| !name.ends_with(suf)) {
                out.push(path);
            }
        }
    }
}

fn run_checked(cmd: &mut Command, label: &str) -> String {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn {label}: {e}"));
    let stdout = tools::diagnostic(&out.stdout);
    let stderr = tools::diagnostic(&out.stderr);
    assert!(
        out.status.success(),
        "{label} failed ({}):\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
    stdout
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn native_event_tags() -> [u64; 4] {
    let scene: serde_json::Value =
        serde_json::from_str(include_str!("../../../scene/tables/scene.json")).unwrap();
    let events = scene["native_events"].as_array().unwrap();
    ["pan", "pan-release", "pan-cancel", "image-error"].map(|name| {
        events
            .iter()
            .find(|row| row[0] == name)
            .unwrap_or_else(|| panic!("missing native event {name}"))[1]
            .as_u64()
            .unwrap()
    })
}

#[test]
fn preview_and_product_select_their_canvas_listeners() {
    // Exercise the plan-to-host branch used to build the Android library and its Kotlin facade.
    let script = include_str!("../build.sh");
    let start = script.find("links=\"\"\n").unwrap();
    let end = script[start..].find("sysroot=\"\"\n").unwrap();
    let select = format!(
        "{}\nprintf '%s\\n' \"$has_pan\" \"$has_image_events\" \"$rustflags\"",
        &script[start..start + end]
    );
    for product in [false, true] {
        for (images, errors) in [(false, false), (true, false), (true, true)] {
            for (pan, patterns) in [(false, false), (false, true), (true, false), (true, true)] {
                let bit = |value: bool| if value { "1" } else { "0" };
                let out = Command::new("sh")
                    .args(["-eu", "-c", &select])
                    .env("stage", ".")
                    .env("use_core", "1")
                    .env("profile", if product { "release" } else { "host-dev" })
                    .env("has_native_views", "1")
                    .env("has_local_calls", "0")
                    .env("installed", "1")
                    .env("export_kit", "")
                    .env("rustflags", "")
                    .env("has_images", bit(images))
                    .env("has_image_events", bit(errors))
                    .env("has_pan", bit(pan))
                    .env("has_border_patterns", bit(patterns))
                    .env("has_shadows", bit(!patterns))
                    .output()
                    .unwrap();
                assert!(out.status.success(), "{:?}", out.stderr);
                let output = String::from_utf8(out.stdout).unwrap();
                let mut lines = output.lines();
                assert_eq!(lines.next(), Some(bit(!product || pan)));
                assert_eq!(lines.next(), Some(bit(images && (!product || errors))));
                let flags = lines.next().unwrap();
                let includes = |cfg| flags.split_ascii_whitespace().any(|flag| flag == cfg);
                assert_eq!(includes("exact_core_product"), product);
                assert_eq!(includes("exact_android_shadows"), !product || !patterns);
                assert_eq!(includes("exact_canvas_image_events"), product && errors);
                assert_eq!(includes("exact_canvas_pans"), product && pan);
                assert_eq!(
                    includes("exact_android_border_patterns"),
                    !product || patterns
                );
            }
        }
    }
}

#[test]
fn android_delivery_matches_the_native_event_table() {
    let pan = include_str!("../app/src/main/java/exact/android/pan/LayoutPan.kt");
    let image = include_str!("../app/src/main/java/exact/android/images/ImageResults.kt");
    let names = [
        (pan, "PAN"),
        (pan, "PAN_RELEASE"),
        (pan, "PAN_CANCEL"),
        (image, "IMAGE_ERROR"),
    ];
    for ((source, name), tag) in names.into_iter().zip(native_event_tags()) {
        let constant = format!("const val {name} = {tag}");
        assert!(
            source.lines().any(|line| line.ends_with(&constant)),
            "missing {constant}"
        );
    }
}

fn remove_unused_stubs(jdk: &tools::Jdk, classes: &Path, native_views: bool) {
    let dir = classes.join("exact/android");
    let deleted: Vec<_> = include_str!("../build.sh")
        .split('"')
        .filter_map(|arg| arg.strip_prefix("$stage/classes/exact/android/"))
        .filter(|file| {
            file.ends_with("StubKt.class")
                || matches!(
                    *file,
                    "PlacementStub.class" | "PlacementNative.class" | "SceneCommandsKt.class"
                )
        })
        .filter(|file| dir.join(file).is_file())
        .collect();
    assert!(deleted.iter().any(|name| name.starts_with("images/")));
    for name in [
        "ExactPickerHostStubKt.class",
        "ListRevealsStubKt.class",
        "FieldCommandsStubKt.class",
        "PlacementStubKt.class",
        "PlacementStub.class",
        "PlacementNative.class",
        "SceneCommandsKt.class",
        "ImageEventsStubKt.class",
        "OpenUrlStubKt.class",
        "ExactGradientsStubKt.class",
        "BorderPatternsStubKt.class",
        "BoxShadowsStubKt.class",
    ] {
        assert!(deleted.contains(&name), "missing {name} in {classes:?}");
    }
    for file in &deleted {
        fs::remove_file(dir.join(file)).unwrap();
    }

    // Class loading is lazy. Inspect instructions and type descriptors, including
    // the decoder, off-screen paths, and any native or video hosts we selected.
    let mut hosts = vec![
        "exact.android.ExactActivity",
        "exact.android.ExactCanvasView",
        "exact.android.CanvasFling",
        "exact.android.CanvasPrimitives",
        "exact.android.SceneNode",
        "exact.android.CanvasScrollReports",
        "exact.android.FieldScrollLayout",
        "exact.android.FieldScrollLayout$Contact",
        "exact.android.GestureController",
        "exact.android.CanvasHitResult",
        "exact.android.SceneState",
        "exact.android.SceneImageDemandKt",
        "exact.android.images.ImageStore",
        "exact.android.ExactVideoHost",
    ];
    if native_views {
        hosts.extend([
            "exact.android.NativeHandoff",
            "exact.android.ExactNativeViewHost",
            "exact.android.ExactNativeContainer",
        ]);
    }
    if dir.join("ExactVideoHost$Companion.class").is_file() {
        hosts.push("exact.android.ExactVideoHost$Companion");
    }
    let code = run_checked(
        jdk.command("javap")
            .args(["-p", "-c", "-s", "-classpath"])
            .arg(classes)
            .args(hosts),
        "javap on the listener-free host",
    );
    for file in deleted {
        let class = file.strip_suffix(".class").unwrap();
        let name = format!("exact/android/{class}");
        let class_ref = format!("class {name}");
        assert!(
            !code.contains(&format!("{name}."))
                && !code.contains(&format!("L{name};"))
                && !code.lines().any(|line| line.ends_with(&class_ref)),
            "reference to removed {class}"
        );
    }
    for helper in [
        "beginLayoutPan",
        "startPanVelocity",
        "rememberPanDown",
        "discardPans",
        "continueLayoutPan",
        "cancelLayoutPan",
        "interruptPan",
        "retireChangedPan",
        "finishInterruptedPan",
        "refreshLayoutPans",
        "includePan",
        "hasLayoutPan",
        "captureImageNode",
        "suspendImageEvents",
        "bindImageEvents",
        "choosePan",
        "replacePattern",
        "readBorderPatterns",
        "readBoxShadows",
        "shadowOverflow",
        "drawBoxShadows",
        "clearShadows",
        "drawPattern",
        "bindPattern",
    ] {
        assert!(!code.contains(helper), "listener-free host kept {helper}");
    }
}

#[test]
#[ignore = "compiles Android hybrid Kotlin host against android-36/android.jar and runs AndroidHybridRegressionTest on the JVM"]
fn android_hybrid_kotlin_compiles_full_and_stub_and_passes_jvm_regressions() {
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let android_jar = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);

    let root = repo_root();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-android-jvm-{}-{nanos}", std::process::id())),
    );
    let shell_classes = stage.0.join("shell-classes");
    let stub_android_classes = stage.0.join("stub-android-classes");
    let full_classes = stage.0.join("full-classes");
    let stub_classes = stage.0.join("stub-classes");
    for d in [
        &shell_classes,
        &stub_android_classes,
        &full_classes,
        &stub_classes,
    ] {
        fs::create_dir_all(d).unwrap();
    }

    let mut shell_java = Vec::new();
    collect_files(
        &root.join("android/shell/java"),
        "java",
        None,
        &mut shell_java,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&shell_classes)
            .args(&shell_java),
        "javac android/shell/java",
    );

    let mut jvm_stubs = Vec::new();
    collect_files(
        &root.join("android/hybrid/tests/jvm/stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    // The image fixture supplies Context and uses the shared AssetManager.
    jvm_stubs.retain(|p| !p.ends_with("android/content/Context.java"));
    collect_files(
        &root.join("android/hybrid/tests/jvm/image_stubs"),
        "java",
        None,
        &mut jvm_stubs,
    );
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&android_jar)
            .arg("-d")
            .arg(&stub_android_classes)
            .args(&jvm_stubs),
        "javac jvm stubs",
    );

    let mut full_kt = Vec::new();
    collect_files(
        &root.join("android/hybrid/app/src/main/java"),
        "kt",
        Some("Stub.kt"),
        &mut full_kt,
    );
    full_kt.push(root.join("android/hybrid/app/src/main/java/exact/android/ExactProtocolStub.kt"));
    full_kt.push(root.join("modules/packages/clipboard/android/ClipboardText.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/AndroidHybridRegressionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OwnerAndMeasurementTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/OwnerSettleWaitersTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/url/Grants.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GeometryProjectionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GrowingFieldTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListRevealsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ScrollSnapTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/Wave3AccessibilityTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DatePickerTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageEventsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoCanvasTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ImageLifecycleTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/LayoutPanTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/PageMotionTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/SymbolPlacementTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/CanvasFlingTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/BorderPatternsTest.kt"));
    let shadows = stage.0.join("ShadowWire.kt");
    fs::write(&shadows, exact_scene::SHADOW_KOTLIN).unwrap();
    full_kt.push(shadows);
    full_kt.push(root.join("android/hybrid/tests/jvm/BoxShadowTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/TextBaselinePhaseTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/ListPlacementTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/WallClockTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/VideoControlsTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/DialogSheetTest.kt"));
    full_kt.push(root.join("android/hybrid/tests/jvm/GradientCanvasTest.kt"));
    let full_cp = std::env::join_paths([&android_jar, &shell_classes, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&full_cp)
            .args(&full_kt)
            .arg("-d")
            .arg(&full_classes),
        "kotlinc full + AndroidHybridRegressionTest",
    );

    // Run the compiled controller and canvas with framework, image and JNI stand-ins.
    let gesture_classes = stage.0.join("gesture-classes");
    let mut gestures = vec![root.join("android/hybrid/tests/jvm/GestureHandoffTest.java")];
    collect_files(
        &root.join("android/hybrid/tests/jvm/nv_stubs"),
        "java",
        None,
        &mut gestures,
    );
    gestures.push(root.join("android/hybrid/tests/jvm/stubs/android/graphics/Matrix.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/stubs/android/widget/OverScroller.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/image_stubs/android/util/LruCache.java"));
    collect_files(
        &root.join("android/hybrid/tests/jvm/gesture_stubs"),
        "java",
        None,
        &mut gestures,
    );
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasHandoffTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/CanvasContactTest.java"));
    gestures.push(root.join("android/hybrid/tests/jvm/PhotoTimingTest.java"));
    let gesture_cp =
        std::env::join_paths([&full_classes, &stdlib, &android_jar, &shell_classes]).unwrap();
    run_checked(
        jdk.command("javac")
            .args(["--release", "17", "-cp"])
            .arg(&gesture_cp)
            .arg("-d")
            .arg(&gesture_classes)
            .args(&gestures),
        "javac GestureHandoffTest",
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(
                std::env::join_paths([
                    &gesture_classes,
                    &full_classes,
                    &stdlib,
                    &android_jar,
                    &shell_classes,
                ])
                .unwrap(),
            )
            .arg("exact.android.GestureHandoffTest"),
        "java GestureHandoffTest",
    );

    let mut stub_kt = Vec::new();
    for entry in fs::read_dir(root.join("android/hybrid/app/src/main/java/exact/android")).unwrap()
    {
        let p = entry.unwrap().path();
        if p.extension().and_then(|s| s.to_str()) == Some("kt") {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name != "Tier2Shaper.kt" {
                stub_kt.push(p);
            }
        } else if p.ends_with("vectors") {
            // RouteSheetStub belongs to the dialog host. The plain host has its own dialog stub.
            stub_kt.push(p.join("BoundPathStub.kt"));
        }
    }
    stub_kt.sort();
    let stub_cp = std::env::join_paths([&android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_kt)
            .arg("-d")
            .arg(&stub_classes),
        "kotlinc core stub variant",
    );

    let plain_test_src = stage.0.join("PlainStubParityTest.kt");
    fs::write(
        &plain_test_src,
        r#"package exact.android

import android.view.View

object PlainStubParityTest {
    @JvmStatic
    fun main(args: Array<String>) {
        check(!IMAGE_EVENTS && !LAYOUT_PANS)
        check(exact.android.images.ImageStore::class.java.superclass == Any::class.java)
        check(exact.android.images.ImageDemandSpec::class.java.declaredFields.map { it.name }.toSet() ==
            setOf("url", "widthPx", "heightPx", "fit", "priority"))
        check(!ROOT_SETTINGS)
        check(!EXACT_NATIVE_VIEWS_ENABLED) { "stub build must compile with EXACT_NATIVE_VIEWS_ENABLED=false" }
        check(!EXACT_FIELD_SIZING_ENABLED) { "stub build must compile with EXACT_FIELD_SIZING_ENABLED=false" }
        check(!EXACT_WALL_CLOCK) { "stub build must compile with EXACT_WALL_CLOCK=false" }
        check(!SCROLL_SNAP)
        check(!LIST_REVEALS && !FIELD_COMMANDS && !LIST_PLACEMENT)
        check(!CANVAS_BORDER_PATTERNS && !EXACT_GRADIENTS_ENABLED)
        val s = SceneState()
        val empty = java.nio.ByteBuffer.allocate(45).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        check(s.applyDelta(empty.putLong(1L).putInt(1).put(1.toByte()).array()) == null)
        val rail = SceneNode(4).apply {
            width = 240f
            contentWidth = 720f
            scrollX = 156f
        }
        val scroller = android.widget.OverScroller(null)
        check(!scroller.releaseScroll(s, rail, true, 0f, 50, 1f))
        check(scroller.releaseScroll(s, rail, true, 400f, 50, 1f) && scroller.finalX == 256)
        // A plain canvas defers quiet samples without allocating a pending map.
        rail.flags = FLAG_SCROLLS or FLAG_DIALOG_ROOT
        rail.height = 60f
        rail.reportsScrollX = true
        rail.quietLo = 0f
        rail.quietHi = 240f
        val sheet = SceneState().apply { nodes[rail.id] = rail }
        val sent = mutableListOf<Float>()
        val queue = CanvasScrollReports(sheet) { _, x -> sent.add(x) }
        queue.queueWrites(rail.id)
        queue.offer(rail, force = false)
        rail.opacity = 0f
        queue.flush()
        check(sent.isEmpty()) { "the hidden rail settled in a plain canvas" }
        rail.opacity = 0.5f
        queue.offer(rail, force = false)
        queue.flush()
        check(sent == listOf(156f)) { "the visible sheet lost its own rail" }
        val p = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            opacity = 0.5f
            children = intArrayOf(2, 3)
        }
        val vid = SceneNode(2).apply {
            parentId = 1
            kind = KIND_VIDEO
            width = 100f
            height = 100f
        }
        val roundedCover = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFFFF0000.toInt()
            radiusTL = 24f
            radiusTR = 24f
            radiusBR = 24f
            radiusBL = 24f
        }
        s.nodes[1] = p
        s.nodes[2] = vid
        s.nodes[3] = roundedCover
        s.roots = intArrayOf(1)
        // Plain video app keeps accumulated parentAlpha occlusion so rounded cover inside a 0.5 group never retires visible video.
        check(!s.coveredByLaterSibling(2, 0f, 0f, 100f, 100f, strictOpaqueUnrounded = EXACT_NATIVE_VIEWS_ENABLED)) {
            "plain stub build must not retire video under rounded cover inside translucent group"
        }
        check(!s.isOverflowAncestor(1)) { "plain stub build disables overflow ancestry" }
        check(!s.gradients.hasGradient(1) && !s.gradients.isOpaque(1)) { "plain stub build disables gradients" }
        val btn = SceneNode(4).apply {
            parentId = 1
            kind = KIND_BUTTON
            x = 120f
            y = 10f
            width = 60f
            height = 40f
            flags = FLAG_PRESSABLE
            label = "Tap"
        }
        s.nodes[4] = btn
        p.children = intArrayOf(2, 3, 4)
        check(hitTestScene(s, 0, { null }, 150f, 30f).pressableId == 4) { "plain stub hitTest hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 150f, 30f, 200f, 200f) == 4) { "plain stub TalkBack hitVirtualAt hits button" }
        check(CanvasAccessibility.hitVirtualAt(s, 50f, 50f, 200f, 200f) == View.NO_ID) { "plain stub TalkBack hitVirtualAt returns NO_ID on non-exposable box" }
        // Plain stub build preserves baseline zero-size occlusion stop and baseline opaque-child check.
        val sZero = SceneState()
        sZero.nodes[1] = SceneNode(1).apply {
            kind = KIND_BOX
            width = 200f
            height = 200f
            children = intArrayOf(2, 3)
        }
        sZero.nodes[2] = SceneNode(2).apply {
            parentId = 1
            kind = KIND_BOX
            width = 80f
            height = 80f
        }
        sZero.nodes[3] = SceneNode(3).apply {
            parentId = 1
            kind = KIND_BOX
            width = 0f
            height = 0f
            children = intArrayOf(4)
        }
        sZero.nodes[4] = SceneNode(4).apply {
            parentId = 3
            kind = KIND_BOX
            width = 80f
            height = 80f
            bgColor = 0xFF000000.toInt()
        }
        sZero.roots = intArrayOf(1)
        check(!sZero.coveredByLaterSibling(2, 0f, 0f, 80f, 80f)) {
            "plain stub build keeps baseline zero-size occlusion early exit"
        }
        val parentBox = SceneNode(10).apply {
            kind = KIND_BOX
            width = 100f
            height = 100f
            children = intArrayOf(11)
        }
        val opaqueChild = SceneNode(11).apply {
            parentId = 10
            kind = KIND_BOX
            width = 100f
            height = 100f
            bgColor = 0xFF000000.toInt()
        }
        val sOcc = SceneState().apply {
            nodes[10] = parentBox
            nodes[11] = opaqueChild
            roots = intArrayOf(10)
        }
        val movedGt = GestureController.TransformState().apply { tx = 40f }
        check(isNodeOccludedByOpaqueChild(sOcc, parentBox, false, 0, false) { if (it == 11) movedGt else null }) {
            "plain stub build keeps baseline opaque-child check"
        }
        println("PlainStubParityTest passed")
    }
}
"#,
    )
    .unwrap();
    let plain_test_classes = stage.0.join("plain-test-classes");
    fs::create_dir_all(&plain_test_classes).unwrap();
    let plain_compile_cp = std::env::join_paths([&stub_classes, &android_jar, &stdlib]).unwrap();
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&plain_compile_cp)
            .arg(format!("-Xfriend-paths={}", stub_classes.display()))
            .arg(&plain_test_src)
            .arg("-d")
            .arg(&plain_test_classes),
        "kotlinc PlainStubParityTest against stub_classes",
    );
    // Run plain-app behavior after stripping the same inline facades as build.sh.
    remove_unused_stubs(&jdk, &stub_classes, false);
    let android = stub_classes.join("exact/android");
    assert!(!android.join("SettingsStubKt.class").exists());
    assert!(!android.join("ExactWallClockStubKt.class").exists());
    assert!(!android.join("ScrollSnapStubKt.class").exists());
    assert!(!android.join("SettingsNative.class").exists());
    // D8 keeps unused methods and the callbacks Kotlin generates for them.
    for entry in fs::read_dir(&android).unwrap() {
        let file = entry.unwrap().path();
        if file.extension().is_some_and(|ext| ext == "class") {
            let bytes = fs::read(&file).unwrap();
            for name in [
                "readSceneCommands",
                "applyFieldCommand",
                "focusCommand",
                "ExactGradientsStubKt",
                "FieldCommandsStubKt",
                "ListRevealsStubKt",
            ] {
                if bytes
                    .windows(name.len())
                    .any(|part| part == name.as_bytes())
                {
                    // Inlining can leave a source map entry for an erased facade.
                    let code = run_checked(
                        jdk.command("javap").args(["-p", "-c", "-s"]).arg(&file),
                        "javap on a possible plain host reference",
                    );
                    assert!(
                        !code.contains(name),
                        "plain host retained {name} in {file:?}"
                    );
                }
            }
        }
    }
    for (classes, selected) in [(&full_classes, true), (&stub_classes, false)] {
        for name in ["LinkRole", "LinkRoleKt"] {
            let link = classes.join(format!("exact/android/{name}.class"));
            assert_eq!(link.exists(), selected, "{name} in {classes:?}");
        }
        // The Kotlin source map can name the inlined stub even when no call remains.
        let code = run_checked(
            jdk.command("javap")
                .args(["-p", "-c", "-classpath"])
                .arg(classes)
                .arg("exact.android.CanvasAccessibility"),
            "javap on the accessibility provider",
        );
        for (helper, expected) in [("LinkRoleKt", selected), ("LinkRoleStubKt", false)] {
            let call = format!("exact/android/{helper}.applyLinkRole:");
            assert_eq!(
                code.contains(&call),
                expected,
                "{helper} call in {classes:?}"
            );
        }
        let host = classes.join("exact/android");
        for name in [
            "GrowingEditText.class",
            "OpenUrlNative.class",
            "RowDestination.class",
        ] {
            assert_eq!(host.join(name).exists(), selected, "{name} in {classes:?}");
        }
        // Source maps name the inline stub even when no instruction calls it.
        let activity = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("ExactActivity.class")),
            "javap ExactActivity",
        );
        assert_eq!(activity.contains("OpenUrlKt.drainOpenUrls:"), selected);
        assert!(!activity.contains("OpenUrlStubKt."));
        let app = fs::read(host.join("ExactApplication.class")).unwrap();
        for name in ["SettingsKt", "createApp", "getSharedPreferences"] {
            let present = app.windows(name.len()).any(|part| part == name.as_bytes());
            assert_eq!(present, selected, "{name} in {classes:?}");
        }
    }
    let image_classes = stage.0.join("image-classes");
    let java = root.join("android/hybrid/app/src/main/java/exact/android");
    let mut image_kt = stub_kt.clone();
    image_kt.retain(|p| !p.ends_with("ImageStoreStub.kt") && !p.ends_with("ExactSymbolStub.kt"));
    image_kt.push(java.join("symbols/ExactSymbolRenderer.kt"));
    image_kt.push(java.join("images/AppFiles.kt"));
    image_kt.push(java.join("images/ImageStore.kt"));
    image_kt.push(java.join("images/ImageDiskCache.kt"));
    image_kt.push(root.join("android/hybrid/compile/ImageResultsStub.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&image_kt)
            .arg("-d")
            .arg(&image_classes),
        "kotlinc images without handlers",
    );
    assert!(image_classes
        .join("exact/android/images/ImageResultsStubKt.class")
        .exists());
    remove_unused_stubs(&jdk, &image_classes, false);
    for classes in [&stub_classes, &image_classes] {
        assert!(!classes
            .join("exact/android/ImageEventsStubKt.class")
            .exists());
        for owner in ["ImageEventHost", "ImageTarget"] {
            assert!(!classes
                .join(format!("exact/android/images/{owner}.class"))
                .exists());
        }
        let mut plain_classes = Vec::new();
        collect_files(classes, "class", None, &mut plain_classes);
        for class in plain_classes {
            let bytes = fs::read(&class).unwrap();
            for absent in [
                "ImageEventsStubKt",
                "ImageResultsStubKt",
                "ImageResults",
                "ImageRequest",
                "ImageDelivery",
                "suspendImageEvents",
                "bindImageEvents",
            ] {
                assert!(
                    !bytes.windows(absent.len()).any(|s| s == absent.as_bytes()),
                    "plain app references {absent} in {class:?}"
                );
            }
        }
    }
    let plain_gesture_cp = std::env::join_paths([
        &gesture_classes,
        &stub_classes,
        &stdlib,
        &android_jar,
        &shell_classes,
    ])
    .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(plain_gesture_cp)
            .arg("exact.android.CanvasContactTest"),
        "java CanvasContactTest without native views or list placement",
    );
    let plain_run_cp = std::env::join_paths([
        &stub_android_classes,
        &plain_test_classes,
        &stub_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let plain_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&plain_run_cp)
            .arg("exact.android.PlainStubParityTest"),
        "java PlainStubParityTest (stub variant with ExactNativeViewHostStubKt.class deleted)",
    );
    assert!(
        plain_stdout.contains("PlainStubParityTest passed"),
        "unexpected PlainStubParityTest output: {plain_stdout}"
    );

    // Video and bitmap support are selected independently of native views and listeners.
    let android = root.join("android/hybrid/app/src/main/java/exact/android");
    for bitmaps in [false, true] {
        let variant = if bitmaps {
            "video-bitmaps"
        } else {
            "video-only"
        };
        let classes = stage.0.join(variant);
        let mut sources = stub_kt.clone();
        sources.retain(|p| !p.ends_with("ExactVideoHostStub.kt"));
        sources.push(android.join("video/ExactVideoHost.kt"));
        sources.push(android.join("video/ExactVideoControlsStub.kt"));
        sources.push(android.join("video/VideoGeometry.kt"));
        if bitmaps {
            sources.retain(|p| {
                !p.ends_with("ImageStoreStub.kt") && !p.ends_with("ExactSymbolStub.kt")
            });
            sources.push(android.join("symbols/ExactSymbolRenderer.kt"));
            sources.push(android.join("images/AppFiles.kt"));
            sources.push(android.join("images/ImageStore.kt"));
            sources.push(android.join("images/ImageDiskCache.kt"));
            sources.push(root.join("android/hybrid/compile/ImageResultsStub.kt"));
        }
        sources.push(root.join("android/hybrid/tests/jvm/VideoCanvasTest.kt"));
        sources.sort();
        run_checked(
            kotlinc()
                .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
                .arg(&stub_cp)
                .args(&sources)
                .arg("-d")
                .arg(&classes),
            &format!("kotlinc {variant} + VideoCanvasTest"),
        );
        assert!(classes
            .join("exact/android/ExactVideoHost$Companion.class")
            .is_file());
        remove_unused_stubs(&jdk, &classes, false);
        let cp = std::env::join_paths([
            &stub_android_classes,
            &plain_test_classes,
            &classes,
            &android_jar,
            &stdlib,
        ])
        .unwrap();
        for (test, expected) in [
            ("PlainStubParityTest", "PlainStubParityTest passed"),
            ("VideoCanvasTest", "VideoCanvasTest: all 10 suites passed"),
        ] {
            let stdout = run_checked(
                jdk.command("java")
                    .arg("-cp")
                    .arg(&cp)
                    .arg(format!("exact.android.{test}")),
                &format!("java {test} on {variant} without listeners"),
            );
            assert!(
                stdout.contains(expected),
                "unexpected {variant} {test} output: {stdout}"
            );
        }
    }

    // An embedded view can hand a drag to scrolling even when no layout pan was linked.
    let native_classes = stage.0.join("native-without-pans");
    // Exercise nested RVL1 reports with the list presenter absent, as in a selected app.
    stub_kt.retain(|p| {
        !p.ends_with("ExactNativeViewHostStub.kt") && !p.ends_with("CanvasRevealStub.kt")
    });
    stub_kt.push(android.join("reveal/CanvasReveal.kt"));
    stub_kt.push(android.join("reveal/RevealGeometry.kt"));
    collect_files(&android.join("nativeviews"), "kt", None, &mut stub_kt);
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(&stub_cp)
            .args(&stub_kt)
            .arg("-d")
            .arg(&native_classes),
        "kotlinc native views without pan or image listeners",
    );
    remove_unused_stubs(&jdk, &native_classes, true);
    let reveal_cp = std::env::join_paths([
        &gesture_classes,
        &native_classes,
        &stdlib,
        &android_jar,
        &shell_classes,
    ])
    .unwrap();
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(reveal_cp)
            .arg("exact.android.CanvasHandoffTest"),
        "java CanvasHandoffTest with RVL1 only",
    );
    let run_cp = std::env::join_paths([
        &stub_android_classes,
        &full_classes,
        &shell_classes,
        &android_jar,
        &stdlib,
    ])
    .unwrap();
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.AndroidHybridRegressionTest")
            .args(native_event_tags().map(|n| n.to_string()))
            .arg(root.join("android/hybrid/app/proguard-rules.pro")),
        "java AndroidHybridRegressionTest",
    );
    assert!(
        stdout.contains("AndroidHybridRegressionTest passed"),
        "unexpected JVM output: {stdout}"
    );
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.ListPlacementTest"),
        "java ListPlacementTest",
    );
    let video_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoCanvasTest"),
        "java VideoCanvasTest",
    );
    assert!(
        video_stdout.contains("VideoCanvasTest: all 10 suites passed"),
        "unexpected VideoCanvasTest output: {video_stdout}"
    );
    let wall_clock_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.WallClockTest"),
        "java WallClockTest",
    );
    assert!(
        wall_clock_stdout.contains("WallClockTest passed"),
        "unexpected WallClockTest output: {wall_clock_stdout}"
    );
    let gradient_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.GradientCanvasTest"),
        "java GradientCanvasTest",
    );
    assert!(
        gradient_stdout.contains("GradientCanvasTest: all 6 suites passed"),
        "unexpected GradientCanvasTest output: {gradient_stdout}"
    );
    let video_controls_stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(&run_cp)
            .arg("exact.android.VideoControlsTest"),
        "java VideoControlsTest",
    );
    assert!(
        video_controls_stdout.contains("VideoControlsTest: all 13 suites passed"),
        "unexpected VideoControlsTest output: {video_controls_stdout}"
    );
}

// Build and test exact-android with --cfg exact_android_canvas --cfg exact_android_open_url.
// Point EXACT_ANDROID_JNI at the resulting host cdylib.
#[cfg(exact_android_open_url)]
#[test]
#[ignore = "loads the selected hybrid JNI library into the desktop JVM"]
fn open_url_across_jni() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let android_jar = tools::android_jar(36, false);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let lib = PathBuf::from(std::env::var_os("EXACT_ANDROID_JNI").expect("set EXACT_ANDROID_JNI"));
    let root = repo_root().join("android/hybrid");
    let stage = TempDir(std::env::temp_dir().join(format!("exact-url-{}", std::process::id())));
    fs::create_dir(&stage.0).unwrap();
    let jar = stage.0.join("url.jar");
    let mut sources = Vec::new();
    collect_files(&root.join("tests/jvm/url"), "kt", None, &mut sources);
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths([&android_jar, &stdlib]).unwrap())
            .arg(root.join("app/src/main/java/exact/android/url/OpenUrl.kt"))
            .args(sources)
            .arg("-d")
            .arg(&jar),
        "kotlinc OpenUrlTest",
    );
    let mut ids = Vec::new();
    for (name, update) in [("command", ""), ("update", "    label = \"Done\"\n")] {
        let plan = contract::compile(&format!(
            r#"
routes nav
  home "/" Home
    when signedIn else redirect login
  login "/login" Login
  notfound NotFound

component App
  state signedIn = true
  action signOut
    signedIn = false
    nav = reset(nav, "/login")
  provide
    signOut = signOut
  view
    main width="100%" height="100%"
      outlet

component Home
  state label = "Open"
  action go
{update}    openURL("app-settings:")
    openURL("https://example.com")
    openURL("EDITOR://item/🚀")
  inject
    signOut: action
  view
    column
      button press=go testId="open"
        text label
      button press=signOut testId="sign-out"
        text "Sign Out"

component Login
  view
    text "Please Sign In"

component NotFound
  props
    url: string
  view
    text url
"#
        ))
        .unwrap();
        assert!(!plan.route_guards.is_empty());
        let bytes = plan.encode();
        fs::write(stage.0.join(format!("{name}.plan")), &bytes).unwrap();
        let app = exact_android::window::AndroidApp::from_bytes(&bytes).unwrap();
        let mut session = exact_android::Session::new_in_app(
            &app,
            1,
            true,
            false,
            "/",
            None,
            exact_engine_api::Viewport {
                width: 390.0,
                height: 844.0,
                font: 16.0,
            },
            Default::default(),
            exact_android::FixedMeasure,
            || {},
        )
        .unwrap();
        let mut mirror = wire::Mirror::default();
        mirror.apply(session.take_delta().unwrap());
        for test_id in ["open", "sign-out"] {
            let id = mirror.by_test_id(test_id).unwrap();
            ids.push((id, mirror.nodes[&id].generation));
        }
    }
    assert_eq!(ids[..2], ids[2..]);
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([jar, android_jar, stdlib]).unwrap())
            .arg("exact.android.OpenUrlTest")
            .arg(lib.canonicalize().unwrap())
            .arg(&stage.0)
            .args(
                ids[..2]
                    .iter()
                    .flat_map(|(id, generation)| [id.to_string(), generation.to_string()]),
            ),
        "java OpenUrlTest",
    );
}

/// Each seeded copy needs its own package so the JVM can load it alongside the real reader.
#[test]
#[ignore = "compiles the Android app file reader with kotlinc and runs AppFilesTest on the JVM"]
fn app_files_resolve_like_apple_and_refuse_each_seed() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let root = repo_root().join("android/hybrid");
    let reader = root.join("app/src/main/java/exact/android/images/AppFiles.kt");
    let source = fs::read_to_string(&reader).unwrap();
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-app-files-{}-{nanos}", std::process::id())),
    );
    fs::create_dir_all(&stage.0).unwrap();
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(&stdlib)
        .arg(&reader);
    let seeds = [
        ("dots", r#" || it == "..""#, ""),
        ("backslash", r" || it == '\\'", ""),
        (
            "links",
            "BasicFileAttributes::class.java, LinkOption.NOFOLLOW_LINKS)",
            "BasicFileAttributes::class.java)",
        ),
        ("percent", " || it == '%'", ""),
        ("limit", " || size > limit", ""),
        ("roots", r#"File(cacheDir, "tmp")"#, "cacheDir"),
        ("cancelled", "if (!current()) return false", ""),
        ("unmount", "held.keys.retainAll { urlOf(it) in shown }", ""),
        ("misses", "        missed.clear()\n", ""),
    ];
    for (name, from, to) in seeds {
        assert_eq!(source.matches(from).count(), 1, "{name} seed");
        let seeded = source.replacen(
            "package exact.android.images\n",
            &format!("package exact.android.images.{name}\n"),
            1,
        );
        let staged = stage.0.join(format!("{name}.kt"));
        fs::write(&staged, seeded.replacen(from, to, 1)).unwrap();
        compile.arg(staged);
    }
    let jar = stage.0.join("app-files.jar");
    run_checked(
        compile
            .arg(root.join("tests/jvm/AppFilesTest.kt"))
            .arg("-d")
            .arg(&jar),
        "kotlinc AppFiles",
    );
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib]).unwrap())
            .arg("exact.android.images.AppFilesTest")
            .args(seeds.map(|(name, ..)| name)),
        "java AppFilesTest",
    );
    let receipt = format!("AppFilesTest passed; refused {} seeds", seeds.len());
    assert!(stdout.lines().any(|line| line == receipt), "{stdout}");
}
