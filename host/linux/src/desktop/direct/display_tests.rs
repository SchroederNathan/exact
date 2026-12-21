use super::*;

#[test]
fn seeded_click_combines_focus_and_reply_without_stalling() {
    assert!(defer_focus(true, 0, false, false));
    assert!(!defer_focus(false, 0, false, false));
    assert!(!defer_focus(true, 1, false, false));
    assert!(!defer_focus(true, 0, true, false));
    assert!(!defer_focus(true, 0, false, true));
    assert!(ready(1, false, true, true));
    assert!(!ready(1, false, false, true));
    assert!(!ready(1, false, true, false));
    assert!(ready(1, true, false, false));
    assert!(ready(0, false, true, false));
    assert!(!ready(2, true, true, true));
}
