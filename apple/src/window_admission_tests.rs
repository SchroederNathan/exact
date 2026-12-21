use super::*;

#[test]
fn window_admission_belongs_to_one_app_and_inset() {
    let bytes = contract::compile("component App:\n  view:\n    text \"Hello world\"\n")
        .unwrap()
        .encode();
    let app = || WindowProduct::new(decode::<INSPECTION_TABLES>(&bytes, false).unwrap());
    let first = app();
    let second = app();
    let read = |product: &WindowProduct, inset| {
        product.admitted(Some(inset), || {
            let mut links = LINKS.in_column(COLUMN);
            links.uikit_row_inset = Some(inset);
            Admission::new(product.app.plan_input(), links)
        })
    };
    let original = read(&first, 10).unwrap();
    let cached = first
        .admitted(Some(10), || panic!("repeated inspection"))
        .unwrap();
    assert!(std::ptr::eq(original.plan(), cached.plan()));
    assert_eq!(
        read(&first, 20).unwrap().selection().1.uikit_row_inset,
        Some(20)
    );
    assert!(!std::ptr::eq(
        original.plan(),
        read(&second, 10).unwrap().plan()
    ));
}
