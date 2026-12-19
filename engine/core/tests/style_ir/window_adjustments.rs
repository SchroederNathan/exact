#[test]
fn window_adjustments_saturate_after_adding_the_resized_inset() {
    use crate::layout_seam::{insets, tests::MockDriver, LayoutKind};

    let adjusted = |px| StyleValue::Inset(InsetLength::from_sum(0, px).unwrap());
    let site = StyleSite::new(
        StyleIr::compile(&[
            rule(StylePropId::PAD_TOP, adjusted(33_554_430.)),
            rule(StylePropId::PAD_LEFT, adjusted(-33_554_432.)),
            rule(StylePropId::TOP, adjusted(-33_554_432.)),
        ])
        .unwrap(),
    );
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(alloc::boxed::Box::new(MockDriver::default())));
    insets::enable(&mut s, [1, 0, 0, 0]);
    let node = s
        .turn(|t| {
            let space = Constraints::new(390 * 64, 844 * 64);
            t.layout_node("", None, LayoutKind::Scroll, space, site)
        })
        .unwrap();
    let base = 33_554_430 * 64;
    for (sample, top, offset) in [
        (3819, i32::MAX, i32::MIN + 3819),
        (1, base + 1, -i32::MAX),
        (0, base, -i32::MAX),
    ] {
        s.turn(|t| t.set_safe_area([sample, 0, 0, 0])).unwrap();
        let style = s.computed_style(node).unwrap();
        assert_eq!(style.padding[0], StyleValue::Length(top));
        assert_eq!(style.window_inset_padding(), [Some(top), None, None, None]);
        assert_eq!(style.padding[3], StyleValue::Length(0));
        assert_eq!(style.insets[0], StyleValue::Length(offset));
    }
}
