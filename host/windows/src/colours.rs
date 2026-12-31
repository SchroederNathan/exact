//! Windows reports the accent separately from the contrast theme.
use crate::newest::Newest;
use display::paint::{Contrast, Desktop};

pub(super) fn update(
    current: &Newest<Desktop>,
    contrast: impl FnOnce() -> Option<Contrast>,
    accent: impl FnOnce() -> Option<[u8; 3]>,
    colorization: impl FnOnce() -> Option<u32>,
) -> bool {
    current.update(|| {
        if let Some(theme) = contrast() {
            return Some(Desktop::Contrast(theme));
        }
        // DWM's alpha describes glass blending. A control needs an opaque fill.
        let rgb = accent().or_else(|| {
            let [_, r, g, b] = colorization()?.to_be_bytes();
            Some([r, g, b])
        });
        let opaque = |[r, g, b]: [u8; 3]| u32::from_be_bytes([r, g, b, 255]);
        Some(Desktop::Accent(rgb.map(opaque)))
    })
}

#[test]
fn colour_notifications_wake_only_for_a_new_palette() {
    let current = Newest::default();
    let notify = |rgb| update(&current, || None, || rgb, || Some(0x70123456));
    assert!(notify(Some([0, 85, 204])));
    assert_eq!(current.get(), Desktop::Accent(Some(0x0055ccff)));
    assert!(!notify(Some([0, 85, 204])));
    assert!(notify(None));
    assert_eq!(current.get(), Desktop::Accent(Some(0x123456ff)));
    assert!(!notify(None));
    assert!(update(&current, || None, || None, || None));
    assert_eq!(current.get(), Desktop::Accent(None));
}

#[test]
fn a_colour_notification_during_startup_wins_over_the_initial_read() {
    let current = Newest::default();
    let accent = std::cell::Cell::new([0, 85, 204]);
    let read = || {
        let next = [255, 204, 0];
        let old = accent.replace(next);
        if old != next {
            std::thread::scope(|scope| {
                scope.spawn(|| assert!(update(&current, || None, || Some(next), || None)));
            });
        }
        Some(old)
    };
    assert!(!update(&current, || None, read, || None));
    assert_eq!(current.get(), Desktop::Accent(Some(0xffcc00ff)));
}
