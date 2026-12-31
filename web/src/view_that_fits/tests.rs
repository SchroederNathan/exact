fn page(attributes: &str) -> String {
    let source = format!(
        r#"component App:
  state words = "A long label"
  action change:
    words = "Short"
  view:
    column:
      button "Change" press=change
      view{attributes}:
        text words white-space="nowrap"
        text "Label"
"#
    );
    crate::expr_tests::build(&source).unwrap()
}

#[test]
fn only_a_box_that_chooses_brings_the_script() {
    let html = page(r#" -exact-view-that-fits="horizontal""#);
    assert!(html.contains(" data-exact-view-that-fits=\"\""), "{html}");
    assert!(html.contains(super::RULE), "{html}");
    assert!(html.contains("new MutationObserver(change)"), "{html}");

    for other in [r#" -exact-view-that-fits="none""#, " width=80"] {
        let html = page(other);
        assert!(!html.contains("that-fits"), "{other}: {html}");
        assert!(!html.contains("ResizeObserver"), "{other}: {html}");
    }
}

#[test]
fn an_embedded_module_stops_watching_when_it_ends() {
    let source = r#"component App:
  view:
    view -exact-view-that-fits="horizontal":
      text "One"
      text "1"
"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    request.development = false;
    let built = crate::build_embed(&request, &Default::default());
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
    let watch = module.find("new MutationObserver(change)").expect(&module);
    let end = format!("'abort',()=>{{{}}}", super::SCRIPT.ended);
    assert!(module[watch..].contains(&end), "{module}");
    let styles = format!(
        "{module}{}",
        std::fs::read_dir(&request.out)
            .unwrap()
            .filter_map(|f| std::fs::read_to_string(f.unwrap().path()).ok())
            .collect::<String>()
    );
    assert!(styles.contains("[data-exact-fit-measure]"), "{styles}");
}
