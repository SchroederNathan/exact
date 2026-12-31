//! Only the test program publishes the window and its painted targets.
use display::{frame::Grid, Rect};
use exact_scene::Kind;
use std::{fs, path::PathBuf};

/// Asks for a still window. `wparam` numbers the request.
pub(super) const HOLD: u32 = super::WM_APP + 0x700;
pub(super) const KEYBOARD: u32 = HOLD + 1;

pub(crate) enum Request {
    Hold(usize),
    Delivered,
    Refused,
    #[cfg(feature = "surfaces")]
    Commit(u32, String),
}

impl Request {
    pub(super) fn accepted(self, _display: &mut crate::Display<impl crate::Sources>) -> bool {
        match self {
            Self::Delivered => true,
            #[cfg(feature = "surfaces")]
            Self::Commit(node, text) => _display.view.surfaces.commit(&_display.host, node, text),
            _ => false,
        }
    }
}

/// Only the case's window thread changes its keyboard state. A positive virtual key
/// presses it and a negative one releases it. Zero delivers the case's text.
pub(super) unsafe fn keyboard(port: &super::Port, node: u32, code: isize) -> Request {
    use super::*;
    if code == 0 {
        let Some(bytes) = directory()
            .ok()
            .and_then(|dir| fs::read(dir.join("edit")).ok())
        else {
            return Request::Refused;
        };
        let Ok((text, append)) = serde_json::from_slice::<(String, bool)>(&bytes) else {
            return Request::Refused;
        };
        #[cfg(feature = "forms")]
        if let Some(editor) = &port.children.forms {
            if port.children.editor().is_some_and(|e| e.node == node) {
                return match editor.type_text(port, node, text, append) {
                    Ok(true) => Request::Delivered,
                    _ => Request::Refused,
                };
            }
        }
        #[cfg(feature = "surfaces")]
        if !append {
            return Request::Commit(node, text);
        }
        return Request::Refused;
    }
    let down = code > 0;
    let vk = code.unsigned_abs();
    let mut state = [0u8; 256];
    if vk >= state.len() || GetKeyboardState(state.as_mut_ptr()) == 0 {
        return Request::Refused;
    }
    let hwnd = GetFocus();
    if hwnd != port.hwnd {
        #[cfg(feature = "forms")]
        if !port
            .children
            .editor()
            .is_some_and(|e| e.window.0 == hwnd && (!down || e.node == node))
        {
            return Request::Refused;
        }
        #[cfg(not(feature = "forms"))]
        return Request::Refused;
    }
    let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX);
    let (message, flags) = crate::authored::key_message(&mut state, vk as u16, down, scan);
    if SetKeyboardState(state.as_ptr()) == 0 {
        return Request::Refused;
    }
    let msg = MSG {
        hwnd,
        message,
        wParam: vk,
        lParam: flags,
        ..Default::default()
    };
    #[cfg(feature = "fields")]
    match port.field_key(&msg) {
        Ok(true) => return Request::Delivered,
        Ok(false) => (),
        Err(_) => return Request::Refused,
    }
    TranslateMessage(&msg);
    DispatchMessageW(&msg);
    // A field receives the translated character separately. Queue the receipt after its edit.
    let mut typed = MSG::default();
    let (first, last) = if message == WM_SYSKEYDOWN {
        (WM_SYSCHAR, WM_SYSDEADCHAR)
    } else {
        (WM_CHAR, WM_DEADCHAR)
    };
    while PeekMessageW(&mut typed, hwnd, first, last, PM_REMOVE) != 0 {
        if typed.message == WM_QUIT {
            PostQuitMessage(typed.wParam as i32);
            return Request::Refused;
        }
        DispatchMessageW(&typed);
    }
    Request::Delivered
}

/// Tell the driver what the window shows. False means that a newer frame is due first.
pub(super) fn publish<C: crate::Sources>(
    display: &crate::Display<C>,
    window: usize,
    delivered: Option<usize>,
    bitmap: bool,
    held: Option<usize>,
) -> Result<bool, String> {
    let host = &display.host;
    let Some(frame) = host.presented().filter(|_| !host.stale()) else {
        return Ok(false);
    };
    let grid = Grid::new(host.size(), display.view.shown);
    let edges = |r: Rect| [r.x, r.y, r.x + r.w, r.y + r.h];
    let mut targets: Vec<serde_json::Value> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    let mut covers = Vec::new();
    let mut passwords = Vec::new();
    let mut unpainted = crate::authored::mounted(host);
    #[cfg(feature = "surfaces")]
    let drawing: Vec<_> = display.view.surfaces.drawing().collect();
    #[cfg(not(feature = "surfaces"))]
    let drawing: Vec<u32> = Vec::new();
    for place in &frame.places {
        let shown = place.rect.intersect(place.clip);
        let bounds = grid.rect(shown);
        let meta = host.companion().nodes.get(&place.node).map(AsRef::as_ref);
        if let Some(id) = meta
            .filter(|m| !m.secure)
            .and_then(|m| m.test_id.as_deref())
        {
            crate::authored::fragment(
                &mut unpainted,
                id,
                !bounds.is_empty(),
                place.rect.is_empty() || !shown.is_empty(),
            );
        }
        if bounds.is_empty() {
            continue;
        }
        let secure = meta.is_some_and(|m| m.secure);
        let item = host.snapshot().item(place.node);
        let kind = item.and_then(|i| Kind::of(i.node.kind));
        let cover = if secure {
            Some("password")
        } else if kind == Some(Kind::WebView) {
            Some("document")
        } else {
            drawing.contains(&place.node).then_some("drawing")
        };
        covers.extend(cover.map(|why| (why, edges(shown))));
        let Some(id) = meta.and_then(|m| m.test_id.as_deref()) else {
            continue;
        };
        if secure {
            passwords.push(id);
            continue;
        }
        // A wrapped link has one hit rectangle per fragment. Tap inside
        // the first visible one, since the union can include another link.
        if let Some(&at) = seen.get(&place.node) {
            let target: &mut serde_json::Value = &mut targets[at];
            let boxes = target["boxes"].as_array_mut().unwrap();
            boxes.push(serde_json::json!([edges(place.rect), edges(shown)]));
            continue;
        }
        let flags = item.map_or(0, |i| i.node.flags);
        let editable = crate::authored::editable(kind, flags, meta);
        seen.insert(place.node, targets.len());
        targets.push(serde_json::json!({
            "id": id,
            "node": place.node,
            "focused": host.focus() == Some(place.node),
            "disabled": crate::authored::disabled(host, place.node),
            "editable": editable,
            "canvas": kind == Some(Kind::Canvas),
            "point": [bounds.x + bounds.w / 2, bounds.y + bounds.h / 2],
            "text": crate::tree::visible_text(host, place.node),
            "boxes": [[edges(place.rect), edges(shown)]],
        }));
    }
    let dir = directory()?;
    #[cfg(feature = "uniform")]
    if held.is_some() && !bitmap {
        // Without the file the driver says that there is no picture.
        let file = dir.join("picture");
        let _ = fs::remove_file(&file);
        let labels = display.view.labels.as_ref();
        let uniform = labels.and_then(|labels| labels.uniform.as_ref());
        if let Some((width, pixels)) = uniform.and_then(|uniform| uniform.picture()) {
            fs::write(file, [&width.to_le_bytes()[..], &pixels].concat())
                .map_err(|e| e.to_string())?;
        }
    }
    // A change of focus alone can move an editor, so both counts tell a page from the next.
    let version = display
        .view
        .targets
        .version
        .load(std::sync::atomic::Ordering::Acquire);
    let shown = serde_json::json!({
        "window": window,
        "delivered": delivered,
        "hold": HOLD,
        "keyboard": KEYBOARD,
        "held": held,
        "version": version + display.view.installs,
        "bitmap": bitmap,
        "scale": grid.scale(),
        "targets": targets,
        "unpainted": unpainted,
        "last_error": host.last_call_error(),
        "passwords": passwords,
        "covers": covers,
    });
    let next = dir.join("next");
    fs::write(&next, shown.to_string())
        .and_then(|()| replace(|| fs::rename(&next, dir.join("shown"))))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

fn directory() -> Result<PathBuf, String> {
    std::env::var_os("EXACT_TEST_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| "missing test directory".into())
}

/// Present nothing while the driver reads the window. It removes the request's file when it is done.
pub(super) fn keep_still(held: Option<usize>) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let Some(request) = held else {
        return Ok(());
    };
    let file = directory()?.join(format!("hold-{request}"));
    let deadline = Instant::now() + Duration::from_secs(15);
    while file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn replace(mut rename: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match rename() {
            // The reader may still hold the previous frame. If the case times
            // out, leave the window alive for the driver to close.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                if Instant::now() >= deadline {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            result => return result,
        }
    }
}

#[test]
fn a_reader_cannot_abort_the_presentation() {
    let mut errors = [5, 32, 33].into_iter();
    replace(|| match errors.next() {
        Some(code) => Err(std::io::Error::from_raw_os_error(code)),
        None => Ok(()),
    })
    .unwrap();
    assert!(replace(|| Err(std::io::ErrorKind::NotFound.into())).is_err());
}
