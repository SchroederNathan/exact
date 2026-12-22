use super::*;

fn output(waiting: usize, urgent: bool) -> Output {
    Output {
        #[cfg(feature = "wayland-fields")]
        clipboard: None,
        viewport: None,
        waiting,
        urgent,
    }
}

#[test]
fn seeded_click_combines_focus_and_reply_without_stalling() {
    assert!(output(0, false).defer_focus(true, false, false));
    assert!(!output(0, false).defer_focus(false, false, false));
    assert!(!output(1, false).defer_focus(true, false, false));
    assert!(!output(0, false).defer_focus(true, true, false));
    assert!(!output(0, false).defer_focus(true, false, true));
    assert!(!output(0, true).defer_focus(true, false, false));
    // An idle compositor can fire a callback before the action returns.
    // During that gap a reply, scroll or timeout can draw, but focus alone waits.
    assert!(!output(0, false).ready(true, false));
    assert!(output(0, false).ready(true, true));
    assert!(output(0, true).ready(true, false));
    assert!(output(0, false).ready(false, false));
    assert!(!output(1, false).ready(true, true));
    assert!(!output(1, false).ready(false, true));
    assert!(!output(1, false).ready(true, false));
    assert!(output(1, true).ready(false, false));
    assert!(!output(2, true).ready(false, true));
    assert!(!output(2, true).ready(true, true));
}

#[test]
fn seeded_edit_reply_can_follow_the_local_field_frame() {
    let mut output = output(1, false);
    output.on_reply(8, 8, false);
    assert!(!output.ready(false, true));
    output.on_reply(8, 0, false);
    assert!(!output.urgent);
    output.on_reply(8, 9, true);
    assert!(!output.ready(false, true));
    output.on_reply(8, 9, false);
    assert!(output.ready(false, true));
    output.on_reply(9, 9, true);
    assert!(output.urgent);
    output.waiting = 2;
    assert!(!output.ready(false, true));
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
