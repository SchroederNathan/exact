//! The entry owns SIGINT and SIGTERM for the rest of the process. Only a
//! live world with a store needs a close and confirmation of its final save.
use crate::{Command, Options, Start, Wake};
use exact_game_core::Game;
use signal_hook::{consts::SIGINT, consts::SIGTERM, flag, iterator::Signals};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A held run writes only at its end. Closing it early fails the run.
pub(crate) fn live<G: Game>(
    start: &Start<G>,
    command: &Command,
    wake: Option<&Wake>,
) -> Result<Option<(Sender<bool>, Guard)>, String> {
    let (Some(watch), Some(wake)) = (&start.watch, wake) else {
        return Ok(None);
    };
    if command.held || !start.keeps_saves() {
        return Ok(None);
    }
    let fix = if command.offscreen {
        "Give --seconds to wait for the save."
    } else {
        "Close the window to wait for the save."
    };
    watch.live(wake, fix).map(Some)
}

/// The world a signal closes now.
enum Slot {
    Idle,
    /// Its events, where its thread tells how it ended, and the fix.
    Live(Wake, Receiver<bool>, &'static str),
    /// A signal took it, and that signal's thread ends the process.
    Claimed,
}

pub(crate) struct Watched(Mutex<Slot>, Arc<AtomicBool>);

impl Watched {
    fn slot(&self) -> MutexGuard<'_, Slot> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Once claimed, the signal thread owns process termination.
    fn claim(&self) -> Slot {
        std::mem::replace(&mut *self.slot(), Slot::Claimed)
    }

    fn live(
        self: &Arc<Self>,
        wake: &Wake,
        fix: &'static str,
    ) -> Result<(Sender<bool>, Guard), String> {
        let mut slot = self.slot();
        if !matches!(*slot, Slot::Idle) {
            return Err("only one world at a time saves on a signal; fix: start the next world after the last one has ended".into());
        }
        let (end, last) = mpsc::channel();
        *slot = Slot::Live(wake.clone(), last, fix);
        Ok((end, Guard(Some(self.clone()))))
    }

    fn release(&self) -> bool {
        let mut slot = self.slot();
        // The handler arms the second signal before waking the reader.
        // Keep the result even if the reader has yet to claim it.
        if self.1.load(Ordering::SeqCst) || matches!(*slot, Slot::Claimed) {
            return false;
        }
        *slot = Slot::Idle;
        true
    }
}

/// Keep the outcome available through teardown. If a signal claimed the
/// world, only the signal thread can end the process with the right status.
pub(crate) struct Guard(Option<Arc<Watched>>);

impl Guard {
    pub(crate) fn settle(mut self) {
        if !self.0.take().unwrap().release() {
            loop {
                std::thread::park();
            }
        }
    }
}

/// A thread that failed to start releases its slot too.
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(watch) = &self.0 {
            watch.release();
        }
    }
}

/// Takes SIGTERM and SIGINT for the rest of the process. Before either is
/// taken, it makes the pipe and the thread that read them, so a refusal
/// changes nothing.
pub(crate) fn watch<G: Game>(
    mut options: Options<G>,
) -> Result<(Options<G>, Arc<AtomicBool>), String> {
    let refused = |e: std::io::Error| {
        format!("cannot watch SIGTERM and SIGINT: {e}; fix: raise the open-file limit, or start the game with exact_game_native::run, which does not save on a signal")
    };
    let mut signals = Signals::new(Vec::<i32>::new()).map_err(refused)?;
    let handle = signals.handle();
    let armed = Arc::new(AtomicBool::new(true));
    let watched = Arc::new(Watched(Mutex::new(Slot::Idle), armed.clone()));
    let reader = watched.clone();
    std::thread::Builder::new()
        .spawn(move || {
            for signal in signals.forever() {
                closed_by(signal, &reader);
            }
        })
        .map_err(refused)?;
    // Until both signals are taken, either ends the process by default.
    for signal in [SIGTERM, SIGINT] {
        // The default action must be registered before the flag that arms it.
        flag::register_conditional_default(signal, armed.clone()).map_err(refused)?;
        flag::register(signal, armed.clone()).map_err(refused)?;
        handle.add_signal(signal).map_err(refused)?;
    }
    armed.store(false, Ordering::SeqCst);
    options.start.watch = Some(watched);
    Ok((options, armed))
}

/// Preserve the signal for the parent process unless the save failed.
fn closed_by(signal: i32, watched: &Watched) {
    if let Slot::Live(wake, last, fix) = watched.claim() {
        wake.close();
        let name = signal_hook::low_level::signal_name(signal).unwrap_or("a signal");
        if let Err(error) = saved(&last, crate::window::QUIT_WAIT, name, fix) {
            // A closed standard error must not panic the signal thread.
            if !error.is_empty() {
                let _ = writeln!(std::io::stderr(), "{error}");
            }
            std::process::exit(1);
        }
    }
    drop(signal_hook::low_level::emulate_default_handler(signal));
    std::process::exit(1);
}

/// Waits no longer than `wait` after the signal `name` for the world's
/// thread to tell whether it wrote its store. A world that stopped has
/// printed why. A run whose world never told may report its own end in the
/// time left.
fn saved(last: &Receiver<bool>, wait: Duration, name: &str, fix: &str) -> Result<(), String> {
    let deadline = Instant::now() + wait;
    let what = match last.recv_timeout(wait) {
        Ok(saved) => return if saved { Ok(()) } else { Err(String::new()) },
        Err(RecvTimeoutError::Timeout) => format!("did not close within {wait:?} of"),
        Err(RecvTimeoutError::Disconnected) => {
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            "ended without telling how it closed after".into()
        }
    };
    let unconfirmed = "The last save is unconfirmed.";
    Err(format!("the world {what} {name}. {unconfirmed} {fix}"))
}

#[cfg(test)]
mod tests;
