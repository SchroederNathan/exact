//! Only the top-level window lends its input context to a canvas. Field children own theirs.
use super::*;
use crate::surfaces::composition::{changed, Target, Update};
use crate::surfaces::imm::{action, decode, Action};
use std::{cell::RefCell, sync::Arc};
use windows_sys::Win32::UI::Input::Ime::*;

const PLACE: u32 = WM_APP + 67;

pub(super) fn publish(
    handle: usize,
    targets: &Targets,
    next: Option<Target>,
) -> Result<(), String> {
    let mut slot = targets.canvas.lock().unwrap();
    if *slot != next {
        *slot = next;
        if unsafe { PostMessageW(handle as HWND, PLACE, 0, 0) } == 0 {
            return Err(error("PostMessageW(canvas caret)"));
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Ime(RefCell<Option<Target>>);

unsafe fn context(hwnd: HWND, run: impl FnOnce(HIMC)) {
    let im = ImmGetContext(hwnd);
    if !im.is_null() {
        run(im);
        ImmReleaseContext(hwnd, im);
    }
}

unsafe fn place(hwnd: HWND, [left, top, height]: [i32; 3]) {
    context(hwnd, |im| {
        let form = CANDIDATEFORM {
            dwIndex: 0,
            dwStyle: CFS_EXCLUDE,
            ptCurrentPos: POINT { x: left, y: top },
            rcArea: RECT {
                left,
                top,
                right: left.saturating_add(1),
                bottom: top.saturating_add(height),
            },
        };
        // Some input methods follow the composition point for their popup.
        let composition = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: form.ptCurrentPos,
            ..Default::default()
        };
        ImmSetCompositionWindow(im, &composition);
        ImmSetCandidateWindow(im, &form);
    });
}

pub(super) unsafe fn detach(hwnd: HWND) {
    ImmAssociateContextEx(hwnd, null_mut(), 0);
}

impl Ime {
    pub(super) unsafe fn attach(&self, hwnd: HWND, next: Option<Target>) {
        let old = self.0.take();
        let changed = changed(old.as_ref(), next.as_ref());
        if changed && old.is_some() {
            // Cancellation can send another composition message synchronously.
            context(hwnd, |im| {
                ImmNotifyIME(im, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
            });
        }
        let area = next.as_ref().map(|t| t.area);
        self.0.replace(next);
        if changed {
            if area.is_some() {
                ImmAssociateContextEx(hwnd, null_mut(), IACE_DEFAULT);
            } else {
                detach(hwnd);
            }
        }
        if let Some(area) = area {
            place(hwnd, area);
        }
    }

    unsafe fn message(
        &self,
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        read: impl FnOnce(HIMC, u32) -> Update,
        send: impl FnOnce(Arc<()>, Update),
    ) -> Option<LRESULT> {
        let action = action(msg, w, l)?;
        let Some(target) = self.0.borrow().clone() else {
            // CPS_CANCEL can deliver a result after we retired its destination.
            return matches!(msg, WM_IME_COMPOSITION | WM_IME_CHAR).then_some(0);
        };
        match action {
            Action::Detach => {
                self.attach(hwnd, None);
                return None;
            }
            Action::Context(flags) => return Some(DefWindowProcW(hwnd, msg, w, flags)),
            Action::Start => place(hwnd, target.area),
            Action::End => send(
                target.focus,
                Update {
                    end: true,
                    ..Default::default()
                },
            ),
            Action::Compose => {
                context(hwnd, |im| send(target.focus, read(im, l as u32)));
            }
            Action::Consume => (),
        }
        Some(0)
    }
}

impl Port {
    pub(super) unsafe fn composition(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if msg == PLACE {
            let next = self.targets.canvas.lock().unwrap().clone();
            self.ime
                .attach(self.hwnd, next.filter(|_| GetFocus() == self.hwnd));
            return Some(0);
        }
        self.ime.message(
            self.hwnd,
            msg,
            w,
            l,
            |im, flags| read(im, flags),
            |focus, update| {
                let mut message = self.targets.capture(Input::Tick);
                message.composition = Some(Box::new((focus, update)));
                if let Err(TrySendError::Full(_)) = self.tx.try_send(message) {
                    PostQuitMessage(2);
                }
            },
        )
    }
}

unsafe fn read(im: HIMC, flags: u32) -> Update {
    decode(flags, |kind, data| {
        let ptr = if data.is_empty() {
            null_mut()
        } else {
            data.as_mut_ptr().cast()
        };
        ImmGetCompositionStringW(im, kind, ptr, data.len() as u32)
    })
}

#[cfg(test)]
#[path = "../../tests/desktop/isolated.rs"]
mod isolated;

#[cfg(test)]
pub(crate) fn replay(target: Target) -> Vec<(Arc<()>, Update)> {
    #[derive(Default)]
    struct Probe {
        ime: Ime,
        heard: RefCell<Vec<(Arc<()>, Update)>>,
    }

    unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let probe = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Probe;
        if let Some(probe) = probe.as_ref() {
            // Replay a conversion without installing a language pack or training an IME.
            let replay = |_: HIMC, flags: u32| Update {
                draft: (flags == GCS_COMPSTR).then(|| "に".into()),
                result: (flags == GCS_RESULTSTR).then(|| "日本".into()),
                ..Default::default()
            };
            if let Some(r) = probe.ime.message(hwnd, msg, w, l, replay, |focus, update| {
                probe.heard.borrow_mut().push((focus, update))
            }) {
                return r;
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }

    let _desktop = isolated::enter().unwrap();
    let probe = Probe::default();
    // The probe outlives the window and only this thread handles its messages.
    unsafe {
        with_window(Some(procedure), |hwnd| {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &probe as *const Probe as isize);
            probe.ime.attach(hwnd, Some(target));
            let mut form = CANDIDATEFORM::default();
            let mut composition = COMPOSITIONFORM::default();
            context(hwnd, |im| {
                ImmGetCandidateWindow(im, 0, &mut form);
                ImmGetCompositionWindow(im, &mut composition);
            });
            assert_eq!(
                [form.rcArea.left, form.rcArea.top, form.rcArea.bottom],
                [24, 36, 51]
            );
            assert_eq!(
                [composition.ptCurrentPos.x, composition.ptCurrentPos.y],
                [24, 36]
            );
            SendMessageW(hwnd, WM_IME_STARTCOMPOSITION, 0, 0);
            for flags in [GCS_COMPSTR, GCS_RESULTSTR] {
                SendMessageW(hwnd, WM_IME_COMPOSITION, 0, flags as isize);
            }
            SendMessageW(hwnd, WM_IME_ENDCOMPOSITION, 0, 0);
            probe.ime.attach(hwnd, None);
            assert!(ImmGetContext(hwnd).is_null());
            for msg in [WM_IME_CHAR, WM_IME_COMPOSITION] {
                assert_eq!(
                    probe.ime.message(
                        hwnd,
                        msg,
                        0,
                        0,
                        |_, _| unreachable!(),
                        |_, _| unreachable!()
                    ),
                    Some(0)
                );
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            Ok(())
        })
        .unwrap();
    }
    probe.heard.into_inner()
}
