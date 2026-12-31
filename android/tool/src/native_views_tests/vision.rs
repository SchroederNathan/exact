use super::{android_plan, ran_with_kotlin};

#[test]
#[ignore = "requires Gradle and the Android SDK"]
fn only_a_face_reader_links_the_detector() {
    if ran_with_kotlin("native_views_tests::vision::only_a_face_reader_links_the_detector") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let visitor = root.join("modules/packages/vision/tests/visitor");
    let fixture = |name: &str, imports: &str, result: &str, call: &str| {
        let app = dir.path().join(name);
        std::fs::create_dir(&app).unwrap();
        std::fs::copy(visitor.join("app.json"), app.join("app.json")).unwrap();
        std::fs::write(
            app.join("app.contract"),
            format!(
                r#"use {imports} from "@exact/vision"

component App:
  mutation result as shape {result}
  action prepare:
    send result = {call}
  view:
    button "Prepare" press=prepare
"#
            ),
        )
        .unwrap();
        app
    };
    let crop = fixture(
        "crop",
        "cropImage, VisionBox",
        "string",
        r#"cropImage(image="app:/data/photo.jpg", crop=VisionBox(x=0, y=0, width=1, height=1))"#,
    );
    let detect = fixture(
        "detect",
        "detectFaces, DetectedFaces",
        "DetectedFaces",
        r#"detectFaces(image="app:/data/photo.jpg")"#,
    );
    let resize = fixture(
        "resize",
        "resizeImage, ResizedImage",
        "ResizedImage",
        r#"resizeImage(image="app:/data/photo.jpg", maxBytes=2000000)"#,
    );
    for (app, reads, crops, resizes) in [
        (visitor, true, true, false),
        (detect, true, false, false),
        (crop, false, true, false),
        (resize, false, false, true),
        (root.join("apps/hello"), false, false, false),
    ] {
        let out = dir
            .path()
            .join(app.file_name().unwrap())
            .with_extension("stage");
        let offline = !(reads && crops);
        crate::native_views::stage_or_check(&android_plan(&app), &app, Some(&out), None, offline)
            .unwrap();
        if reads || crops || resizes {
            let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
            assert_eq!(manifest.contains("face.internal.FaceRegistrar"), reads);
            assert_eq!(manifest.contains("android.permission.INTERNET"), !offline);
            let source = std::fs::read_to_string(out.join("Picture.kt")).unwrap();
            assert!(source.contains(r#"listOf<String>("app:/data")"#));
        }
        assert_eq!(out.join("Crop.kt").is_file(), crops);
        if crops {
            let bindings = std::fs::read_to_string(out.join("bindings_0.kt")).unwrap();
            assert!(bindings.contains("cropImage"));
        }
        assert_eq!(out.join("Resize.kt").is_file(), resizes);
        assert_eq!(out.join("Faces.kt").is_file(), reads);
        assert_eq!(out.join("jni/libface_detector_v2_jni.so").is_file(), reads);
    }
}

#[test]
fn face_reader_pins_only_the_folders_it_can_read() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/vision/tests/visitor");
    let plan = android_plan(&fixture);
    let app = tempfile::tempdir().unwrap();
    let manifest = std::fs::read_to_string(fixture.join("app.json")).unwrap();
    let record = |grant: &str| {
        std::fs::write(
            app.path().join("app.json"),
            manifest.replace("fs.read app:/data", grant),
        )
        .unwrap();
        crate::native_views::push::record(app.path(), &plan)
            .unwrap()
            .unwrap()
    };
    let installed = record("fs.read app:/data");
    assert_ne!(installed, record("fs.read app:/tmp"));
    for (grant, prefix) in [
        ("app:/", "app:"),
        ("app:/data/visitor.jpg", "app:/data/visitor.jpg"),
    ] {
        assert_ne!(installed, record(&format!("fs.read {grant}")));
        let grants = exact_module_schema::local::vision::folders(app.path()).unwrap();
        assert_eq!(grants, [prefix.to_owned()].into());
    }
    assert_eq!(record("fs.write app:/tmp"), record("fs.write app:/data"));
}
