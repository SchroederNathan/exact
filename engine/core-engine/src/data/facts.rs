//! What the host tells a session about its place, its clock and its window.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Refresh regional settings without moving the session's time origin.
    /// Elapsed time alone must not publish a turn on activation.
    #[cfg(any(exact_wall_clock, feature = "development"))]
    pub fn refresh_place(&mut self) -> Result<bool, &'static str> {
        let Some(sample) = self.timing.wall_clock else {
            return Ok(false);
        };
        self.try_update_host_facts(|facts| {
            let (_, offset) = sample(facts)?;
            facts.utc_offset = offset;
            Ok(())
        })
    }

    /// Pair the wall sample with the session's elapsed reading without advancing
    /// the session clock or spending its armed deadline. Return whether the view changed.
    #[cfg(any(exact_wall_clock, feature = "development"))]
    pub fn refresh_wall_clock(&mut self) -> Result<bool, &'static str> {
        let Some(session) = &self.session else {
            return Ok(false);
        };
        let now = session.now();
        #[cfg(not(exact_core_no_std))]
        let now = self.read_live_now().unwrap_or(now);
        self.sample_wall_clock(now)
    }

    #[cfg(any(exact_wall_clock, feature = "development"))]
    pub(crate) fn sample_wall_clock(&mut self, elapsed: f64) -> Result<bool, &'static str> {
        let Some(sample) = self.timing.wall_clock else {
            return Ok(false);
        };
        self.try_update_host_facts(|facts| {
            let (epoch, offset) = sample(facts)?;
            facts.epoch_at_zero = epoch - elapsed;
            facts.utc_offset = offset;
            Ok(())
        })
    }

    /// Publish a change to the place, host resources or live time elements in one turn.
    pub fn update_host_facts(&mut self, update: impl FnOnce(&mut HostFacts)) -> Verdict {
        match self.try_update_host_facts(|facts| {
            update(facts);
            Ok(())
        }) {
            Ok(_) => Verdict::Accepted,
            Err(_) => Verdict::CommitRefused,
        }
    }

    /// The facts that the host last told.
    pub fn host_facts(&self) -> Option<&HostFacts> {
        let told = self.host.facts.as_deref();
        told.or_else(|| self.session.as_ref().and_then(|s| s.host_facts()))
    }

    /// Retain accepted samples even when the session needs no refresh.
    /// The result tells the host whether to wake the session.
    pub fn try_update_host_facts(
        &mut self,
        update: impl FnOnce(&mut HostFacts) -> Result<(), &'static str>,
    ) -> Result<bool, &'static str> {
        let mut next = self.host_facts().cloned().unwrap_or_default();
        update(&mut next)?;
        let mut changed = false;
        if let Some(session) = self.session.as_mut() {
            changed = session
                .update_host_facts(next.clone())
                .map_err(|_| "host facts refused; check the observing resources")?;
            if changed {
                self.publish_turn(false);
            }
        }
        self.host.facts = Some(Box::new(next));
        Ok(changed)
    }

    /// The counter that `exactFrames()` reads, for the host to add to. It outlives the session, so
    /// a new plan keeps the counts.
    #[cfg(any(not(exact_core_product), exact_frame_counts))]
    pub fn frame_counts(&mut self) -> Option<exact_core_plan::host_facts::FrameCounts> {
        if !DATA || !exact_core_plan::host_facts::reads_frames(&self.plan) {
            return None;
        }
        self.try_update_host_facts(|facts| {
            facts.frames.open();
            Ok(())
        })
        .ok()?;
        self.host.facts.as_ref().map(|facts| facts.frames.clone())
    }

    /// A window keeps the same counter when it mounts another session.
    #[cfg(any(not(exact_core_product), exact_frame_counts))]
    pub fn attach_frame_counts(
        &mut self,
        counts: exact_core_plan::host_facts::FrameCounts,
    ) -> Result<(), &'static str> {
        self.try_update_host_facts(|facts| {
            facts.frames = counts;
            Ok(())
        })
        .map(drop)
    }

    /// Give the app the current counts. The result tells the host whether to drain the session.
    #[cfg(any(not(exact_core_product), exact_frame_counts))]
    pub fn refresh_frame_counts(&mut self) -> Result<bool, ActionError> {
        let Some(session) = self.session.as_mut() else {
            return Ok(false);
        };
        let changed = session.refresh_frame_counts()?;
        if changed {
            self.publish_turn(false);
        }
        Ok(changed)
    }

    fn window_sample(&self) -> Option<Page> {
        self.host.facts.as_ref().and_then(|f| f.window_page)
    }

    pub(crate) fn window_page(&self) -> Page {
        self.window_sample().unwrap_or_default()
    }

    /// Whether an authored test has hidden the page.
    #[cfg(exact_engine_development)]
    pub fn page_hidden(&self) -> bool {
        self.window_page().hidden
    }

    /// Focus alone cannot make a hidden window visible.
    pub fn set_window_focus(&mut self, focused: bool) -> Verdict {
        self.set_window_visibility(focused, self.window_page().hidden)
            .map_or(Verdict::CommitRefused, |_| Verdict::Accepted)
    }

    /// A kept window can report several restores in one sample after a retry.
    pub fn set_window_page(
        &mut self,
        focused: bool,
        hidden: bool,
        kept: bool,
        restores: u16,
    ) -> Verdict {
        self.keep_window(focused, hidden, kept, restores)
            .map_or(Verdict::CommitRefused, |_| Verdict::Accepted)
    }

    /// As [`Self::set_window_page`], and whether a subscription changed.
    pub fn keep_window(
        &mut self,
        focused: bool,
        hidden: bool,
        kept: bool,
        restores: u16,
    ) -> Result<bool, ActionError> {
        let hidden = hidden || kept;
        self.publish_window_page(Page {
            has_focus: focused && !hidden,
            hidden,
            persisted: kept,
            restores,
            ..self.window_page()
        })
    }

    /// Backgrounding leaves the window's restoration history intact.
    /// Only a changed subscription needs a host drain.
    pub fn set_window_visibility(
        &mut self,
        focused: bool,
        hidden: bool,
    ) -> Result<bool, ActionError> {
        self.publish_window_page(Page {
            has_focus: focused && !hidden,
            hidden,
            ..self.window_page()
        })
    }

    fn publish_window_page(&mut self, page: Page) -> Result<bool, ActionError> {
        #[cfg(exact_live_reads)]
        let woke = match self.session.as_mut() {
            Some(session) => session.show_feeds(page.hidden, page.has_focus),
            None => page.hidden && self.plan.has_live_sources(),
        };
        #[cfg(not(exact_live_reads))]
        let woke = false;
        let previous = self.window_sample();
        let current = previous.unwrap_or_default();
        if !DATA || current == page {
            return Ok(woke);
        }
        let changed = if let Some(session) = self.session.as_mut() {
            let changed = session.set_window_page(page)?;
            if changed {
                self.publish_turn(false);
            }
            changed
        } else {
            self.plan.resources.iter().any(|row| {
                exact_core_plan::host_facts::reads_window(&self.plan, row, Some((current, page)))
            })
        };
        // A focus-only reader still needs to reject focus between stop and start.
        let counting = self
            .host
            .facts
            .as_deref()
            .is_some_and(HostFacts::samples_frames_on_visibility);
        if changed
            || woke
            || previous.is_some()
            || exact_core_plan::host_facts::foreground_events(&self.plan)
            || counting
        {
            self.host
                .facts
                .get_or_insert_with(Default::default)
                .window_page = Some(page);
        }
        Ok(changed || woke)
    }
}
