//! When a write to the clipboard may still leave the window.
use super::copies;

#[test]
fn seeded_delayed_copy_dies_on_focus_loss_and_never_replaces_an_earlier_write() {
    let copy = |text: &str| copies::Output::Copy(text.into());
    let mut copies = copies::Pending::default();
    let first = copies.interval();
    assert!(!copies.queue(None, copy("no press"), || true));
    assert!(!copies.queue(Some(first), copy("no wake"), || false));
    assert!(copies.queue(Some(first), copy("early"), || true));
    copies.cancel();
    assert!(!copies.queue(Some(first), copy("late"), || true));
    assert!(copies.take().is_none());
    let next = Some(copies.interval());
    assert!(!copies.queue(next, copy(&"a".repeat(65537)), || true));
    for i in 0..16 {
        assert!(copies.queue(next, copy(&i.to_string()), || true));
    }
    assert!(!copies.queue(next, copy("overflow"), || true));
    for i in 0..16 {
        assert!(matches!(copies.take(), Some(copies::Output::Copy(t)) if t == i.to_string()));
    }
    assert!(copies.take().is_none());
}

#[test]
fn a_chosen_file_is_a_press_until_the_window_loses_the_focus() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut copies = copies::Pending::default();
    let choice = Some(copies.interval());
    let sends = |copies: &mut copies::Pending| {
        copies.queue(choice, copies::Output::Copy("name".into()), || true)
    };
    let (editor, other) = (7, 8);
    let expires = |message, wparam| copies::expires(message, wparam, |focus| focus == editor);
    assert!(sends(&mut copies));
    assert!(!expires(WM_ACTIVATE, WA_ACTIVE as usize));
    assert!(
        !expires(WM_KILLFOCUS, editor),
        "a text field took the focus"
    );
    assert!(expires(WM_KILLFOCUS, other));
    assert!(expires(WM_KILLFOCUS, 0));
    if expires(WM_ACTIVATE, WA_INACTIVE as usize) {
        copies.cancel();
    }
    assert!(!sends(&mut copies));
    assert!(copies.take().is_none());
}
