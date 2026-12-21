use super::*;

#[test]
fn seeded_scroll_updates_never_postpone_the_last_viewport() {
    let mut updates = ScrollUpdates::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(updates.publish(true, start));
    assert_eq!(updates.deadline(), None);
    for ms in [1, 8, 16, 31] {
        assert!(!updates.publish(true, at(ms)));
        assert_eq!(updates.deadline(), Some(at(32)));
    }
    assert!(updates.publish(true, at(32)));
    assert_eq!(updates.deadline(), None);
    assert!(!updates.publish(true, at(33)));
    assert!(updates.publish(false, at(34)));
    assert_eq!(updates.deadline(), None);
    assert!(updates.publish(true, at(35)));
}

#[test]
fn seeded_assistive_offsets_refuse_stale_and_partial_ranges() {
    let position = |id, n| TextPosition {
        node: NodeId(id),
        character_index: n,
    };
    let offsets =
        |anchor, focus| selected_bytes("aé😀c", NodeId(7), TextSelection { anchor, focus });
    assert_eq!(offsets(position(7, 3), position(7, 1)), Some((7, 1)));
    assert_eq!(offsets(position(7, 0), position(7, 4)), Some((0, 8)));
    assert_eq!(offsets(position(7, 2), position(7, 2)), Some((3, 3)));
    assert_eq!(offsets(position(6, 1), position(7, 3)), None);
    assert_eq!(offsets(position(7, 1), position(6, 3)), None);
    assert_eq!(offsets(position(7, 1), position(7, 5)), None);
}
