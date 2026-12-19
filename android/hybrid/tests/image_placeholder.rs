//! Regression tests verifying unloaded transparent `KIND_IMAGE` nodes leave underlying
//! content unobstructed rather than painting a hardcoded opaque placeholder fill.

mod wire;

#[test]
fn transparent_unloaded_image_does_not_paint_opaque_placeholder_in_canvas() {
    let android =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app/src/main/java/exact/android");
    let canvas = std::fs::read_to_string(android.join("ExactCanvasView.kt")).unwrap();
    let primitives = std::fs::read_to_string(android.join("CanvasPrimitives.kt")).unwrap();
    let branch = canvas
        .split_once("KIND_IMAGE ->")
        .unwrap()
        .1
        .split_once("KIND_SVG ->")
        .unwrap()
        .0;
    assert!(branch.contains("primitives.drawImage(canvas, node,"));
    let image = primitives
        .split_once("fun drawImage(")
        .unwrap()
        .1
        .split_once("fun drawNodeText(")
        .unwrap()
        .0;
    let img_block = format!("{branch}\n{image}");
    let fetch = image.split_once("images.getOrFetch(").unwrap().1;
    assert!(
        fetch
            .split_once("drawFittedBitmap(canvas, bmp, node,")
            .unwrap()
            .0
            .contains("?: return"),
        "an unloaded bitmap must leave the authored background visible"
    );
    assert!(
        !img_block.contains("0xFFE2E8F0") && !img_block.contains("node.bgColor == 0"),
        "unloaded transparent KIND_IMAGE must not paint an opaque placeholder over underlying content:\n{img_block}"
    );
}

#[cfg(all(exact_canvas_images, exact_typography))]
#[test]
fn transparent_vs_authored_image_background_wire_projection() {
    use exact_android::{FixedMeasure, Session};
    use exact_engine_api::{SafeAreaInsets, Viewport};
    use wire::Mirror;

    const APP: &str = r##"
component App
  view
    column width="100%" height="100%"
      image "https://example.com/a.png" width=40 height=40 testId="img-transparent"
      image "https://example.com/b.png" width=40 height=40 background-color="#112233" testId="img-opaque"
"##;
    let plan = contract::compile(APP).expect("compile image app").encode();
    let mut session = Session::boot(
        &plan,
        1,
        Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    let mut mirror = Mirror::default();
    mirror.apply(&delta);

    let t_id = mirror
        .by_test_id("img-transparent")
        .expect("transparent img");
    let o_id = mirror.by_test_id("img-opaque").expect("opaque img");
    assert_eq!(
        mirror.nodes[&t_id].background, 0,
        "transparent img without authored background must have background == 0"
    );
    assert_eq!(
        mirror.nodes[&o_id].background, 0xFF11_2233,
        "img with authored background must preserve its painted background"
    );
}
