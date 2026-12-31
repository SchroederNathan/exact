//! The converter of a web page behind its exports: a GLB in, the file that a
//! running world loads out, and each refusal in words.

mod files;

use exact_game_glb::{convert_with_ktx2, Budget};
use exact_game_glb_web::Converter;

fn asked(limits: &str, glb: &[u8]) -> Result<Vec<u8>, String> {
    let mut converter = Converter::default();
    converter.bytes = limits.into();
    let limited = converter.limit();
    if limited {
        converter.bytes = glb.into();
    }
    match limited && converter.convert(60) {
        true => Ok(converter.bytes),
        false => Err(String::from_utf8(converter.bytes).unwrap()),
    }
}

#[test]
fn a_glb_becomes_the_file_that_a_server_writes() {
    for (name, glb) in files::all() {
        let model = convert_with_ktx2(&glb, "model", 60, &Budget::default()).unwrap();
        assert!(
            asked("", &glb) == model.bundle().map_err(|_| String::new()),
            "{name}"
        );
    }
}

#[test]
fn a_file_cut_anywhere_is_refused_with_its_fix() {
    let glb = files::models::triangle("", "");
    for end in 0..glb.len() {
        let why = asked("", &glb[..end]).expect_err("a refusal");
        assert!(why.contains("; fix: "), "cut at {end}: {why}");
    }
}

#[test]
fn a_page_sets_each_limit_by_its_name() {
    let glb = files::models::triangle("", "");
    assert_eq!(
        asked("nodes 9\ntriangles 0\n", &glb).unwrap_err(),
        "nodes[0].mesh[0]: brings `triangles` to 1, and the budget allows 0; \
         fix: export a smaller model, or raise `triangles` in the budget"
    );
    for name in [
        "document_bytes",
        "geometry_bytes",
        "instance_bytes",
        "animation_bytes",
        "picture_bytes",
        "decode_bytes",
        "nodes",
        "triangles",
        "picture_side",
    ] {
        assert!(
            asked(&format!("{name} 4294967295\n"), &glb).is_ok(),
            "{name}"
        );
        let why = asked(&format!("{name} -1\n"), &glb).unwrap_err();
        assert!(
            why.starts_with(&format!("`{name}` is not a count")),
            "{why}"
        );
    }
    assert!(asked("large_pictures shrink\n", &glb).is_ok());
    let why = asked("large_pictures drop\n", &glb).unwrap_err();
    assert!(why.starts_with("`large_pictures` is not a choice"), "{why}");
    let why = asked("triangle 5\n", &glb).unwrap_err();
    assert!(
        why.starts_with("`triangle` is no limit of a conversion"),
        "{why}"
    );
}
