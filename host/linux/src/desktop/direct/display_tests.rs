use super::*;

#[test]
fn seeded_click_combines_focus_and_reply_without_stalling() {
    assert!(defer_focus(true, 0, false, false));
    assert!(!defer_focus(false, 0, false, false));
    assert!(!defer_focus(true, 1, false, false));
    assert!(!defer_focus(true, 0, true, false));
    assert!(!defer_focus(true, 0, false, true));
    // An idle compositor can fire a callback before the action returns.
    // During that gap a reply, scroll or timeout can draw, but focus alone waits.
    assert!(!ready(0, false, true, false));
    assert!(ready(0, false, true, true));
    assert!(ready(0, true, true, false));
    assert!(ready(0, false, false, false));
    assert!(!ready(1, false, true, true));
    assert!(!ready(1, false, false, true));
    assert!(!ready(1, false, true, false));
    assert!(ready(1, true, false, false));
    assert!(!ready(2, true, false, true));
    assert!(!ready(2, true, true, true));
}

#[test]
fn seeded_redraw_erases_old_controls_only_on_matching_pages() {
    let old = Some((0, [0; 4], Rect::new(20, 5, 80, 10)));
    let moved = Rect::new(10, 20, 50, 20);
    let next = Some((0, [0; 4], moved));
    assert_eq!(redraw(old, next), Some(Rect::new(10, 5, 90, 35)));
    assert_eq!(redraw(old, Some((1, [0; 4], moved))), None);
    assert_eq!(redraw(old, Some((0, [1; 4], moved))), None);
    assert_eq!(redraw(old, None), None);
    assert_eq!(redraw(None, next), None);
}
