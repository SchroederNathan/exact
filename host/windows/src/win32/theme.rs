use super::{Input, Message, Sender, Targets, HWND};
use std::sync::Weak;
use windows::{
    core::{factory, Interface, Result},
    Foundation::TypedEventHandler,
    Win32::System::WinRT::IActivationFactory,
    UI::ViewManagement::{UIColorType, UISettings},
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};

pub(super) struct Watch(UISettings, i64);

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.RemoveColorValuesChanged(self.1);
    }
}

/// `UISettings::new` caches its factory for the process, and the factory is
/// freed when a window closes OLE. A second window would then call freed memory.
pub(super) fn settings() -> Result<UISettings> {
    unsafe {
        factory::<UISettings, IActivationFactory>()?
            .ActivateInstance()?
            .cast()
    }
}

pub fn app_dark_mode(settings: &UISettings) -> Option<bool> {
    let c = settings.GetColorValue(UIColorType::Foreground).ok()?;
    // Windows uses a light foreground for dark apps.
    Some(5 * u16::from(c.G) + 2 * u16::from(c.R) + u16::from(c.B) > 8 * 128)
}

fn update(settings: &UISettings, targets: &Targets) -> bool {
    let changed = targets.dark.update(|| app_dark_mode(settings));
    #[cfg(feature = "appearance")]
    let changed = changed | targets.look.read_colours(Some(settings));
    changed
}

pub(super) unsafe fn watch(
    settings: Option<&UISettings>,
    targets: Targets,
    tx: Weak<Sender<Message>>,
) -> Option<Watch> {
    let Some(settings) = settings else {
        #[cfg(feature = "appearance")]
        targets.look.read_colours(None);
        return None;
    };
    let window = targets.clone();
    let changed = TypedEventHandler::<UISettings, _>::new(move |source, _| {
        if let (Some(settings), Some(tx)) = (source.as_ref(), tx.upgrade()) {
            if update(settings, &window) {
                // When the queue is full the next turn will read the new colour.
                let _ = tx.try_send(window.capture(Input::Tick));
            }
        }
        Ok(())
    });
    let cookie = settings.ColorValuesChanged(&changed).ok();
    // Subscribe first so a change during the initial read reaches the window.
    update(settings, &targets);
    Some(Watch(settings.clone(), cookie?))
}

/// Windows draws a dark title bar only while this is set.
pub(super) unsafe fn title_bar(hwnd: HWND, dark: bool) {
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&i32::from(dark) as *const i32).cast(),
        4,
    );
}
