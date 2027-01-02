//! What the window comes back with when the app opens again.
use super::*;
use crate::returns::Record;

/// Whether what the window shows belongs to its record.
#[derive(PartialEq)]
pub(in crate::desktop) enum Keeps {
    Page,
    /// The account of the app is still opening, or its keys are locked.
    #[cfg(feature = "account")]
    Later,
    /// Nobody is signed in.
    #[cfg(feature = "account")]
    Nothing,
}

/// Before a frame: show what the last launch left, once, and then save each new page.
pub(super) fn follow(host: &mut impl Backend, record: &mut Record) -> Result<(), String> {
    match host.keeps() {
        Keeps::Page => {
            if let Some(found) = record.take() {
                host.reopen(&found)?;
            }
            let surface = host.surface();
            let revision = surface.view.snapshot.header.revision;
            record.follow(revision, || surface.engine.export_nav_snapshot());
        }
        #[cfg(feature = "account")]
        Keeps::Later => {}
        #[cfg(feature = "account")]
        Keeps::Nothing => {
            record.take();
            record.save(0, None);
        }
    }
    Ok(())
}

/// A change that no frame showed is still to be saved.
pub(super) fn end(host: &impl Backend, record: &mut Record) {
    if host.keeps() == Keeps::Page {
        let surface = host.surface();
        let revision = surface.view.snapshot.header.revision;
        record.save(revision, surface.engine.export_nav_snapshot());
    }
}
