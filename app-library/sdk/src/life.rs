//! App lifecycle stream (foreground, background, memory warning, expiring background tasks)
//! and OS background finish tasks (`UIApplication.beginBackgroundTask` on iOS,
//! `ProcessInfo.beginActivity` on macOS) (LLP 1279 step 5).

use crate::{abi, runtime, Error};
use std::cell::Cell;
use std::future::poll_fn;
use std::time::Duration;

/// Whether the app is currently foregrounded or backgrounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Foreground,
    Background,
}

/// Lifecycle notification delivered by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The app returned to the foreground.
    Foreground,
    /// The app moved to the background.
    Background,
    /// The system asked the app to free memory.
    MemoryWarning,
    /// The system is about to end the background task with this handle id.
    TaskExpiring(u64),
}

impl Event {
    pub(crate) fn from_wire(kind: u8, task_id: u64) -> Option<Self> {
        match kind {
            abi::life_kind::FOREGROUND => Some(Self::Foreground),
            abi::life_kind::BACKGROUND => Some(Self::Background),
            abi::life_kind::MEMORY_WARNING => Some(Self::MemoryWarning),
            abi::life_kind::TASK_EXPIRING => Some(Self::TaskExpiring(task_id)),
            _ => None,
        }
    }
}

/// Current lifecycle state of the app.
pub fn state() -> State {
    runtime::current(|rt| rt.life_state())
}

/// Broadcast stream of lifecycle events for this open library. Each subscriber receives every
/// event delivered after subscription until dropped.
pub struct LifeStream {
    sub_id: u64,
}

/// Subscribes to the app's lifecycle events (background, foreground, memory warning, task expiring).
pub fn life() -> LifeStream {
    let sub_id = runtime::current(|rt| rt.subscribe_life());
    LifeStream { sub_id }
}

impl LifeStream {
    /// Awaits the next lifecycle event.
    pub async fn next(&mut self) -> Option<Event> {
        let sub_id = self.sub_id;
        poll_fn(|cx| runtime::current(|rt| rt.poll_life(sub_id, cx))).await
    }
}

impl Drop for LifeStream {
    fn drop(&mut self) {
        let sub_id = self.sub_id;
        runtime::try_current(|rt| rt.unsubscribe_life(sub_id));
    }
}

/// Active OS background finish task begun with [`begin_background_task`].
/// Dropping the handle automatically ends the task with the OS.
#[derive(Debug)]
pub struct BackgroundTask {
    id: u64,
    remaining_ms: Option<u64>,
    ended: Cell<bool>,
}

impl BackgroundTask {
    /// Host task identifier (matches `Event::TaskExpiring(id)` if the OS warns before expiry).
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Remaining background time reported by the OS when bounded (for example iOS's ~30 s window),
    /// or `None` when the OS does not impose a fixed countdown (macOS `ProcessInfo.beginActivity`).
    pub fn remaining(&self) -> Option<Duration> {
        self.remaining_ms.map(Duration::from_millis)
    }

    /// Explicitly finishes the background task early.
    pub fn end(self) {
        self.finish_once();
    }

    fn finish_once(&self) {
        if !self.ended.replace(true) {
            let id = self.id;
            runtime::try_current(|rt| rt.end_life_task(id));
        }
    }
}

impl Drop for BackgroundTask {
    fn drop(&mut self) {
        self.finish_once();
    }
}

/// Asks the OS for extra execution time after backgrounding (`UIApplication.beginBackgroundTask`
/// on iOS, `ProcessInfo.beginActivity` on macOS).
///
/// Android 12+ and Web have no silent equivalent and return `Err(E_UNSUPPORTED)` with guidance.
pub async fn begin_background_task(name: impl Into<String>) -> Result<BackgroundTask, Error> {
    let name = name.into();
    let (id, remaining_ms) = runtime::current(|rt| rt.begin_life_task(name)).await?;
    Ok(BackgroundTask {
        id,
        remaining_ms,
        ended: Cell::new(false),
    })
}
