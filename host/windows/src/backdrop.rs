//! The Windows painter has finished the page but has yet to draw the tint or card.
use crate::Frame;

#[cfg(any(test, windows))]
pub(crate) struct Effects {
    pub composition: bool,
    pub transparency: bool,
    pub saving_power: bool,
}

#[cfg(any(test, windows))]
impl Effects {
    pub(crate) fn enabled(self) -> bool {
        self.composition && self.transparency && !self.saving_power
    }
}

/// Both painters receive the radius in layout pixels.
pub(crate) fn blur(frame: &mut Frame, radius: f32, grid: display::frame::Grid, enabled: bool) {
    if !enabled || frame.pixels.len() <= 1 {
        return;
    }
    let bytes = frame.pixels.iter().flat_map(|p| p.to_ne_bytes()).collect();
    let by = radius * grid.scale().1;
    let filtered = soften(bytes, [frame.width, frame.height], by);
    frame.mark(frame.bounds());
    for (pixel, bytes) in frame.pixels.iter_mut().zip(filtered.chunks_exact(4)) {
        *pixel = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    }
}

/// Blur pixels of four bytes by so many of them. The filter treats all four premultiplied channels alike,
/// including alpha.
pub(crate) fn soften(pixels: Vec<u8>, [width, height]: [u32; 2], by: f32) -> Vec<u8> {
    let page = image::RgbaImage::from_raw(width, height, pixels).unwrap();
    image::imageops::fast_blur(&page, by).into_raw()
}

#[test]
fn seeded_each_system_limit_leaves_the_edge_sharp() {
    for (composition, transparency, saving_power, sharp) in [
        (false, true, false, true),
        (true, false, false, true),
        (true, true, true, true),
        (true, true, false, false),
    ] {
        let mut frame = Frame::new(32, 8, 0);
        for row in frame.pixels.chunks_exact_mut(32) {
            row[..16].fill(0);
            row[16..].fill(0x80400000);
        }
        let page = frame.pixels.clone();
        let enabled = Effects {
            composition,
            transparency,
            saving_power,
        }
        .enabled();
        blur(&mut frame, 4., display::frame::Grid::ONE, enabled);
        assert_eq!(page == frame.pixels, sharp);
        if !sharp {
            let [alpha, red, green, blue] = frame.pixel(15, 4).unwrap().to_be_bytes();
            assert!(0 < red && red < alpha && alpha < 128);
            assert_eq!((green, blue), (0, 0));
        }
    }
}

#[cfg(any(windows, test))]
pub(crate) mod settings {
    use super::Effects;
    use std::sync::atomic::{AtomicU8, Ordering};
    use windows_sys::Win32::{
        System::{Power::POWERBROADCAST_SETTING, SystemServices::GUID_POWER_SAVING_STATUS},
        UI::WindowsAndMessaging::*,
    };

    pub(crate) const EFFECTS: u32 = WM_APP + 54;

    /// Zero until the window starts watching a plan with a positive blur.
    #[derive(Default)]
    pub(crate) struct Blur(AtomicU8);

    impl Blur {
        const OFF: u8 = 1;
        const ON: u8 = 2;

        pub(crate) fn enabled(&self) -> bool {
            self.0.load(Ordering::Acquire) == Self::ON
        }

        pub(crate) fn update(&self, effects: Effects) -> bool {
            let now = if effects.enabled() {
                Self::ON
            } else {
                Self::OFF
            };
            self.0.swap(now, Ordering::AcqRel) != now
        }

        pub(crate) fn active(&self) -> bool {
            self.0.load(Ordering::Acquire) != 0
        }

        /// For PBT_POWERSETTINGCHANGE, Windows supplies a POWERBROADCAST_SETTING.
        pub(crate) unsafe fn message(
            &self,
            message: u32,
            wparam: usize,
            lparam: isize,
            read: impl FnOnce() -> Effects,
            changed: impl FnOnce(),
        ) -> Option<isize> {
            match message {
                EFFECTS | WM_DWMCOMPOSITIONCHANGED => (),
                WM_POWERBROADCAST if wparam == PBT_POWERSETTINGCHANGE as usize && lparam != 0 => {
                    let setting = lparam as *const POWERBROADCAST_SETTING;
                    let guid = unsafe { (&raw const (*setting).PowerSetting).read_unaligned() };
                    let saving = GUID_POWER_SAVING_STATUS;
                    if (guid.data1, guid.data2, guid.data3, guid.data4)
                        != (saving.data1, saving.data2, saving.data3, saving.data4)
                    {
                        return None;
                    }
                }
                _ => return None,
            }
            if self.active() && self.update(read()) {
                changed();
            }
            (message == EFFECTS).then_some(0)
        }
    }

    #[test]
    fn only_changes_to_the_blur_policy_repaint() {
        use std::cell::Cell;
        use windows_sys::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE;
        let (reads, paints) = (Cell::new(0), Cell::new(0));
        let blur = Blur::default();
        let read = |saving_power| {
            reads.set(reads.get() + 1);
            Effects {
                composition: true,
                transparency: true,
                saving_power,
            }
        };
        let send = |message, kind: u32, guid, saving| {
            let setting = POWERBROADCAST_SETTING {
                PowerSetting: guid,
                ..Default::default()
            };
            unsafe {
                blur.message(
                    message,
                    kind as usize,
                    (&raw const setting) as isize,
                    || read(saving),
                    || paints.set(paints.get() + 1),
                )
            }
        };
        let saving = GUID_POWER_SAVING_STATUS;
        send(WM_DWMCOMPOSITIONCHANGED, 0, saving, false);
        assert_eq!(reads.get(), 0);
        blur.update(read(false));
        for _ in 0..3 {
            assert!(blur.enabled());
        }
        send(WM_POWERBROADCAST, PBT_APMPOWERSTATUSCHANGE, saving, true);
        send(
            WM_POWERBROADCAST,
            PBT_POWERSETTINGCHANGE,
            GUID_ACDC_POWER_SOURCE,
            true,
        );
        assert_eq!((reads.get(), paints.get()), (1, 0));
        send(WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE, saving, true);
        assert!(!blur.enabled());
        send(WM_DWMCOMPOSITIONCHANGED, 0, saving, true);
        assert_eq!((reads.get(), paints.get()), (3, 1));
        assert_eq!(send(EFFECTS, 0, saving, false), Some(0));
        assert!(blur.enabled());
        assert_eq!((reads.get(), paints.get()), (4, 2));
    }
}
