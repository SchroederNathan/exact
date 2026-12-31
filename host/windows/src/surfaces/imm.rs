//! Window messages and IMM buffers, independent of the window and its input context.
use super::composition::Update;
use windows_sys::Win32::UI::{
    Input::{Ime::*, KeyboardAndMouse::VK_PROCESSKEY},
    WindowsAndMessaging::*,
};

#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    Start,
    Compose,
    End,
    Context(isize),
    Consume,
    Detach,
}

pub(crate) fn action(msg: u32, w: usize, l: isize) -> Option<Action> {
    match msg {
        WM_KILLFOCUS => Some(Action::Detach),
        WM_IME_SETCONTEXT => Some(Action::Context(l & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => Some(Action::Start),
        WM_IME_ENDCOMPOSITION => Some(Action::End),
        WM_IME_COMPOSITION => Some(Action::Compose),
        // DefWindowProc would translate the result a second time into WM_CHAR.
        WM_IME_CHAR => Some(Action::Consume),
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP if w == VK_PROCESSKEY as usize => {
            Some(Action::Consume)
        }
        _ => None,
    }
}

pub(crate) fn decode(flags: u32, query: impl Fn(u32, &mut [u8]) -> i32) -> Update {
    let bytes = |kind| {
        let size = query(kind, &mut []);
        if size <= 0 {
            return Vec::new();
        }
        let mut data = vec![0u8; size as usize];
        let count = query(kind, &mut data);
        data.truncate(count.max(0) as usize);
        data
    };
    let string = |kind| {
        let data = bytes(kind);
        char::decode_utf16(
            data.chunks_exact(2)
                .map(|u| u16::from_le_bytes([u[0], u[1]])),
        )
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect::<String>()
    };
    let mut update = Update {
        result: (flags & GCS_RESULTSTR != 0).then(|| string(GCS_RESULTSTR)),
        end: flags == 0,
        ..Default::default()
    };
    if flags & (GCS_COMPSTR | GCS_COMPATTR | GCS_COMPCLAUSE | GCS_CURSORPOS) != 0 {
        let draft = string(GCS_COMPSTR);
        if draft.is_empty() {
            update.end = flags & GCS_COMPSTR != 0 && update.result.is_none();
            return update;
        }
        update.draft = Some(draft);
        update.attributes = bytes(GCS_COMPATTR);
        update.cursor = query(GCS_CURSORPOS, &mut []).max(0) as usize;
    }
    update
}

#[test]
fn only_ime_keys_and_duplicate_characters_are_swallowed() {
    for msg in [WM_KEYDOWN, WM_SYSKEYDOWN, WM_KEYUP, WM_SYSKEYUP] {
        assert_eq!(
            action(msg, VK_PROCESSKEY as usize, 0),
            Some(Action::Consume)
        );
        assert_eq!(action(msg, 65, 0), None);
    }
    assert_eq!(action(WM_IME_CHAR, 65, 0), Some(Action::Consume));
    assert_eq!(action(WM_CHAR, 65, 0), None);
    assert_eq!(
        action(WM_IME_SETCONTEXT, 1, 0x8000000fu32 as isize),
        Some(Action::Context(15))
    );
    assert_eq!(action(WM_IME_STARTCOMPOSITION, 0, 0), Some(Action::Start));
    assert_eq!(action(WM_IME_COMPOSITION, 0, 0), Some(Action::Compose));
    assert_eq!(action(WM_IME_ENDCOMPOSITION, 0, 0), Some(Action::End));
    assert_eq!(action(WM_KILLFOCUS, 0, 0), Some(Action::Detach));
}

#[test]
fn conversion_reads_utf16_bytes_attributes_and_cursor() {
    let update = decode(GCS_RESULTSTR | GCS_COMPSTR, |kind, buf| {
        let data: &[u8] = match kind {
            GCS_RESULTSTR => &[0xe5, 0x65],
            GCS_COMPSTR => &[0x3d, 0xd8, 0xfe, 0xdd, 0x2c, 0x67],
            GCS_COMPATTR => &[2, 2, 1],
            GCS_CURSORPOS => return 2,
            _ => panic!("unexpected query {kind}"),
        };
        if !buf.is_empty() {
            buf.copy_from_slice(data);
        }
        data.len() as i32
    });
    assert_eq!(update.result.as_deref(), Some("日"));
    assert_eq!(update.draft.as_deref(), Some("🗾本"));
    assert_eq!(update.attributes, [2, 2, 1]);
    assert_eq!(update.cursor, 2);
    assert!(!update.end);
    assert!(decode(GCS_COMPSTR, |_, _| 0).end);
    assert!(decode(0, |_, _| unreachable!()).end);
}

#[test]
fn missing_cursor_snapshot_does_not_cancel_a_draft() {
    let cursor = decode(GCS_CURSORPOS, |_, _| 0);
    assert!(!cursor.end);
    assert!(cursor.draft.is_none());
    let commit = decode(GCS_RESULTSTR | GCS_COMPSTR, |kind, buf| {
        if kind != GCS_RESULTSTR {
            return 0;
        }
        if !buf.is_empty() {
            buf.copy_from_slice(&[0xe5, 0x65]);
        }
        2
    });
    assert_eq!(commit.result.as_deref(), Some("日"));
    assert!(!commit.end);
}
