//! Imperative resource waking (`refresh`) from compiled app code on any thread
//! (LLP 1279 step 5c).

use crate::runtime;

/// Thread-safe handle that can wake Contract resources owned by this library from any thread.
#[derive(Clone)]
pub struct Refresher(runtime::RefreshHandle);

impl Refresher {
    /// Wakes one Contract resource whose source is `source` (if owned by this library).
    pub fn refresh(&self, source: &str) {
        self.0.push_names(std::iter::once(source));
    }

    /// Wakes the named Contract resources owned by this library.
    pub fn refresh_many(&self, sources: &[&str]) {
        self.0.push_names(sources.iter().copied());
    }

    /// Wakes every Contract resource owned by this library.
    pub fn refresh_all(&self) {
        self.0.push_all();
    }
}

/// Returns a thread-safe [`Refresher`] handle for the current library opening.
pub fn refresher() -> Refresher {
    runtime::current(|rt| Refresher(rt.refresher()))
}

/// Wakes one Contract resource whose source is `source` (if owned by this library).
pub fn refresh(source: &str) {
    runtime::current(|rt| rt.refresher().push_names(std::iter::once(source)));
}

/// Wakes the named Contract resources owned by this library.
pub fn refresh_many(sources: &[&str]) {
    runtime::current(|rt| rt.refresher().push_names(sources.iter().copied()));
}

/// Wakes every Contract resource owned by this library.
pub fn refresh_all() {
    runtime::current(|rt| rt.refresher().push_all());
}
