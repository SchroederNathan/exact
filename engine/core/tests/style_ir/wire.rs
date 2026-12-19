use super::*;

#[test]
fn linked_lengths_require_a_compatible_property_and_a_finite_term() {
    let size = |id, px: f64| StyleValue::MathPx(id, px.to_le_bytes());
    let value = size(7, -17.375);
    let mut encoded = Vec::new();
    write_value(&mut encoded, value);
    assert_eq!(read_value(encoded[0], &mut &encoded[1..]), Ok(value));
    assert!(read_value(encoded[0], &mut &encoded[1..10]).is_err());
    for property in [
        StylePropId::HEIGHT,
        StylePropId::WIDTH,
        StylePropId::TOP,
        StylePropId::RIGHT,
        StylePropId::BOTTOM,
        StylePropId::LEFT,
        StylePropId::PAD_TOP,
        StylePropId::PAD_RIGHT,
        StylePropId::PAD_BOTTOM,
        StylePropId::PAD_LEFT,
        StylePropId::FONT_SIZE,
    ] {
        assert!(property.accepts(value));
        assert!(!property.accepts(size(0, 1.)));
        assert!(!property.accepts(size(1, f64::INFINITY)));
    }
    assert!(!StylePropId::MARGIN_TOP.accepts(value));
    assert!(core::mem::size_of::<StyleValue>() <= 12);
}

#[test]
fn controller_padding_requires_two_distances_and_a_side() {
    let value = StyleValue::ControllerPadding(1024, 1280);
    let mut encoded = Vec::new();
    write_value(&mut encoded, value);
    assert_eq!(read_value(encoded[0], &mut &encoded[1..]), Ok(value));
    assert!(read_value(encoded[0], &mut &encoded[1..8]).is_err());
    for side in [StylePropId::PAD_LEFT, StylePropId::PAD_RIGHT] {
        assert!(side.accepts(value));
        assert!(!side.accepts(StyleValue::ControllerPadding(-1, 0)));
        assert!(!side.accepts(StyleValue::ControllerPadding(0, -1)));
    }
    assert!(!StylePropId::PAD_TOP.accepts(value));
    assert!(!StylePropId::MARGIN_LEFT.accepts(value));
}
