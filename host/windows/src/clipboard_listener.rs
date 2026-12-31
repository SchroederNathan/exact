//! A message-only window on the subscription thread (LLP 1271.008 D12).
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::{Foundation::*, System::DataExchange::*, UI::WindowsAndMessaging::*};

const TITLE: windows::core::PCWSTR = w!("ExactClipboardKinds");

// Wake each subscription in this process after a background copy.
pub(crate) unsafe fn activated() {
    let mut previous = None;
    while let Ok(hwnd) = FindWindowExW(Some(HWND_MESSAGE), previous, w!("STATIC"), TITLE) {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
        previous = Some(hwnd);
    }
}

pub(crate) unsafe fn listen(
    on_close: impl FnOnce(Box<dyn FnOnce() + Send>),
    closed: impl Fn() -> bool,
    mut refresh: impl FnMut(u32) -> bool,
) -> windows::core::Result<()> {
    let hwnd = CreateWindowExW(
        Default::default(),
        w!("STATIC"),
        TITLE,
        Default::default(),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        None,
        None,
    )?;

    let target = Arc::new(Mutex::new(Some(hwnd.0 as usize)));
    let result = AddClipboardFormatListener(hwnd).and_then(|()| {
        let wake = target.clone();
        on_close(Box::new(move || {
            // Hold the lock through the post so teardown cannot recycle the handle.
            if let Some(address) = *wake.lock().unwrap() {
                let _ = PostMessageW(Some(HWND(address as _)), WM_NULL, WPARAM(0), LPARAM(0));
            }
        }));
        let mut msg = MSG::default();
        while !closed() {
            if matches!(msg.message, WM_NULL | WM_CLIPBOARDUPDATE) && !refresh(msg.message) {
                break;
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            DispatchMessageW(&msg);
        }
        RemoveClipboardFormatListener(hwnd)
    });
    *target.lock().unwrap() = None;
    result.and(DestroyWindow(hwnd))
}
