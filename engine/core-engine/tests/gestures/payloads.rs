use super::*;
use exact_scene::NativeEvent;

#[test]
fn layout_pan_separates_distances_velocities_and_cancellation() {
    use exact_plan::EventKind;
    for (kind, event) in [
        (NativeEvent::Pan, EventKind::Pan),
        (NativeEvent::PanRelease, EventKind::Panrelease),
    ] {
        assert_eq!(super::super::native_kind(kind), Some(event));
        assert_eq!(
            parse_core_gesture_commit(kind, "-3.5,42"),
            Some(vec![Value::Number(-3.5), Value::Number(42.)])
        );
        for invalid in ["", "1", "1,2,3", "NaN,0", "0,inf"] {
            assert!(
                parse_core_gesture_commit(kind, invalid).is_none(),
                "{kind:?}: {invalid}"
            );
        }
    }
    for large in ["1e80,0", "0,-1e80"] {
        assert!(parse_core_gesture_commit(NativeEvent::Pan, large).is_none());
        assert!(parse_core_gesture_commit(NativeEvent::PanRelease, large).is_some());
    }
    assert_eq!(
        super::super::native_kind(NativeEvent::PanCancel),
        Some(EventKind::Pancancel)
    );
    assert_eq!(
        parse_core_gesture_commit(NativeEvent::PanCancel, ""),
        Some(Vec::new())
    );
    assert!(parse_core_gesture_commit(NativeEvent::PanCancel, "0,0").is_none());
}
