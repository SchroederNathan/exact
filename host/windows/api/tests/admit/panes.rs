use super::{plan, refused, Path};

#[test]
fn visible_visits_need_a_host_that_measures_panes() {
    let source = include_str!("../../../../linux/tests/split-live.contract").replace(
        "component App:",
        r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
component App:
  resource shown = exactSurface("exact.navigation") as shape Visible"#,
    );
    let p = plan(&source);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let linux = exact_linux_api::describe(root, &p, true).err().unwrap();
    assert!(linux.contains("exact.navigation"), "{linux:?}");
    assert!(refused(&p).contains("exact.navigation"));
}
