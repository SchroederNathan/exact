//! Which lists can follow their end or keep a row mounted.

fn check(element: &str) -> Result<(), String> {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.ends","name":"Test"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let file = root.path().join("app.contract");
    let source = format!(
        "component App:\n  view:\n    {element} width=300 height=200:\n      for i in range(9) key=i:\n        text `Row ${{i}}` width=200\n"
    );
    std::fs::write(&file, source).unwrap();
    let plan = contract::compile_path(&file).map_err(|e| e.to_string())?;
    let checked = exact_linux_api::describe(root.path(), &plan, false);
    checked.map(drop).map_err(|e| e.to_string())
}

#[test]
fn seeded_only_a_virtualized_list_follows_its_end() {
    for element in [
        r#"list virtualized=true estimated-item-height=20 scroll-start="end" scrollFollowEnd=true"#,
        r#"list virtualized=true estimated-item-height=20 scrollFollowEnd=false"#,
        r#"scroll overflow-x="scroll" overflow-y="hidden" scroll-start="end""#,
        "scroll scrollFollowEnd=false",
    ] {
        check(element).unwrap_or_else(|e| panic!("{element}: {e}"));
    }
    let refused = check("scroll scrollFollowEnd=true").unwrap_err();
    assert!(refused.contains("list virtualized=true"), "{refused}");
}

#[test]
fn only_a_virtualized_list_can_keep_a_row_mounted() {
    check("list virtualized=true keep-mounted=[4]").unwrap();
    let refused = check("list keep-mounted=[4]").unwrap_err();
    assert!(
        refused.contains("keep-mounted") && refused.contains("virtualized=true"),
        "{refused}"
    );
}
