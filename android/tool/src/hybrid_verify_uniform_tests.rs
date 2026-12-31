use crate::hybrid_verify::app_manifest;
use crate::hybrid_verify::uniform::{check, CLASS, DECODER, LIB, METHODS};
use crate::hybrid_verify_tests::MockTools;
use std::collections::{HashMap, HashSet};

#[test]
fn an_apk_has_the_uniform_renderer_exactly_when_the_app_chooses_it() {
    let folder = tempfile::tempdir().unwrap();
    let app = |json: &str| {
        std::fs::write(folder.path().join("app.json"), json).unwrap();
        app_manifest(folder.path()).unwrap()
    };
    let chosen = app(r#"{"app": {"id": "org.exact.pad", "name": "Pad"}, "renderer": "uniform"}"#);
    let plain = app(r#"{"app": {"id": "org.exact.pad", "name": "Pad"}}"#);
    let export =
        |class: &str, method: &str| format!("Java_exact_android_{class}_{method} T 1000 10\n");
    let decoder = DECODER.1.iter().map(|method| export(DECODER.0, method));
    let names: Vec<_> = decoder
        .chain(METHODS.map(|method| export(CLASS, method)))
        .collect();
    let mut renderer =
        MockTools::world("org.exact.pad", false).with_android_exports(&names.concat());
    let without = HashMap::new();
    let with = HashMap::from([(LIB, &b"library"[..])]);
    let lends = HashSet::from(["exact_uniform_font"]);
    let none = HashSet::new();
    assert!(check(Some(&chosen), &with, &lends, &renderer).is_err());
    renderer
        .android_needed
        .push_str(" 0x1 (NEEDED) Shared library: [libexact_android.so]\n");
    assert!(check(Some(&chosen), &with, &lends, &renderer).is_ok());
    assert!(check(Some(&chosen), &with, &none, &renderer).is_err());
    assert!(check(Some(&chosen), &without, &none, &renderer).is_err());
    assert!(check(Some(&plain), &with, &lends, &renderer).is_err());
    assert!(check(Some(&plain), &without, &lends, &renderer).is_err());
    assert!(check(Some(&plain), &without, &none, &renderer).is_ok());
    renderer.android_exports = names[1..].concat();
    assert!(check(Some(&chosen), &with, &lends, &renderer).is_err());
}
