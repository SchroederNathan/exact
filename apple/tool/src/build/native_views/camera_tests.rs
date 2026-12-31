use super::*;

fn installed(file: &str) -> String {
    let camera = root().join("modules/schema/src/local/install/camera");
    fs::read_to_string(camera.join(file)).unwrap()
}

#[test]
#[ignore = "compiles the installed camera state with a stand-in lens"]
fn camera_review_keeps_the_shot_until_retake() {
    run_provider(
        include_str!("../../../tests/CameraPreview.swift"),
        &installed("Preview.swift"),
    );
}

#[test]
#[ignore = "compiles the installed camera view with a stand-in lens"]
fn camera_stops_while_its_page_is_hidden() {
    let provider = provider_source("camera").replace("import struct ExactModules.CallContext", "");
    run_provider(
        include_str!("../../../tests/CameraVisibility.swift"),
        &format!("{}\n{provider}", installed("Preview.swift")),
    );
}
