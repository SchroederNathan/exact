use crate::Held;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_SYSKEYDOWN};

pub fn name(message: u32, key: u16, held: Held) -> Option<&'static str> {
    Some(match key {
        VK_LEFT if held.alt => "ArrowLeft",
        VK_UP if held.alt => "ArrowUp",
        _ if message == WM_SYSKEYDOWN => return None,
        #[cfg(feature = "range-text")]
        VK_F2 => "F2",
        VK_F5 => "F5",
        VK_A..=VK_Z if held.control && !held.alt => {
            let index = usize::from(key - VK_A);
            &"abcdefghijklmnopqrstuvwxyz"[index..index + 1]
        }
        VK_LEFT => "ArrowLeft",
        VK_RIGHT => "ArrowRight",
        VK_UP => "ArrowUp",
        VK_DOWN => "ArrowDown",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_DELETE => "Delete",
        VK_ESCAPE => "Escape",
        VK_SPACE => " ",
        VK_HOME => "Home",
        VK_END => "End",
        VK_NEXT => "PageDown",
        VK_PRIOR => "PageUp",
        VK_BROWSER_BACK => "BrowserBack",
        _ => return None,
    })
}
