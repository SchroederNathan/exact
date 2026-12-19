use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Return the first failure, and report whether the queued input itself committed.
    /// A preceding timer failure and successful input delivery can coexist.
    pub fn run_with_delivery(&mut self, delivered: &mut bool) -> Verdict {
        *delivered = false;
        self.sync_auth_fence();
        let Some(queued) = self.queue.pop_front() else {
            return Verdict::Idle;
        };
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = Verdict::Idle;
        }
        self.run_input(
            queued,
            delivered,
            #[cfg(not(exact_core_no_std))]
            clock_arm::InputMount::Unchecked,
            #[cfg(all(exact_native, not(exact_core_no_std)))]
            None,
        )
    }

    pub(super) fn run_input(
        &mut self,
        queued: QueuedInput,
        delivered: &mut bool,
        #[cfg(not(exact_core_no_std))] mount: clock_arm::InputMount,
        #[cfg(all(exact_native, not(exact_core_no_std)))] image: Option<(u32, &str)>,
    ) -> Verdict {
        #[cfg(not(exact_core_no_std))]
        let order = match queued.timing {
            QueuedTiming::Wake(arm, end) => return self.fire_deadline(arm, end),
            QueuedTiming::Posted(order) => order,
        };
        // Only shown callbacks carry a scene target. A companion maps its own revision before posting.
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        let shown = matches!(&queued.event, Event::Shown { .. });
        #[cfg(not(exact_core_no_std))]
        let captured = queued.capture != Capture::Plain;
        #[cfg(not(exact_core_no_std))]
        let mut event = match self.admit_shown_input(queued.event, captured) {
            Ok(event) => event,
            Err(verdict) => return verdict,
        };
        #[cfg(exact_core_no_std)]
        let mut event = queued.event;
        if self.session.is_none() && matches!(event, Event::Clock { .. }) {
            return Verdict::Ended;
        }
        #[cfg(not(exact_core_no_std))]
        let mut arrival = queued.arrival;
        #[cfg(not(exact_core_no_std))]
        let due_verdict = self.settle_timed_arrival(&mut arrival, order);
        #[cfg(exact_core_no_std)]
        let due_verdict = Verdict::Accepted;
        if DATA || const { SELECT & exact_core_plan::TIMERS != 0 } {
            if let Some(arrival) = queued.arrival_ms {
                self.live_due(arrival);
            }
            if let Event::Clock { by_ms } = event {
                if let Some(verdict) = self.clock_due(by_ms) {
                    #[cfg(not(exact_core_no_std))]
                    self.finish_timed_arrival(false);
                    return verdict;
                }
            }
        }
        // Dropping the input cannot undo or hide a failure in the preceding timer turn.
        let after_timers = |result| match due_verdict {
            Verdict::Accepted => result,
            other => other,
        };
        let drop_input = |_engine: &mut Self| {
            #[cfg(not(exact_core_no_std))]
            _engine.finish_timed_arrival(false);
            after_timers(Verdict::Dropped)
        };
        // A timer can remove the original control between admission and dispatch.
        #[cfg(not(exact_core_no_std))]
        match mount {
            clock_arm::InputMount::Retired => return drop_input(self),
            clock_arm::InputMount::Expected(target)
                if self
                    .displayed(target, |scene, t| {
                        // A host can post a plain edit before the first scene exists.
                        (t.revision == 0 && scene.header.revision == 0) || scene.accepts_target(t)
                    })
                    .is_none() =>
            {
                return drop_input(self);
            }
            _ => {}
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        if !self.resolve_native_target(&mut event, shown, queued.capture) {
            return drop_input(self);
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        if let Some((kind, source)) = image {
            // A due timer can replace the source while leaving the same image mounted.
            if !matches!(&event, Event::Native { target, .. }
                if self.image_source_matches(*target, kind, source))
            {
                return drop_input(self);
            }
        }
        let input = if let Event::Shown {
            revision,
            generation,
            input,
        } = &mut event
        {
            let node = match **input {
                Event::Press { node } | Event::Text { node, .. } | Event::Field { node, .. } => {
                    node
                }
                _ => return drop_input(self),
            };
            let target = exact_scene::Target::new(*revision, node, *generation);
            if !self.accepts_shown(target, input) {
                return drop_input(self);
            }
            input.as_mut()
        } else {
            &mut event
        };
        #[cfg(exact_native)]
        let secure = queued.secure || self.secure(input);
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        let draft = self.draft_edit(input, secure);
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        // The replacement handler can write the previous private value into undo state.
        let secure = secure || draft.is_some();
        #[cfg(all(
            feature = "development",
            not(exact_core_no_std),
            not(exact_core_product)
        ))]
        let dev_aimed = self.dev_aim_input(input);
        #[cfg(exact_back_fence_active)]
        if let Some(want) = queued.back_fence {
            #[cfg(exact_native)]
            let blocked = self.has_pending_dialog_show();
            #[cfg(not(exact_native))]
            let blocked = false;
            if blocked || (ROUTES && want.is_some_and(|w| self.back_top_visit() != Some(w))) {
                self.receiver.dispatched = Verdict::Dropped;
                return drop_input(self);
            }
        }
        let mut writes = Vec::new();
        let verdict = match input {
            #[cfg(all(exact_native, not(exact_core_no_std)))]
            Event::Submit { target } if captured => {
                let Some(id) = self.submit_slot(*target, shown) else {
                    return drop_input(self);
                };
                self.deliver_action(id, exact_plan::EventKind::Submit, None, &mut writes)
            }
            _ => self.dispatch(input, queued.capture, &mut writes),
        };
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = verdict;
        }
        #[cfg(not(exact_core_no_std))]
        self.finish_timed_arrival(verdict == Verdict::Accepted);
        *delivered = verdict == Verdict::Accepted;
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        if let Event::Native {
            kind: exact_scene::NativeEvent::Contextmenu,
            request,
            ..
        } = input
        {
            self.receiver.menu_request = if *delivered { *request } else { 0 };
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        if *delivered && secure {
            self.record_protected_input(draft, input, &writes);
        } else if *delivered && !writes.is_empty() {
            // A public action can replace the draft while no editor is mounted.
            self.receiver.private_drafts.retain(|key| match *key {
                submit::PrivateText::Slot(id) => {
                    let name = self.plan.str(self.plan.slot(id).name);
                    !writes.iter().any(|w| w.slot == name)
                }
                _ => true,
            });
        }
        #[cfg(exact_native)]
        if secure {
            input::mask(&mut event, &mut writes);
        }
        #[cfg(exact_core_no_std)]
        let arrival = None;
        let verdict = self.record_with_arrival(Cause::Event(event), verdict, writes, arrival);
        #[cfg(all(
            feature = "development",
            not(exact_core_no_std),
            not(exact_core_product)
        ))]
        if let Some((target, handler, old)) = dev_aimed {
            #[cfg(exact_native)]
            let dev_secure = secure;
            #[cfg(not(exact_native))]
            let dev_secure = false;
            self.describe_last_turn(target, handler, old, dev_secure);
        }
        after_timers(verdict)
    }
}
