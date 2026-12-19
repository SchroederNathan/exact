use super::*;

#[test]
fn views_in_one_row_share_a_frame() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      for item in ["a", "b"] key=item:
        column testId=item:
          text item
"#,
    )
    .unwrap();
    let snapshot = project_static_snapshot(&plan, &[]).unwrap();
    let frame = |view| -> &DevFrame { snapshot.sites[&view].1.last().unwrap() };
    let a = snapshot.find_views_by_test_id("a")[0];
    let b = snapshot.find_views_by_test_id("b")[0];
    let child = snapshot.view_node(a).unwrap().children()[0];
    assert!(std::ptr::eq(frame(a), frame(child)));
    assert!(!std::ptr::eq(frame(a), frame(b)));
}
