//! Only the window thread uses the taskbar COM object. A window property keeps the
//! requested count even while the window is hidden or Explorer is restarting.
use super::*;
use crate::overlay::{overlay, Button, Change};
use windows::Win32::{
    Foundation::HWND as Window,
    System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
    UI::{
        Shell::{ITaskbarList3, TaskbarList},
        WindowsAndMessaging::HICON as Icon,
    },
};
use windows_core::HSTRING;

const COUNT: PCWSTR = w!("ExactBadgeCount");
const CHANGED: u32 = WM_APP + 68;

pub fn set(count: u32) -> Result<(), String> {
    if cfg!(feature = "authored-tests") {
        return Ok(());
    }
    let mut found = false;
    for hwnd in windows_of(std::process::id()) {
        found = true;
        if unsafe { PostMessageW(hwnd, CHANGED, count as usize, 0) } == 0 {
            return Err(error("Posting the badge count"));
        }
    }
    found
        .then_some(())
        .ok_or_else(|| "Unavailable: No taskbar window".into())
}

pub(super) struct Taskbar {
    created: u32,
    button: Button,
}

pub(super) unsafe fn detach(hwnd: HWND) {
    RemovePropW(hwnd, COUNT);
}

impl Taskbar {
    pub(super) unsafe fn new(hwnd: HWND) -> Result<Self, String> {
        let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        if created == 0 {
            return Err(error("Registering TaskbarButtonCreated"));
        }
        // Explorer can run at a lower integrity level than the app.
        if ChangeWindowMessageFilterEx(hwnd, created, MSGFLT_ALLOW, null_mut()) == 0 {
            eprintln!("{}", error("Allowing TaskbarButtonCreated"));
        }
        Ok(Self {
            created,
            button: Button::default(),
        })
    }

    pub(super) unsafe fn handle(&self, hwnd: HWND, message: u32, w: WPARAM) -> bool {
        let change = match message {
            WM_NCDESTROY => {
                detach(hwnd);
                return false;
            }
            CHANGED if w <= i32::MAX as usize => {
                publish(hwnd, w as u32);
                Change::Count(w as u32)
            }
            m if m == self.created => Change::Created,
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_THEMECHANGED | WM_SETTINGCHANGE
            | WM_SYSCOLORCHANGE => Change::Appearance,
            _ => return message == CHANGED,
        };
        let inherit = || {
            let count = windows_of(std::process::id())
                .filter(|&other| other != hwnd)
                .find_map(|other| (GetPropW(other, COUNT) as u32).checked_sub(1))
                .filter(|&n| n <= i32::MAX as u32)
                .unwrap_or_default();
            publish(hwnd, count);
            count
        };
        self.button.update(change, inherit, |n| {
            if let Err(reason) = draw(hwnd, n) {
                eprintln!("Windows could not update the taskbar badge: {reason}");
            }
        });
        message == CHANGED
    }
}

// Count + 1 distinguishes a clear from a window with no count yet.
unsafe fn publish(hwnd: HWND, count: u32) {
    if SetPropW(hwnd, COUNT, (count as usize + 1) as HANDLE) == 0 {
        eprintln!("{}", error("Sharing the badge count"));
    }
}

unsafe fn draw(hwnd: HWND, count: u32) -> windows_core::Result<()> {
    let bar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
    bar.HrInit()?;
    let window = Window(hwnd);
    if count == 0 {
        return bar.SetOverlayIcon(window, Icon::default(), windows_core::PCWSTR::null());
    }
    let side = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd)).clamp(16, 256) as u32;
    let (picture, description) = overlay(count, side, tray::light());
    let bytes = tray::resource(&picture, side);
    let icon = CreateIconFromResourceEx(
        bytes.as_ptr(),
        bytes.len() as u32,
        1,
        0x30000,
        side as i32,
        side as i32,
        0,
    );
    if icon.is_null() {
        return Err(windows_core::Error::from_thread());
    }
    let result = bar.SetOverlayIcon(window, Icon(icon), &HSTRING::from(description));
    DestroyIcon(icon);
    result
}

#[test]
#[ignore = "opens a taskbar button on an interactive Windows desktop"]
fn explorer_accepts_and_removes_the_overlay() {
    const READY: u32 = WM_APP + 69;
    unsafe extern "system" fn receive(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message >= 0xc000 && message == RegisterWindowMessageW(w!("TaskbarButtonCreated")) {
            PostMessageW(hwnd, READY, 0, 0);
        }
        DefWindowProcW(hwnd, message, w, l)
    }
    unsafe {
        with_window(Some(receive), |hwnd| {
            if SetTimer(hwnd, 1, 10000, None) == 0 {
                return Err(error("Starting taskbar timeout"));
            }
            ShowWindow(hwnd, SW_SHOWNORMAL);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if msg.hwnd == hwnd && msg.message == READY {
                    for count in [1, 12, 100, 0] {
                        draw(hwnd, count).map_err(|e| e.to_string())?;
                    }
                    return Ok(());
                }
                if msg.hwnd == hwnd && msg.message == WM_TIMER && msg.wParam == 1 {
                    break;
                }
                DispatchMessageW(&msg);
            }
            Err("Explorer did not create a taskbar button".into())
        })
        .unwrap();
    }
}
