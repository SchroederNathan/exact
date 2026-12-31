use super::*;

#[test]
fn a_file_address_starts_at_the_folder_of_the_module() {
    let written = |js: &str| {
        let out = beside_module(js.into()).unwrap();
        let (_, code) = out.split_once("})();\n").unwrap();
        code.to_owned()
    };
    assert_eq!(
        written(r#"f("/{beside}/a.png",'<img src="/{beside}/b.png">','/{beside}/')"#),
        r#"f((__BESIDE+"a.png"),('<img src="'+__BESIDE+'b.png">'),(__BESIDE))"#
    );
    assert_eq!(
        written("`${x}/{beside}/a.png`+`/{beside}/b.png`"),
        "`${x}${__BESIDE}a.png`+`${__BESIDE}b.png`"
    );
    // Text that only looks like a file of the app stays.
    let plain = r#"f("/assets/a.png","https://cdn.example/assets/a.png")"#;
    assert_eq!(beside_module(plain.into()).unwrap(), plain);
    assert!(beside_module("f(/{beside}/)".into()).is_err());
}

#[test]
fn drawings_stand_beside_an_embedded_module() {
    let compiled = contract::compile("component App:\n  view:\n    text \"A\"\n").unwrap();
    let mut plan = Plan::new(&compiled);
    for (embedded, folder) in [(false, "/"), (true, BESIDE)] {
        plan.facts.route_options.embedded = embedded;
        let drawings = crate::drawing::runtime(&plan);
        assert!(drawings.starts_with(&format!("const drawURL=\"{folder}")));
    }
}
