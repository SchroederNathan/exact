use super::{flags, Input, Key};
use display::keymap::Value;

/// The press of a key. `typed` is what Windows made of it, and `layout` answers what the key types
/// without Control and Alt.
pub(crate) fn press(
    (code, name): (&'static str, &'static str),
    typed: Option<Value>,
    mut held: crate::Held,
    layout: impl FnOnce() -> Option<Value>,
) -> Input {
    let key = if display::keymap::is_name(name) {
        Value::Name(name)
    } else {
        // AltGr arrives as Control and Alt. It has done its work once it chose a character.
        if typed.is_some() && held.control && held.alt {
            (held.control, held.alt) = (false, false);
        }
        let unlocked = || Value::Name(display::keymap::unlocked(code).unwrap_or(""));
        typed.or_else(layout).unwrap_or_else(unlocked)
    };
    Input::Physical(Key {
        code,
        key,
        flags: flags(held),
        down: true,
    })
}

/// The release of a key. `graph` answers whether AltGr chooses a character of the key.
pub(crate) fn release(
    (code, name): (&'static str, &'static str),
    mut held: crate::Held,
    graph: impl FnOnce() -> bool,
) -> Input {
    if held.control && held.alt && !display::keymap::is_name(name) && graph() {
        (held.control, held.alt) = (false, false);
    }
    Input::Physical(Key::up(code, flags(held)))
}

/// The `code` of the key, and its `key` on a US keyboard. Set 1 scan codes agree with the shared
/// key table for the main block. The extended prefix distinguishes the navigation cluster from the
/// number pad.
pub(crate) fn physical(lparam: isize) -> Option<(&'static str, &'static str)> {
    let scan = ((lparam >> 16) & 255) as u32;
    let code = if lparam & (1 << 24) == 0 {
        match scan {
            0x73 => 89,
            0x7d => 124,
            89.. => return None,
            _ => scan,
        }
    } else {
        match scan {
            28 => 96,
            29 => 97,
            53 => 98,
            56 => 100,
            71 => 102,
            72 => 103,
            73 => 104,
            75 => 105,
            77 => 106,
            79 => 107,
            80 => 108,
            81 => 109,
            82 => 110,
            83 => 111,
            91 => 125,
            92 => 126,
            93 => 127,
            _ => return None,
        }
    };
    display::keymap::key(code, false)
}
