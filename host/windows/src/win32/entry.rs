//! Keep the live draft on the window thread. Apply a replacement only
//! with its presented field and the draft revision its action saw.
use super::{Display, Message, Port};
use crate::field::{Control, Face, FieldHost, LIMIT};
use exact_windows_editor::{
    tsf::{Contrast, Line},
    Edit, Field,
};
use windows::{
    core::{w, Error, Result},
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const INSTALL: u32 = WM_APP + 5;

struct Placement {
    faces: [Option<Face>; LIMIT],
    version: u64,
    focused: Option<u32>,
    height: i32,
    #[cfg(feature = "range-text")]
    replacement: Option<(Field, u64, Box<display::TextReplacement>)>,
}

#[derive(Default)]
pub(crate) struct Pending {
    last: Option<(u64, Option<u32>, [Option<(u32, u32)>; LIMIT])>,
    next: Option<Placement>,
}

pub(super) fn publish<C: crate::Sources>(
    handle: usize,
    display: &mut Display<C>,
) -> std::result::Result<(), String> {
    let size = display.view.shown;
    let grid = display::frame::Grid::new(display.host.size(), size);
    let mut faces: [Option<Face>; LIMIT] = Default::default();
    let mut version = 0;
    for (i, slot) in faces.iter_mut().take(C::INPUTS).enumerate() {
        let (mut face, shown) = display
            .input_face_at(i)
            .ok_or("the native input must remain in the display")?;
        face.area = grid.rect(face.area);
        *slot = Some(face);
        version = shown;
    }
    let focused = display.host.focus();
    #[cfg(feature = "range-text")]
    let replacement = display.take_field_replacement();
    #[cfg(feature = "range-text")]
    let unchanged = replacement.is_none();
    #[cfg(not(feature = "range-text"))]
    let unchanged = true;
    let notify = {
        let mut pending = display.view.targets.field.lock().unwrap();
        let colors = faces
            .each_ref()
            .map(|face| face.as_ref().and_then(|f| f.colors));
        let key = (version, focused, colors);
        if unchanged && pending.last == Some(key) {
            return Ok(());
        }
        pending.last = Some(key);
        pending
            .next
            .replace(Placement {
                faces,
                version,
                focused,
                height: size.1 as i32,
                #[cfg(feature = "range-text")]
                replacement,
            })
            .is_none()
    };
    if notify {
        unsafe { PostMessageW(Some(HWND(handle as _)), INSTALL, WPARAM(0), LPARAM(0)) }
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

unsafe extern "system" fn child(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    LRESULT(super::procedure(hwnd.0, msg, w.0, l.0))
}

impl Face {
    pub fn contrast(&self) -> Option<Contrast> {
        let rgb = |rgba: u32| {
            let [r, g, b, _] = rgba.to_be_bytes();
            COLORREF(u32::from_le_bytes([r, g, b, 0]))
        };
        self.colors.map(|(paper, text)| Contrast {
            paper: rgb(paper),
            text: rgb(text),
        })
    }
}

impl Port {
    fn post_field(&self, message: Message) -> Result<()> {
        self.tx
            .try_send(message)
            .map_err(|_| Error::new(E_FAIL, "field input queue is full or closed"))
    }

    pub(super) fn controls(&self) -> impl Iterator<Item = &Control> {
        self.children.iter().filter_map(|slot| slot.get())
    }

    fn sender(&self, hwnd: HWND) -> Result<Field> {
        self.controls()
            .find(|c| c.hwnd == hwnd)
            .map(|c| c.id)
            .ok_or_else(|| E_UNEXPECTED.into())
    }

    unsafe fn attach(&self, index: usize, face: &Face, version: u64) -> Result<()> {
        if index == 0 {
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                hInstance: GetModuleHandleW(None)?.into(),
                hCursor: LoadCursorW(None, IDC_IBEAM)?,
                lpszClassName: w!("ExactField"),
                lpfnWndProc: Some(child),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::from_thread());
            }
        }
        let field = Control::new(HWND(self.hwnd), face, version, Line::interactive)?;
        let hwnd = field.hwnd;
        field.set_limit(face.max_length);
        self.children[index]
            .set(field)
            .map_err(|_| Error::from(E_UNEXPECTED))?;
        SetLastError(WIN32_ERROR(0));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, self as *const Self as isize);
        if GetLastError().is_err() {
            return Err(Error::from_thread());
        }
        Ok(())
    }

    pub(super) unsafe fn field_message(
        &self,
        hwnd: super::HWND,
        msg: u32,
        w: usize,
        l: isize,
    ) -> Option<Result<isize>> {
        if hwnd == self.hwnd && msg == INSTALL {
            return Some(self.install().map(|_| 0));
        }
        if let Some(field) = self.controls().find(|c| c.hwnd.0 == hwnd) {
            return Some(field.handle(self, msg, WPARAM(w), LPARAM(l)).map(|v| v.0));
        }
        if hwnd == self.hwnd && matches!(msg, WM_LBUTTONDOWN | WM_CONTEXTMENU) {
            let field = self.sender(GetFocus()).ok()?;
            let _ = SetFocus(Some(HWND(self.hwnd)));
            if let Err(e) = self.post_field(self.targets.field_focus(field, false)) {
                return Some(Err(e));
            }
        }
        None
    }

    pub(super) unsafe fn field_key(&self, msg: &super::MSG) -> Result<bool> {
        let Some(field) = self.controls().find(|c| c.hwnd.0 == msg.hwnd) else {
            return Ok(false);
        };
        #[cfg(any(feature = "picker-result", feature = "paired-fields"))]
        let eligible = self.children.get(1).is_some_and(|c| c.get().is_some())
            && matches!(VIRTUAL_KEY(msg.wParam as u16), VK_F | VK_F3 | VK_ESCAPE);
        #[cfg(feature = "picker-result")]
        let eligible = eligible
            || self.targets.picker.is_some_and(|(letter, _)| {
                msg.wParam == usize::from(VK_ESCAPE.0)
                    || msg.wParam == letter.to_ascii_uppercase() as usize
            });
        #[cfg(any(feature = "picker-result", feature = "paired-fields"))]
        let shortcut = if msg.message == WM_KEYDOWN && eligible && !field.store().is_composing() {
            let held = super::modifiers();
            super::keys::name(msg.message, msg.wParam as u16, held).and_then(|name| {
                self.targets
                    .field_shortcut(field.id, name, held, msg.lParam & (1 << 30) != 0)
            })
        } else {
            None
        };
        // A text service may end composition without consuming the key.
        let find = if self.find_keys
            && msg.message == WM_KEYDOWN
            && msg.wParam == usize::from(VK_F3.0)
            && msg.lParam & (1 << 30) == 0
            && msg.lParam as u16 == 1
            && field.store().submit_target().is_some()
        {
            let held = super::modifiers();
            (!held.control && !held.alt && !held.meta).then_some((held.shift, field.revision.get()))
        } else {
            None
        };
        if field.key(
            self,
            &MSG {
                hwnd: field.hwnd,
                message: msg.message,
                wParam: WPARAM(msg.wParam),
                lParam: LPARAM(msg.lParam),
                ..Default::default()
            },
        )? {
            return Ok(true);
        }
        if let Some((back, shown)) = find {
            if field.prepare_command(self)? {
                if let Some((id, revision)) = field.store().submit_target() {
                    self.post_field(self.targets.find_again(id, shown, revision, back))?;
                }
            }
            return Ok(true);
        }
        #[cfg(any(feature = "picker-result", feature = "paired-fields"))]
        if let Some(message) = shortcut {
            if field.prepare_command(self)? {
                self.post_field(message)?;
            }
            return Ok(true);
        }
        Ok(false)
    }
}

impl FieldHost for Port {
    fn closing(&self) -> bool {
        unsafe { GetWindowLongPtrW(HWND(self.hwnd), GWLP_USERDATA) == 0 }
    }

    fn edit(&self, edit: Edit) -> Result<()> {
        #[cfg(feature = "before-unload")]
        if let Some(guard) = &self.guard {
            let index = self
                .controls()
                .position(|c| c.id == edit.field)
                .ok_or(E_UNEXPECTED)?;
            guard.revisions[index].set(edit.revision);
        }
        self.post_field(self.targets.edit(edit))
    }

    fn submit(&self, field: Field, displayed: u64, revision: u64) -> Result<()> {
        self.post_field(self.targets.submit(field, displayed, revision))
    }

    unsafe fn focused(&self, hwnd: HWND) -> Result<()> {
        self.post_field(self.targets.field_focus(self.sender(hwnd)?, true))
    }

    unsafe fn traverse(&self, hwnd: HWND, back: bool) -> Result<()> {
        self.post_field(self.targets.field_tab(self.sender(hwnd)?, back))
    }

    unsafe fn reveal_area(&self, _: RECT, _: Option<bool>) -> Result<()> {
        // Admission excludes every scrolling ancestor.
        Ok(())
    }

    unsafe fn install(&self) -> Result<()> {
        let pending = self.targets.field.lock().unwrap().next.take();
        let Some(frame) = pending else { return Ok(()) };
        let parent = HWND(self.hwnd);
        let mut target = parent;
        for (index, face) in frame.faces.iter().enumerate() {
            let Some(face) = face else { continue };
            if self.children[index].get().is_none() {
                self.attach(index, face, frame.version)?;
            }
            let control = self.children[index].get().unwrap();
            control.place(face, frame.version, frame.height)?;
            if frame.focused == Some(control.id.node) {
                target = control.hwnd;
            }
        }
        let current = GetFocus();
        if current != parent && !self.controls().any(|c| c.hwnd == current) {
            return Ok(());
        }
        #[cfg(feature = "range-text")]
        if let Some((field, revision, edit)) = frame.replacement {
            let control = self
                .controls()
                .find(|c| c.id == field)
                .ok_or(E_UNEXPECTED)?;
            if (current != parent && current != control.hwnd)
                || !control.replace_range(self, revision, &edit)?
            {
                return Ok(());
            }
            target = control.hwnd;
        }
        if current != target {
            let _ = SetFocus(Some(target));
        }
        Ok(())
    }
}

impl Control {
    unsafe fn place(&self, face: &Face, version: u64, height: i32) -> Result<()> {
        if self.id != face.field {
            return Err(E_UNEXPECTED.into());
        }
        self.revision.set(version);
        let colors = face.contrast();
        let recolor = self.line.contrast() != colors;
        self.line.set_contrast(colors);
        let area = face.area;
        let hwnd = self.hwnd;
        let r = RECT {
            left: area.x,
            top: area.y,
            right: area.x + area.w,
            bottom: area.y + area.h,
        };
        self.fit_text(1., GetDpiForWindow(hwnd), r)?;
        let clipped = self.line.set_vertical_clip(r, height);
        if self.area.replace(r) != r {
            SetWindowPos(
                hwnd,
                None,
                area.x,
                area.y,
                area.w,
                area.h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        if clipped || recolor {
            self.invalidate(WM_SIZE)?;
        }
        Ok(())
    }
}
