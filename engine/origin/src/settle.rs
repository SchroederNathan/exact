//! What a host needs when its own calls run the turns of the inner engine.
use super::*;

impl Collecting {
    /// Adopt shared settings and kept replies on a window wake.
    #[cfg(not(exact_core_product))]
    pub fn take_shared_settings(&mut self) {
        self.turn(CoreEngine::sync_auth_fence);
    }

    /// Posting and polling can adopt a saved reply and run its handler.
    pub(super) fn kept_turn<T>(&mut self, input: impl FnOnce(&mut CoreEngine) -> T) -> T {
        if exact_plan::collection::KEPT_MUTATIONS {
            self.turn(input)
        } else {
            input(&mut self.engine)
        }
    }

    /// Whether a write is refused because no window of the collection has been published. Start a
    /// subscription whose first sample can write only after that.
    pub fn collection_opening(&self) -> bool {
        self.state().is_some_and(|state| state.opening())
    }

    /// Sample this window when the partition finishes opening. The scene can change
    /// while the collection writer is preparing its first answer.
    #[cfg(exact_page)]
    pub fn set_initial_page(&mut self, page: fn(u64) -> (bool, bool)) {
        if let Some(pending) = &mut self.pending {
            pending.page = Some(page);
        }
    }

    /// Read the display of the window that owns this mount, including after a login change.
    #[cfg(exact_account_display)]
    pub fn set_initial_display(&mut self, display: fn(u64) -> u32) {
        if let Some(pending) = &mut self.pending {
            pending.display = Some(display);
        }
    }

    #[cfg(exact_account_display)]
    pub(super) fn sample_display(&mut self, bits: u32) -> Result<(), Refusal> {
        let prior = self.engine.viewport_sample().preferences;
        let mask = WindowInsets::DISPLAY;
        match self
            .engine
            .resize_preferences((prior & !mask) | (bits & mask))
        {
            Verdict::Idle | Verdict::Accepted => Ok(()),
            _ => Err(Refusal {
                reason: exact_location::Reason::Table,
                detail: "window display refused".into(),
                fix: "sample the display before opening the collection",
            }),
        }
    }

    /// The inner engine. The host calls [`Collecting::settle`] before another action runs.
    pub fn engine_mut(&mut self) -> &mut CoreEngine {
        &mut self.engine
    }

    /// Admit or discard what the turns from `before` on wrote, follow the height of the
    /// viewport, and publish what the collection owes the screen.
    pub fn settle(&mut self, before: u64) {
        self.after_turns(before);
        let height = self.engine.viewport_height();
        if height != self.viewport.height {
            self.viewport.height = height;
            if let Some(hook) = &self.hook {
                let mut hook = hook.borrow_mut();
                let due = hook.state.set_viewport(height as f64);
                hook.due |= due;
            }
        }
        self.publish_owed();
    }
}
