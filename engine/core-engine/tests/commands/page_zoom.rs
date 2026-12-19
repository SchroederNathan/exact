use super::*;

#[test]
fn page_zoom_bounds_and_menu_steps_preserve_custom_factors() {
    for (value, expected) in [
        (f64::MIN_POSITIVE, 0.25),
        (0.75, 0.75),
        (1.0, 1.0),
        (1.25, 1.25),
        (1. + 9e-10, 1.),
        (1. - 2e-9, 1. - 2e-9),
        (1.15 - 1e-12, 1.15),
        (f64::MAX, 5.0),
    ] {
        assert_eq!(f64::from_bits(page_zoom(value)), expected);
    }
    for invalid in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(f64::from_bits(page_zoom(invalid)).is_nan());
    }
}
