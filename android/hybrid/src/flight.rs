//! Explicit one-in-flight publication loan for `android/hybrid` (`LLP 1247.000` D1–D2).
//!
//! Tracks at most one unacknowledged delta in flight to Kotlin with a strictly increasing
//! per-publication `flight_seq` so consecutive theme-only refreshes and engine revisions can
//! never alias settlement identity.

use crate::Session;
use exact_engine_api::{Acknowledgement, Engine, Verdict};

/// Publication lifecycle held by [`Session`] (`P12`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlightState {
    #[default]
    Idle,
    InFlight {
        flight_seq: u64,
        session: u64,
        revision: u64,
        generation: u32,
        whole: bool,
        theme_only: bool,
    },
}

impl FlightState {
    #[inline]
    pub fn is_in_flight(self) -> bool {
        !matches!(self, Self::Idle)
    }

    fn matching(self, seq: u64, rev: u64, gen: u32) -> Option<(Acknowledgement, bool)> {
        let Self::InFlight {
            flight_seq,
            session,
            revision,
            generation,
            theme_only,
            ..
        } = self
        else {
            return None;
        };
        ((flight_seq, revision, generation) == (seq, rev, gen))
            .then(|| (Acknowledgement::new(session, rev, gen), theme_only))
    }

    #[inline]
    pub fn seq(self) -> u64 {
        match self {
            Self::Idle => 0,
            Self::InFlight { flight_seq, .. } => flight_seq,
        }
    }
}

impl Session {
    /// Current publication flight state (`LLP 1247.000` D1).
    #[inline]
    pub fn flight_state(&self) -> FlightState {
        self.flight
    }

    /// Monotonic publication sequence of the currently in-flight delta (`0` when `Idle`).
    #[inline]
    pub fn in_flight_seq(&self) -> u64 {
        self.flight.seq()
    }

    /// Include image work awaiting projection as well as live flights and queued refreshes.
    #[inline]
    pub fn has_pending_revision(&self) -> bool {
        #[cfg(all(
            exact_android_canvas,
            exact_canvas_images,
            any(not(exact_core_product), exact_canvas_image_errors)
        ))]
        if self.engine.image_scene_pending() {
            return true;
        }
        #[cfg(all(exact_native, exact_dialogs))]
        let dialog_pending =
            self.dialogs.pending_tail_sync || !self.dialogs.deferred_invokers.is_empty();
        #[cfg(not(all(exact_native, exact_dialogs)))]
        let dialog_pending = false;
        self.flight.is_in_flight()
            || self.pending_theme_refresh
            || self.need_whole_delta
            || dialog_pending
    }

    /// Invalidate incremental wire-encoder caches so the next delta must start clean (`LLP 1247.000` D2).
    pub(crate) fn invalidate_encoder_caches(&mut self) {
        self.sent_nodes.clear();
        self.sent_children.clear();
        self.sent_inert.clear();
        self.sent_entry_nodes.clear();
        self.cover_roots.clear();
        self.prev_quiet.clear();
        self.gesture_nodes.clear();
        self.prev_gesture_styles.clear();
        #[cfg(all(feature = "tier2-text", exact_tier2_text))]
        {
            self.tier2_delta = crate::tier2_text::Tier2DeltaState::default();
        }
        #[cfg(all(exact_native, exact_video))]
        self.live_videos.clear();
        #[cfg(exact_vectors)]
        self.live_vectors.clear();
        #[cfg(all(exact_native, exact_transforms))]
        self.live_transforms.clear();
        #[cfg(all(exact_native, exact_dialogs))]
        self.dialogs.clear_cache();
        #[cfg(all(exact_native, exact_scene_admission))]
        self.sent_scopes.clear();
        #[cfg(exact_dynamic_colours)]
        self.dynamic_colours.clear_accent_text();
        #[cfg(all(exact_native, exact_native_views))]
        {
            self.live_native_views.clear();
            self.live_native_view_flags.clear();
        }
    }

    /// Acknowledge the currently in-flight delta once Kotlin has applied it on the UI thread (`LLP 1247.000` D1).
    pub fn acknowledge_delta(&mut self, flight_seq: u64, revision: u64, generation: u32) -> bool {
        let Some((ack, theme_only)) = self.flight.matching(flight_seq, revision, generation) else {
            return false;
        };
        #[cfg(all(exact_native, exact_dialogs))]
        let mut dialog_commands = Vec::new();
        if !theme_only {
            #[cfg(all(exact_native, exact_dialogs))]
            if self.dialogs.dialog_commands_enabled {
                match exact_engine_api::DialogCommands::acknowledge_dialogs(&mut self.engine, ack) {
                    Ok(cmds) => dialog_commands = cmds,
                    Err(_) => return false,
                }
            } else if self.engine.acknowledge(ack) != Verdict::Accepted {
                return false;
            }
            #[cfg(not(all(exact_native, exact_dialogs)))]
            if self.engine.acknowledge(ack) != Verdict::Accepted {
                return false;
            }
        }
        self.flight = FlightState::Idle;
        self.need_whole_delta = false;
        #[cfg(all(exact_native, exact_dialogs))]
        if !theme_only {
            if !dialog_commands.is_empty() {
                let _ = self.apply_dialog_commands(&dialog_commands);
            }
            // An imperative close only suppresses invokers from its own turn.
            self.flush_deferred_invokers(self.dialogs.last_now_ms);
        }
        true
    }

    /// Refuse the currently in-flight delta after a UI decode/apply failure, invalidating
    /// incremental encoder caches and requesting a whole snapshot from `CoreEngine` (`LLP 1247.000` D2).
    pub fn refuse_delta(&mut self, flight_seq: u64, revision: u64, generation: u32) -> bool {
        let Some((ack, theme_only)) = self.flight.matching(flight_seq, revision, generation) else {
            return false;
        };
        let skip_reset = self.seed_skip_encoder_reset_on_refuse;
        if !skip_reset {
            self.invalidate_encoder_caches();
        }
        if !theme_only {
            if self.engine.refuse(ack) != Verdict::Accepted {
                return false;
            }
            self.need_whole_delta = !skip_reset;
        } else {
            self.pending_theme_refresh = true;
        }
        self.flight = FlightState::Idle;
        true
    }

    /// Acknowledge whatever publication is currently in flight (test convenience helper).
    pub fn acknowledge_in_flight(&mut self) -> bool {
        let h = self.snapshot.header;
        self.acknowledge_delta(self.flight.seq(), h.revision, h.generation)
    }

    /// Take the next pending scene revision, apply it to Rust's snapshot, and encode the
    /// incremental binary delta for Android's HWUI canvas renderer.
    ///
    /// At most one publication stays in flight at a time (`LLP 1247.000` D1); intermediate engine
    /// mutations coalesce inside `CoreEngine` until Kotlin calls [`Session::acknowledge_delta`] or
    /// [`Session::refuse_delta`].
    pub fn take_delta(&mut self) -> Option<&[u8]> {
        if self.flight.is_in_flight() {
            return None;
        }
        let rev = {
            let mut chosen = None;
            for _attempt in 0..2 {
                match self.engine.take_revision() {
                    Ok(Some(rev)) => {
                        let h = rev.header;
                        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
                        #[cfg(not(exact_dynamic_colours))]
                        {
                            #[cfg(not(exact_no_scene_colours))]
                            let has_colour_roles = !rev.colour_roles.is_empty();
                            #[cfg(exact_no_scene_colours)]
                            let has_colour_roles = false;
                            #[cfg(exact_canvas_images)]
                            let has_symbol_ink = rev.imagery.iter().any(|s| s.symbol_ink != 0);
                            #[cfg(not(exact_canvas_images))]
                            let has_symbol_ink = false;
                            if has_colour_roles || has_symbol_ink {
                                self.error =
                                    "scene emitted colour roles without --cfg exact_dynamic_colours"
                                        .into();
                                let _ = self.engine.refuse(ack);
                                return None;
                            }
                        }
                        if let Err(err) = self.snapshot.apply(&rev) {
                            self.error = err;
                            let _ = self.engine.refuse(ack);
                            self.invalidate_encoder_caches();
                            self.need_whole_delta = true;
                            continue;
                        }
                        #[cfg(any(exact_back_fence, not(target_os = "android")))]
                        if !self.snapshot.entries().is_empty() {
                            self.snapshot_back_top = self.engine.back_top_visit();
                            self.snapshot_back_popped = self.engine.back_popped_visits();
                            self.snapshot_col_rects = self.column_rects();
                            #[cfg(not(exact_native))]
                            {
                                self.snapshot_selected_orders = self.engine.selected_tab_orders();
                            }
                            #[cfg(exact_native)]
                            {
                                self.snapshot_back_guarded = self.engine.back_top_is_guarded();
                            }
                        } else {
                            self.snapshot_back_top = None;
                            self.snapshot_back_popped.clear();
                            self.snapshot_col_rects.clear();
                            #[cfg(not(exact_native))]
                            {
                                self.snapshot_selected_orders = None;
                            }
                            #[cfg(exact_native)]
                            {
                                self.snapshot_back_guarded = false;
                            }
                        }
                        #[cfg(all(exact_native, exact_hrefs))]
                        {
                            self.snapshot_auth_epoch = self.engine.seen_auth_epoch();
                        }
                        chosen = Some(rev);
                        break;
                    }
                    Ok(None) => break,
                    Err(err) => {
                        self.error = err;
                        return None;
                    }
                }
            }
            chosen
        };
        let h = self.snapshot.header;
        let ack = Acknowledgement::new(h.session, h.revision, h.generation);
        let theme_only = rev.is_none();
        let force_whole = self.pending_theme_refresh || self.need_whole_delta;
        #[cfg(exact_android_reveals)]
        let reveals = self.reveals(rev.as_ref().map(|_| ack));
        let whole = if let Some(rev) = rev {
            let renewed = self.engine_mut().take_renewed_views();
            #[cfg(all(exact_native, exact_dialogs))]
            {
                let (_retired, changed) = self.dialogs.reconcile(&self.snapshot);
                if changed {
                    self.sync_presented_dialogs_to_engine();
                }
                if !self.dialogs.dialog_commands_enabled
                    && !self.dialogs.deferred_invokers.is_empty()
                {
                    self.flush_deferred_invokers(self.dialogs.last_now_ms);
                }
            }
            self.encode_delta(&rev, &renewed, force_whole);
            rev.header.whole != 0 || force_whole
        } else if self.roots.is_empty() {
            return None;
        } else if force_whole {
            self.encode_whole_from_snapshot(h.revision, h.generation);
            true
        } else {
            let pending = false;
            #[cfg(exact_android_reveals)]
            let pending = pending || !reveals.is_empty();
            #[cfg(all(exact_native, exact_dialogs))]
            let pending = {
                if !self.dialogs.deferred_invokers.is_empty() {
                    self.flush_deferred_invokers(self.dialogs.last_now_ms);
                }
                pending || self.dialogs.pending_tail_sync
            };
            if !pending {
                return None;
            }
            self.encode_tail_only(h.revision, h.generation);
            false
        };
        self.pending_theme_refresh = false;
        #[cfg(exact_android_reveals)]
        if !reveals.is_empty() {
            self.delta_buf.extend_from_slice(b"RVL1");
            self.delta_buf
                .extend_from_slice(&(reveals.len() as u32).to_le_bytes());
            for word in reveals.into_iter().flatten() {
                self.delta_buf.extend_from_slice(&word.to_le_bytes());
            }
        }
        if self.seed_eager_ack && !theme_only {
            let _ = self.engine.acknowledge(ack);
            self.need_whole_delta = false;
        } else {
            self.next_flight_seq += 1;
            self.flight = FlightState::InFlight {
                flight_seq: self.next_flight_seq,
                session: h.session,
                revision: h.revision,
                generation: h.generation,
                whole,
                theme_only,
            };
        }
        Some(&self.delta_buf)
    }

    // Loan commands with the matching scene. A refused publication never replays its tail.
    #[cfg(exact_android_reveals)]
    fn reveals(&mut self, frame: Option<Acknowledgement>) -> Vec<[u32; 5]> {
        use exact_core_engine::{HostCommand::*, RevealPosition::Align};
        let commands = match frame {
            Some(ack) => self.engine.take_frame_commands(ack),
            None => self.engine.take_host_commands(),
        };
        let (mut margins, mut out) = (None, Vec::new());
        for command in commands {
            match command {
                RevealInsets(id, [top, 0, bottom, 0]) => margins = Some((id, top, bottom)),
                Reveal(
                    id,
                    Align {
                        block,
                        inline,
                        smooth,
                    },
                ) => {
                    let edges = margins.take().filter(|m| m.0 == id);
                    let Some(item) = self.snapshot.item(id) else {
                        continue;
                    };
                    let mode = block | (inline << 2) | ((smooth as u8) << 4);
                    let (_, top, bottom) = edges.unwrap_or_default();
                    let generation = item.node.generation;
                    out.push([id, generation, mode.into(), top as u32, bottom as u32]);
                }
                _ => margins = None,
            }
        }
        out
    }

    /// Take the next pending delta AND immediately acknowledge it (hostless test helper).
    pub fn take_and_acknowledge_delta(&mut self) -> Option<Vec<u8>> {
        let bytes = self.take_delta()?.to_vec();
        let _ = self.acknowledge_in_flight();
        Some(bytes)
    }

    #[doc(hidden)]
    pub fn set_seed_eager_ack_for_test(&mut self, eager: bool) {
        self.seed_eager_ack = eager;
    }

    #[doc(hidden)]
    pub fn set_seed_skip_encoder_reset_on_refuse_for_test(&mut self, skip: bool) {
        self.seed_skip_encoder_reset_on_refuse = skip;
    }
}
