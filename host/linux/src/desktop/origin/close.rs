//! How a window ends with its collection.
use super::*;
use exact_origin_start::CloseProgress;

pub(in crate::desktop) fn drain<
    E: Collection,
    D: exact_origin_start::Door<E::Capability> + exact_origin_start::AsyncClose,
>(
    mut closing: exact_origin_start::Closing<E, D>,
    events: &Receiver<Action>,
) -> Result<(), String> {
    let deadline = Instant::now() + LIMIT;
    loop {
        closing = match closing.pump() {
            CloseProgress::Closing(next) => next,
            CloseProgress::Closed(outcome) => {
                return closed(
                    outcome.unsaved,
                    outcome.unconfirmed,
                    outcome.store_close.is_some(),
                );
            }
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || events.recv_timeout(remaining).is_err() {
            return Err("Closing timed out. Reopen the app and check your changes.".into());
        }
    }
}

/// What the user reads of a collection that closed.
pub(super) fn closed(unsaved: usize, unconfirmed: usize, failed: bool) -> Result<(), String> {
    if unsaved > 0 || unconfirmed > 0 {
        Err(format!("Some edits may be missing ({unsaved} unsaved, {unconfirmed} unconfirmed). Reopen the app and check your changes."))
    } else if failed {
        Err("Could not close the collection. Reopen the app to recover it.".into())
    } else {
        Ok(())
    }
}
