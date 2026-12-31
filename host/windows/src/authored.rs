//! What an authored test can send and what the presented frame acknowledges.
use crate::{Display, Input, Message, Sources};
use display::host::TerminalNodeMeta;
use exact_scene::Kind;

/// Moving the page turns a release into a lift. A lift ends a drag but cannot activate a tap.
pub(super) fn observe<C: Sources>(
    display: &Display<C>,
    message: &Message,
    delivered: Option<usize>,
    dragging: &mut bool,
) -> Option<usize> {
    match message.input {
        Input::Down(..) | Input::Up(..) => *dragging = false,
        Input::MouseUp(..) => (),
        #[cfg(feature = "pointers")]
        Input::MouseDown(..) => *dragging = false,
        #[cfg(feature = "pointers")]
        Input::MouseMove(_, _, _, crate::Button::Down | crate::Button::Dragged) => *dragging = true,
        _ => return delivered,
    }
    match display.view.accept_for::<C>(message)? {
        Input::Cancel => None,
        #[cfg(feature = "pointers")]
        Input::Lift(..) if !*dragging => None,
        _ => delivered.map(|n| n + 1),
    }
}

pub(super) type Missing<'a> = std::collections::BTreeMap<&'a str, &'static str>;

const MULTIPLE: &str = "no visible box for any matching element";

pub(super) fn mounted<C: Sources>(host: &crate::Host<C>) -> Missing<'_> {
    let scene = host.snapshot();
    let mut missing = Missing::new();
    for (&node, meta) in &host.companion().nodes {
        let Some(id) = meta.test_id.as_deref() else {
            continue;
        };
        if meta.secure || scene.item(node).is_none() {
            continue;
        }
        let hidden = std::iter::successors(Some(node), |&n| scene.parent(n))
            .any(|n| scene.display_none(n) || host.hides(n));
        missing
            .entry(id)
            .and_modify(|reason| *reason = MULTIPLE)
            .or_insert(if hidden {
                "hidden"
            } else {
                "without a painted box"
            });
    }
    missing
}

pub(super) fn fragment(missing: &mut Missing<'_>, id: &str, visible: bool, empty: bool) {
    if visible {
        missing.remove(id);
    } else if let Some(reason) = missing.get_mut(id) {
        if *reason == MULTIPLE {
            return;
        }
        *reason = if empty { "zero-sized" } else { "clipped" };
    }
}

pub(super) fn disabled<C: Sources>(host: &crate::Host<C>, node: u32) -> bool {
    !host.usable(node)
}

pub(super) fn editable(kind: Option<Kind>, flags: u32, meta: Option<&TerminalNodeMeta>) -> bool {
    let prefs = meta.and_then(|m| m.preferences.as_ref());
    match kind {
        Some(Kind::Field) => {
            flags & exact_scene::flag::EDITABLE != 0 && !prefs.is_some_and(|p| p.read_only)
        }
        Some(Kind::Canvas) => prefs
            .and_then(|p| p.input_mode.as_deref())
            .is_some_and(|m| m.eq_ignore_ascii_case("text")),
        _ => false,
    }
}

pub(super) fn key_flags(scan: u32, down: bool) -> isize {
    let extended = u32::from(scan >> 8 == 0xe0);
    let flags = if down { 0 } else { 3 << 30 };
    (1 | (scan & 255) << 16 | extended << 24 | flags) as isize
}

/// The layout reads generic modifiers. A control can also ask which side is down.
pub(super) fn key_message(state: &mut [u8; 256], vk: u16, down: bool, scan: u32) -> (u32, isize) {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let value = if down { 0x80 } else { 0 };
    state[usize::from(vk)] = value;
    let left = match vk {
        VK_SHIFT => Some(VK_LSHIFT),
        VK_CONTROL => Some(VK_LCONTROL),
        VK_MENU => Some(VK_LMENU),
        _ => None,
    };
    if let Some(key) = left {
        state[usize::from(key)] = value;
    }
    let held = |key: u16| state[usize::from(key)] & 0x80 != 0;
    let alt = (vk == VK_MENU || held(VK_MENU)) && !held(VK_CONTROL);
    let message = match (alt || vk == VK_F10, down) {
        (true, true) => WM_SYSKEYDOWN,
        (true, false) => WM_SYSKEYUP,
        (false, true) => WM_KEYDOWN,
        (false, false) => WM_KEYUP,
    };
    (
        message,
        key_flags(scan, down) | (isize::from(alt && held(VK_MENU)) << 29),
    )
}

#[cfg(all(test, feature = "pointers"))]
mod tests {
    use super::*;
    use crate::{Button, Held};

    #[test]
    fn hidden_parent_explains_a_missing_child() {
        let plan = contract::compile(
            r#"component App:
  view:
    column display="none":
      button "Stage" testId="stage"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        assert_eq!(mounted(&page.host)["stage"], "hidden");
    }

    #[test]
    fn duplicate_targets_have_a_common_reason() {
        let plan = contract::compile(
            r#"component App:
  view:
    column:
      button "One" testId="stage" display="none"
      button "Two" testId="stage"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let mut missing = mounted(&page.host);
        fragment(&mut missing, "stage", false, false);
        assert_eq!(missing["stage"], "no visible box for any matching element");
        fragment(&mut missing, "stage", true, false);
        assert!(missing.is_empty());
    }

    #[test]
    fn a_clipped_fragment_cannot_hide_a_visible_link() {
        let mut missing = Missing::from([("link", "without a painted box")]);
        fragment(&mut missing, "link", true, false);
        fragment(&mut missing, "link", false, false);
        assert!(missing.is_empty());
    }

    #[test]
    fn only_a_drag_can_finish_with_a_lift_after_layout_moves() {
        let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let targets = page.targets();
        let mut dragging = false;
        let keys = Held::default();
        let down = || targets.capture(Input::MouseDown(5, 5, keys));
        let up = || targets.capture(Input::MouseUp(25, 5, keys));
        let motion = targets.capture(Input::MouseMove(25, 5, keys, Button::Dragged));
        let mut count = observe(&page, &down(), Some(0), &mut dragging);
        count = observe(&page, &motion, count, &mut dragging);
        let end = up();
        page.view.publish(true, true, true);
        assert!(matches!(page.view.accept(&end), Some(Input::Lift(..))));
        assert_eq!(observe(&page, &end, count, &mut dragging), Some(3));
        let press = down();
        let count = observe(&page, &press, Some(0), &mut dragging);
        let release = up();
        page.view.publish(true, true, true);
        assert_eq!(observe(&page, &release, count, &mut dragging), None);
        assert_eq!(observe(&page, &press, Some(0), &mut dragging), None);
    }

    #[test]
    fn an_inert_button_is_disabled_and_a_modal_hides_the_page_targets() {
        let plan = contract::compile(
            r#"component App:
  view:
    column:
      button "Open" commandfor="edit" command="show-modal" testId="open" width=100 height=30
      column inert=true:
        button "Behind" testId="behind" width=100 height=30
      dialog id="edit" aria-label="Edit":
        button "Close" commandfor="edit" command="close" testId="close"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (300, 200), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let open = page.host.find("open").unwrap();
        let behind = page.host.find("behind").unwrap();
        let shown = page.host.presented().unwrap();
        assert!(shown.places.iter().any(|p| p.node == behind));
        assert!(disabled(&page.host, behind));
        assert!(!disabled(&page.host, open));
        for input in [Input::Down(5, 5), Input::Up(5, 5)] {
            page.dispatch(input, |frame, _| Ok(frame)).unwrap();
        }
        let shown = page.host.presented().unwrap();
        assert!(shown.card.is_some());
        assert!(!shown.places.iter().any(|p| p.node == open));
        assert!(!disabled(&page.host, page.host.find("close").unwrap()));
    }

    #[cfg(feature = "forms")]
    #[test]
    fn a_field_can_take_focus_even_when_typing_is_refused() {
        struct Page;
        impl crate::Calls for Page {
            fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
                ().call(source, args, answer);
            }
        }
        impl Sources for Page {
            const NAMES: &'static [&'static str] = &[];
            const FORMS: bool = true;
        }
        let plan = contract::compile(
            r#"component App:
  state words = ""
  view:
    column:
      input value=words width=100 height=30 aria-label="Words" testId="words"
      input value="Fixed" readonly=true width=100 height=30 aria-label="Code" testId="code"
"#,
        )
        .unwrap();
        let mut page = Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        for (id, y, writable) in [("words", 5, true), ("code", 35, false)] {
            let (&node, meta) = page
                .host
                .companion()
                .nodes
                .iter()
                .find(|(_, m)| m.test_id.as_deref() == Some(id))
                .unwrap();
            let row = page.host.snapshot().item(node).unwrap().node;
            assert_eq!(
                editable(Kind::of(row.kind), row.flags, Some(meta)),
                writable,
                "{id}"
            );
            for input in [
                Input::MouseDown(5, y, Held::default()),
                Input::MouseUp(5, y, Held::default()),
            ] {
                let message = page.targets().capture(input);
                page.deliver(message, |frame, _| Ok(frame)).unwrap();
            }
            let active = page.forms().active.unwrap();
            assert_eq!(page.host.focus(), Some(node));
            assert_eq!(active.face.field.node, node);
            assert_eq!(active.face.read_only, !writable);
        }
    }

    #[test]
    fn alt_chords_use_system_messages_and_control_alt_types() {
        use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
        let mut state = [0; 256];
        for (key, left) in [
            (VK_SHIFT, VK_LSHIFT),
            (VK_CONTROL, VK_LCONTROL),
            (VK_MENU, VK_LMENU),
        ] {
            for down in [true, false] {
                key_message(&mut state, key, down, 0);
                assert_eq!(state[usize::from(left)] != 0, down);
            }
        }
        let mut send = |vk, down| key_message(&mut state, vk, down, 0);
        assert_eq!(send(VK_MENU, true).0, WM_SYSKEYDOWN);
        for key in [VK_A, VK_LEFT, VK_RETURN] {
            let (message, flags) = send(key, true);
            assert_eq!(message, WM_SYSKEYDOWN);
            assert_ne!(flags & (1 << 29), 0);
            assert_eq!(send(key, false).0, WM_SYSKEYUP);
        }
        assert_eq!(send(VK_MENU, false).0, WM_SYSKEYUP);
        assert_eq!(send(VK_F10, true), (WM_SYSKEYDOWN, 1));
        assert_eq!(send(VK_F10, false).0, WM_SYSKEYUP);
        assert_eq!(send(VK_CONTROL, true).0, WM_KEYDOWN);
        assert_eq!(send(VK_MENU, true).0, WM_KEYDOWN);
        assert_eq!(send(VK_A, true), (WM_KEYDOWN, 1));
    }

    #[cfg(feature = "surfaces")]
    #[test]
    fn navigation_and_meta_keep_the_extended_scan_code() {
        for (_vk, scan, name) in [
            (36, 0xe047, "Home"),
            (38, 0xe048, "ArrowUp"),
            (33, 0xe049, "PageUp"),
            (37, 0xe04b, "ArrowLeft"),
            (39, 0xe04d, "ArrowRight"),
            (35, 0xe04f, "End"),
            (40, 0xe050, "ArrowDown"),
            (34, 0xe051, "PageDown"),
            (45, 0xe052, "Insert"),
            (46, 0xe053, "Delete"),
            (91, 0xe05b, "MetaLeft"),
        ] {
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                    MapVirtualKeyW, MAPVK_VK_TO_VSC_EX,
                };
                assert_eq!(
                    unsafe { MapVirtualKeyW(_vk, MAPVK_VK_TO_VSC_EX) },
                    scan,
                    "{name}"
                );
            }
            for down in [true, false] {
                let code = |scan| crate::surfaces::physical(key_flags(scan, down)).map(|k| k.0);
                assert_eq!(code(scan), Some(name));
                assert_ne!(code(scan & 255), Some(name));
            }
        }
    }
}
