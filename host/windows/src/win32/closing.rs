//! Only the window thread knows if the draft is still the one the app saw.
use super::{error, Display, Input, Port, PostMessageW, HWND, WM_APP, WM_CLOSE};
use std::{cell::Cell, sync::mpsc};

const DECIDED: u32 = WM_APP + 9;

type Decision = (u64, mpsc::Sender<bool>);
pub(super) type Decisions = mpsc::Sender<Decision>;

pub(super) struct Guard {
    waiting: Cell<bool>,
    pub(super) revision: Cell<u64>,
    decisions: mpsc::Receiver<Decision>,
}

pub(super) fn pair(enabled: bool) -> (Option<Guard>, Option<Decisions>) {
    if !enabled {
        return (None, None);
    }
    let (tx, decisions) = mpsc::channel();
    (
        Some(Guard {
            waiting: Cell::new(false),
            revision: Cell::new(0),
            decisions,
        }),
        Some(tx),
    )
}

unsafe fn ready(port: &Port) -> bool {
    #[cfg(feature = "text-export")]
    if port.targets.copies.lock().unwrap().saving() {
        return false;
    }
    #[cfg(feature = "fields")]
    if let Some(field) = port.child.get() {
        return field.finish_input(port).is_ok() && field.store().edit_target().is_some();
    }
    true
}

pub(super) unsafe fn handle(port: &Port, message: u32) -> bool {
    let Some(guard) = &port.guard else {
        return false;
    };
    match message {
        WM_CLOSE => {
            if !guard.waiting.replace(true)
                && (!ready(port)
                    || port
                        .tx
                        .try_send(port.targets.capture(Input::Close))
                        .is_err())
            {
                guard.waiting.set(false);
            }
        }
        DECIDED => {
            if let Ok((revision, reply)) = guard.decisions.try_recv() {
                let exit = ready(port) && revision == guard.revision.get();
                let _ = reply.send(exit);
                if exit {
                    super::PostQuitMessage(0);
                    return true;
                }
            }
            guard.waiting.set(false);
        }
        _ => return false,
    }
    true
}

pub(super) fn notify(handle: usize) -> Result<(), String> {
    if unsafe { PostMessageW(handle as HWND, DECIDED, 0, 0) } == 0 {
        return Err(error("posting the close decision"));
    }
    Ok(())
}

pub(super) fn commit<C: crate::Sources>(
    handle: usize,
    decisions: &Decisions,
    display: &Display<C>,
) -> Result<bool, String> {
    #[cfg(feature = "fields")]
    let revision = display
        .view
        .entry
        .as_ref()
        .map_or(0, |entry| entry.accepted);
    #[cfg(not(feature = "fields"))]
    let revision = 0;
    let (tx, answer) = mpsc::channel();
    if decisions.send((revision, tx)).is_err() {
        return Ok(true);
    }
    notify(handle)?;
    // Dropping the port releases the worker even during forced shutdown.
    Ok(answer.recv().unwrap_or(true))
}
