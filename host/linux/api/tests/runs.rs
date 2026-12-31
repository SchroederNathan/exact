//! A run keeps its refusals where a component that a paragraph calls draws it.

#[test]
fn a_shared_run_takes_no_transition() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.runs","name":"Test"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let file = root.path().join("app.contract");
    let check = |tag: &str, uses: usize| {
        let calls = "      Chip(name=\"a\")\n".repeat(uses);
        let source = format!(
            "component App:\n  view:\n    {tag}:\n{calls}component Chip(name: string):\n  view:\n    text name color=\"red\" transition=\"color 1s\"\n"
        );
        std::fs::write(&file, source).unwrap();
        let plan = contract::compile_path(&file).unwrap();
        assert_eq!(plan.component_uses.is_empty(), uses == 1);
        exact_linux_api::describe(root.path(), &plan, false).map(drop)
    };
    check("column", 2).unwrap();
    let expanded = check("text", 1).unwrap_err().to_string();
    assert!(expanded.contains("Text inside a paragraph"), "{expanded}");
    assert_eq!(check("text", 2).unwrap_err().to_string(), expanded);
}

#[test]
fn visibility_fade_plays_on_desktop() {
    let source = r#"keyframes fadeAway:
  from opacity=1 visibility="visible"
  to opacity=0 visibility="hidden"

component App:
  view:
    column:
      text "x" animation="fadeAway 600ms both"
"#;
    let plan = contract::compile(source).unwrap();
    let missing = exact_linux_api::window_links(&plan)
        .admit(&plan)
        .unwrap()
        .missing;
    assert!(missing.is_empty(), "{missing:?}");
}
