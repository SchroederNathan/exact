//! Armed deadlines, live-clock ordering, and journal replay for [`CoreEngine`].
use super::*;
use alloc::rc::Rc;
use core::cell::Cell;
use exact_core_plan::MAX_CLOCK;

pub(super) fn advance_to<const DATA: bool, const SELECT: u32>(
    session: &mut Session<DATA, SELECT>,
    target: f64,
) {
    let by = (target - session.now()).max(0.);
    if by > 0. {
        let _ = session.advance(by);
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum PostedOrder {
    #[default]
    Arrival,
    Worker(f64),
    Untimed,
    Replay,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum ClockMode {
    #[default]
    Default,
    Plain,
    Captured,
    Disabled,
}

#[derive(PartialEq)]
pub(super) enum InputMount {
    Unchecked,
    Expected(Target),
    Retired,
}

/// Holding a transfer blocks synchronous drains until it runs or is dropped.
/// Its arrival also sets a clock floor unless the transfer is canceled.
pub struct ParkedInput {
    item: Option<QueuedInput>,
    owner: Construction,
    mount: InputMount,
    slot: Rc<ParkedSlot>,
}

struct ParkedSlot {
    auth_epoch: u64,
    arrival: Cell<Option<f64>>,
}

impl ParkedInput {
    pub fn edits(&self, target: Target) -> bool {
        match self.item.as_ref().map(|item| &item.event) {
            // Observations validate their own mount during dispatch. A reader needs
            // the recorded verdict even if the field has since been removed.
            Some(Event::Observed { record, .. }) => {
                record.session == self.owner.session
                    && record.node == target.node
                    && record.node_generation == target.generation
                    && submit::field_edit(record)
            }
            Some(Event::Text { .. }) => matches!(self.mount, InputMount::Expected(t)
                if (t.node, t.generation) == (target.node, target.generation)),
            Some(Event::Shown {
                input, generation, ..
            }) => matches!(input.as_ref(),
                Event::Text { node, .. } if (*node, *generation) == (target.node, target.generation)),
            _ => false,
        }
    }

    /// The companion no longer shows this target. Its arrival still orders due timers.
    pub fn retire_target(&mut self) {
        self.mount = InputMount::Retired;
    }

    /// Release the payload and its clock reading, keeping the scheduled turn in order.
    pub fn cancel(&mut self) {
        self.item = None;
        self.slot.arrival.set(None);
    }
}

/// Opaque queue carrier for transferring posted inputs across engine wrappers.
pub struct PostedInputs {
    owner: Construction,
    items: Vec<QueuedInput>,
    auth_epoch: u64,
}

impl PostedInputs {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[derive(Default)]
pub(super) struct ClockArm {
    serial: u64,
    active: bool,
    pub(super) selected: bool,
    pub(super) mode: ClockMode,
    pub(super) uncaptured_live: bool,
    pub(super) before_open: Option<Box<dyn FnMut() -> f64>>,
    last_arrival: Option<f64>,
    slots: Vec<Rc<ParkedSlot>>,
    pub(super) turn_sample: Option<f64>,
}

impl ClockArm {
    pub(super) fn retire(&mut self) {
        self.active = false;
    }

    // Each transfer shares a slot with this engine until it runs or is dropped.
    // The pool grows only to the high-water mark of the bounded input queue.
    fn parked(&self) -> impl Iterator<Item = &Rc<ParkedSlot>> {
        self.slots.iter().filter(|slot| Rc::strong_count(slot) > 1)
    }

    pub(super) fn has_parked(&self) -> bool {
        self.parked().next().is_some()
    }

    fn hold(&mut self, auth_epoch: u64, arrival: Option<Arrival>) -> Rc<ParkedSlot> {
        let value = ParkedSlot {
            auth_epoch,
            arrival: Cell::new(arrival.map(Arrival::ms)),
        };
        for slot in &mut self.slots {
            if let Some(free) = Rc::get_mut(slot) {
                *free = value;
                return slot.clone();
            }
        }
        let slot = Rc::new(value);
        self.slots.push(slot.clone());
        slot
    }

    pub(super) fn commit_arrival(&mut self, arrival: Option<Arrival>) {
        if let Some(at) = arrival {
            let ms = at.ms();
            self.last_arrival = Some(self.last_arrival.map_or(ms, |l| l.max(ms)));
        }
    }

    pub(super) fn owner(&self) -> Option<u64> {
        self.active.then_some(self.serial)
    }

    fn lease(&mut self) -> u64 {
        if !self.active {
            self.serial = self
                .serial
                .checked_add(1)
                .expect("clock arm identities exhausted");
            self.active = true;
        }
        self.serial
    }
}

pub(super) fn clamp_clock(sample: f64, floor: f64) -> f64 {
    if (floor..=MAX_CLOCK).contains(&sample) {
        sample
    } else {
        floor
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(super) fn session_id(&self) -> u64 {
        self.view.scene.session()
    }

    /// Number of posted inputs currently waiting in the queue.
    pub fn posted_len(&self) -> usize {
        self.queue.len()
    }

    /// Whether the posted input queue is empty.
    pub fn posted_is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    /// A companion must be able to hold all earlier posts and the new one.
    /// Later direct posts retain the engine queue's independent capacity.
    pub fn can_park_next_post(&self) -> bool {
        self.queue.len() + self.timing.arm.parked().count() < QUEUE_BOUND
    }

    /// Transfer the oldest post without losing its arrival, masking or dismissal fence.
    /// The companion runs transfers in order before explicitly running later posts.
    /// A full companion leaves the next post in the engine queue.
    pub fn park_input(&mut self) -> Option<ParkedInput> {
        if self.timing.arm.parked().count() >= QUEUE_BOUND {
            return None;
        }
        let item = self.queue.pop_front()?;
        let session = self.session_id();
        // A retained route can keep the same node and generation after a push.
        // Shown wrappers already carry a target and check it during dispatch.
        let mount = match &item.event {
            Event::Press { node } | Event::Text { node, .. } => {
                let revision = self.view.scene.snapshot().header.revision;
                self.node_generation(*node)
                    .map(|g| Target::new(revision, *node, g))
            }
            _ => None,
        };
        Some(ParkedInput {
            slot: self
                .timing
                .arm
                .hold(self.window.seen_auth_epoch, item.arrival),
            item: Some(item),
            owner: self.receiver.epoch.construction(session),
            mount: mount.map_or(InputMount::Unchecked, InputMount::Expected),
        })
    }

    /// Run a transferred input ahead of later posts, checking an image result after due work.
    pub fn run_parked(
        &mut self,
        input: ParkedInput,
        #[cfg(exact_native)] image: Option<(u32, &str)>,
    ) -> Verdict {
        self.run_parked_with_delivery(
            input,
            &mut false,
            #[cfg(exact_native)]
            image,
        )
    }

    /// Like run_with_delivery, for a post held by a companion.
    pub fn run_parked_with_delivery(
        &mut self,
        input: ParkedInput,
        delivered: &mut bool,
        #[cfg(exact_native)] image: Option<(u32, &str)>,
    ) -> Verdict {
        *delivered = false;
        self.sync_auth_fence();
        #[cfg(exact_dispatch_receipt)]
        {
            self.receiver.dispatched = Verdict::Idle;
        }
        let Some(item) = input.item else {
            return Verdict::Dropped;
        };
        if let Err(v) = self.check_transfer(&input.owner, input.slot.auth_epoch) {
            return v;
        }
        // The running input no longer blocks a drain or contributes to the clock floor.
        drop(input.slot);
        self.run_input(
            item,
            delivered,
            input.mount,
            #[cfg(exact_native)]
            image,
        )
    }

    fn check_transfer(&self, owner: &Construction, auth_epoch: u64) -> Result<(), Verdict> {
        if auth_epoch != self.window.seen_auth_epoch {
            return Err(Verdict::Dropped);
        }
        self.receiver
            .epoch
            .check_construction(self.session_id(), owner, |_| true)
    }

    /// Drain all currently queued inputs, preserving arrivals, shown capture flags, and fences.
    pub fn take_posted(&mut self) -> Result<PostedInputs, Verdict> {
        Ok(PostedInputs {
            owner: self.receiver.epoch.construction(self.session_id()),
            items: self.queue.drain(..).collect(),
            auth_epoch: self.window.seen_auth_epoch,
        })
    }

    /// Only the issuing engine can restore a batch, and only before sign-out.
    pub fn restore_posted(&mut self, inputs: PostedInputs) -> Result<(), Verdict> {
        self.sync_auth_fence();
        self.check_transfer(&inputs.owner, inputs.auth_epoch)?;
        if !self.queue.is_empty() {
            return Err(Verdict::OutOfOrder);
        }
        self.queue.extend(inputs.items);
        Ok(())
    }

    /// Configure captured clock/shown input selection explicitly.
    pub fn set_captured_mode(&mut self, clock: bool, shown: bool) {
        self.timing.arm.selected = false;
        self.timing.arm.mode = if clock {
            ClockMode::Captured
        } else if shown {
            ClockMode::Disabled
        } else {
            ClockMode::Plain
        };
        self.receiver.captured = false;
    }

    /// Configure legacy seek-only clock mode (no armed deadlines or `post_at`).
    pub fn set_plain_clock(&mut self) {
        self.timing.arm.selected = false;
        self.timing.arm.mode = ClockMode::Plain;
    }

    pub(super) fn clock_selected(&self) -> bool {
        self.timing.arm.selected || self.timing.clock.is_some()
    }

    pub(super) fn queued_wake_owner(&self) -> Option<u64> {
        match &self.queue.front()?.timing {
            QueuedTiming::Wake(arm, _) => Some(arm.owner),
            QueuedTiming::Posted(_) => None,
        }
    }

    pub(super) fn turns_from_mut(&mut self, from: u64) -> &mut [Turn] {
        let start = usize::try_from(from.saturating_sub(self.log.forgotten)).unwrap_or(usize::MAX);
        self.log.turns.get_mut(start..).unwrap_or(&mut [])
    }

    pub(super) fn retire_clock_arm(&mut self) {
        self.timing.arm.retire();
    }

    pub(super) fn install_before_open_clock(&mut self) {
        if let Some(clock) = self.timing.arm.before_open.take() {
            self.timing.clock = Some(clock);
            self.timing.arm.retire();
        }
    }

    pub(super) fn lend_clock(&mut self, clock: Box<dyn FnMut() -> f64>) -> Verdict {
        if self.session.is_none() {
            self.timing.arm.before_open = Some(clock);
            return Verdict::Accepted;
        }
        self.timing.clock = Some(clock);
        self.timing.arm.retire();
        Verdict::Accepted
    }

    pub(super) fn refuses_raw_clock(&self, event: &Event) -> bool {
        matches!(event, Event::Clock { .. })
            && match self.timing.arm.mode {
                ClockMode::Plain => false,
                ClockMode::Disabled => true,
                ClockMode::Captured | ClockMode::Default => {
                    self.timing.arm.selected && self.timing.clock.is_some()
                }
            }
    }

    fn parked_arrival(&self) -> Option<f64> {
        self.timing
            .arm
            .parked()
            .filter(|slot| slot.auth_epoch == self.window.seen_auth_epoch)
            .filter_map(|slot| slot.arrival.get())
            .reduce(f64::max)
    }

    pub(super) fn clock_floor(&self) -> f64 {
        let now = self.session.as_ref().map_or(0., Session::now);
        let committed = self
            .timing
            .arm
            .last_arrival
            .map_or(now, |last| last.max(now));
        self.queue
            .iter()
            .filter_map(|item| item.arrival.map(Arrival::ms))
            .chain(self.parked_arrival())
            .fold(committed, f64::max)
    }

    /// Read the live clock, clamped only against the committed session clock.
    pub(super) fn read_live_now(&mut self) -> Option<f64> {
        let floor = self.session.as_ref().map_or(0., Session::now);
        let sample = self.timing.clock.as_mut()?();
        Some(clamp_clock(sample, floor))
    }

    pub(super) fn capture_arm(&mut self) -> Option<ArmedDeadline> {
        if matches!(self.timing.arm.mode, ClockMode::Plain | ClockMode::Disabled) {
            return None;
        }
        self.timing.arm.selected = true;
        self.internal_arm()
    }

    pub(super) fn internal_arm(&mut self) -> Option<ArmedDeadline> {
        let Some(time) = self.issued_deadline() else {
            self.timing.arm.retire();
            return None;
        };
        let construction = self.receiver.epoch.construction(self.view.scene.session());
        Some(ArmedDeadline {
            time,
            construction,
            owner: self.timing.arm.lease(),
        })
    }

    fn check_wake(&self, arm: &ArmedDeadline, end: f64) -> Result<(), Verdict> {
        if matches!(self.timing.arm.mode, ClockMode::Plain | ClockMode::Disabled) {
            return Err(Verdict::AppRefused);
        }
        self.receiver.epoch.check_construction(
            self.view.scene.session(),
            &arm.construction,
            |_| true,
        )?;
        if self.timing.arm.owner() != Some(arm.owner) {
            return Err(Verdict::OwnerGone);
        }
        let now = self.session.as_ref().ok_or(Verdict::Ended)?.now();
        if !end.is_finite() || end < now || end < arm.time.at_ms || end > MAX_CLOCK {
            return Err(Verdict::AppRefused);
        }
        Ok(())
    }

    pub(super) fn queue_deadline(&mut self, arm: ArmedDeadline, now_ms: f64) -> Verdict {
        if let Err(verdict) = self.check_wake(&arm, now_ms) {
            return verdict;
        }
        if self.queue.len() >= QUEUE_BOUND {
            return Verdict::QueueFull;
        }
        let arrival = Arrival::try_from(now_ms).ok();
        self.queue.push_back(QueuedInput {
            arrival_ms: None,
            event: Event::Clock { by_ms: None },
            #[cfg(exact_native)]
            secure: false,
            capture: Capture::Plain,
            timing: QueuedTiming::Wake(arm, now_ms),
            arrival,
            #[cfg(exact_back_fence_active)]
            back_fence: None,
        });
        Verdict::Queued
    }

    pub(super) fn fire_deadline(&mut self, arm: ArmedDeadline, end: f64) -> Verdict {
        if let Err(verdict) = self.check_wake(&arm, end) {
            return verdict;
        }
        let arrival = Arrival::try_from(end).ok();
        let before = self.recorded();
        let (verdict, halted) = self.clock_due_armed(&arm, end, arrival);
        self.timing.arm.retire();
        if !halted && self.timing.clock.is_none() {
            let empty = self.recorded() == before;
            let session = self.session.as_mut().expect("open session");
            let remaining = (end - session.now()).max(0.);
            if empty || remaining > 0. {
                let _ = session.advance(remaining);
                let now_ms = session.now();
                let firing = ClockFiring {
                    arm,
                    now_ms,
                    step: Some(ClockStep {
                        scheduled_ms: None,
                        by_ms: remaining,
                    }),
                    live: None,
                    arrival,
                };
                self.record_with_arrival(
                    Cause::ClockFired(Box::new(firing)),
                    Verdict::Accepted,
                    Vec::new(),
                    arrival,
                );
            }
        }
        verdict
    }

    fn posted_arrival(&self, at_ms: f64) -> Option<Arrival> {
        if at_ms > MAX_CLOCK || at_ms < self.clock_floor() {
            return None;
        }
        Arrival::try_from(at_ms).ok()
    }

    /// Post a new event with the host's reading on the selected session clock.
    pub fn post_at(&mut self, event: Event, at_ms: f64) -> Verdict {
        if matches!(self.timing.arm.mode, ClockMode::Plain | ClockMode::Disabled) {
            return Verdict::AppRefused;
        }
        self.sync_auth_fence();
        let Some(arrival) = self.posted_arrival(at_ms) else {
            return Verdict::AppRefused;
        };
        if let Some(refused) = self.refuse_posted::<false>(&event) {
            return refused;
        }
        self.push_input(event, false, false, Some(arrival), PostedOrder::Arrival)
    }

    /// Post a shown input with the host's reading on the selected session clock.
    pub fn post_shown_at(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: impl Into<ShownInput>,
        at_ms: f64,
    ) -> Verdict {
        if matches!(self.timing.arm.mode, ClockMode::Plain | ClockMode::Disabled) {
            return Verdict::AppRefused;
        }
        let Some(arrival) = self.posted_arrival(at_ms) else {
            return Verdict::AppRefused;
        };
        let timing = (Some(arrival), PostedOrder::Arrival);
        self.queue_shown(identity, revision, generation, input.into(), timing)
    }

    /// Preserve a shown worker input's enqueue cutoff even after a prior turn advanced time.
    #[doc(hidden)]
    pub fn post_worker_shown(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: impl Into<ShownInput>,
        stamp: Option<Arrival>,
    ) -> Verdict {
        let timing = (stamp, Self::worker_order(stamp));
        self.queue_shown(identity, revision, generation, input.into(), timing)
    }

    /// Replay a journaled event through ordinary dispatch and restore its recorded arrival.
    #[doc(hidden)]
    pub fn replay_event(&mut self, event: Event, arrival: Option<Arrival>) -> Verdict {
        if !self.queue.is_empty() {
            return Verdict::OutOfOrder;
        }
        let captured = matches!(&event, Event::Shown { .. });
        let posted = self.push_input(event, false, captured, arrival, PostedOrder::Replay);
        if posted != Verdict::Queued {
            return posted;
        }
        self.run()
    }

    /// Replay one journaled clock step against the session's schedule.
    #[doc(hidden)]
    pub fn replay_clock_step(&mut self, firing: &ClockFiring) -> Verdict {
        if self.timing.clock.is_some() {
            return Verdict::AppRefused;
        }
        if firing.arm.construction.session != self.view.scene.session() {
            return Verdict::WrongSession;
        }
        if self.session.is_none() {
            return Verdict::Ended;
        }
        let Some(step) = firing.step else {
            return Verdict::AppRefused;
        };
        if firing
            .arrival
            .is_some_and(|at| !(0. ..=MAX_CLOCK).contains(&at.ms()))
        {
            return Verdict::AppRefused;
        }
        self.replay_single_clock_step(firing, step)
    }

    pub(super) fn post_worker_input(
        &mut self,
        event: Event,
        stamp: Option<Arrival>,
    ) -> Result<Verdict, Event> {
        self.sync_auth_fence();
        if self.queue.len() >= QUEUE_BOUND {
            return Err(event);
        }
        if let Some(refused) = self.refuse_posted::<false>(&event) {
            return Ok(refused);
        }
        Ok(self.push_input(event, false, false, stamp, Self::worker_order(stamp)))
    }

    fn worker_order(stamp: Option<Arrival>) -> PostedOrder {
        stamp.map_or(PostedOrder::Untimed, |at| PostedOrder::Worker(at.ms()))
    }

    pub(super) fn push_input(
        &mut self,
        event: Event,
        _secure: bool,
        captured: bool,
        mut arrival: Option<Arrival>,
        order: PostedOrder,
    ) -> Verdict {
        if self.queue.len() >= QUEUE_BOUND {
            return Verdict::QueueFull;
        }
        // Earlier worker turns can advance the journal floor past this post.
        // Keep its original cutoff in the order even when its record moves forward.
        if matches!(order, PostedOrder::Worker(_) | PostedOrder::Untimed) {
            if arrival.is_some_and(|at| at.ms() > MAX_CLOCK) {
                return Verdict::AppRefused;
            }
            if self.timing.clock.is_some() {
                let floor = self.clock_floor();
                if arrival.is_none_or(|at| at.ms() < floor) {
                    arrival = Arrival::try_from(floor).ok();
                }
            }
        }
        #[cfg(exact_native)]
        let secure = _secure || self.private_at_capture(&event) || self.secure(&event);
        let mut arrival_ms = None;
        if arrival.is_none()
            && order == PostedOrder::Arrival
            && !matches!(event, Event::Clock { .. })
        {
            if self.timing.clock.is_some() {
                if !self.timing.arm.uncaptured_live || self.timing.arm.selected {
                    if let Some(now) = self.read_live_now() {
                        let stamped = now.max(self.clock_floor());
                        arrival = Arrival::try_from(stamped).ok();
                    }
                } else if DATA && self.links.data.is_some_and(|links| links.has_schedule()) {
                    arrival_ms = self.timing.clock.as_mut().map(|sample| sample());
                }
            } else if self.timing.arm.last_arrival.is_some()
                || self.parked_arrival().is_some()
                || self.queue.iter().any(|item| item.arrival.is_some())
            {
                arrival = Arrival::try_from(self.clock_floor()).ok();
            }
        }
        self.queue.push_back(QueuedInput {
            arrival_ms,
            capture: self.input_capture(&event, captured),
            event,
            #[cfg(exact_native)]
            secure,
            timing: QueuedTiming::Posted(order),
            arrival,
            #[cfg(exact_back_fence_active)]
            back_fence: None,
        });
        Verdict::Queued
    }

    /// Settle live due work prior to a queued timed input, caching its sampled live time and
    /// setting the session's change key for the duration of the turn.
    pub(super) fn settle_timed_arrival(
        &mut self,
        arrival: &mut Option<Arrival>,
        order: PostedOrder,
    ) -> Verdict {
        let Some(base) = *arrival else {
            return Verdict::Accepted;
        };
        if order == PostedOrder::Replay {
            let target = base.observed_ms().unwrap_or(base.ms());
            if let Some(session) = self.session.as_mut() {
                advance_to(session, target);
                session.set_change_key(Some(base.ms()));
            }
            return Verdict::Accepted;
        }
        let Some(live) = self.read_live_now() else {
            if let Some(session) = self.session.as_mut() {
                session.set_change_key(Some(base.ms()));
            }
            return Verdict::Accepted;
        };
        if let Ok(observed) = base.with_observation(live) {
            *arrival = Some(observed);
        }
        let mut due_verdict = Verdict::Accepted;
        let cutoff = match order {
            PostedOrder::Untimed | PostedOrder::Replay => None,
            PostedOrder::Arrival => Some(base.ms().min(live)),
            PostedOrder::Worker(stamp_ms) => Some(stamp_ms.min(live)),
        };
        if let Some(cutoff) = cutoff {
            if self.issued_deadline().is_some_and(|d| d.at_ms <= cutoff) {
                if let Some(arm) = self.internal_arm() {
                    let (verdict, _) =
                        self.drive_due_with_live(cutoff, Some((&arm, *arrival)), Some(live));
                    due_verdict = verdict;
                    self.timing.arm.retire();
                }
            }
        }
        if let Some(session) = self.session.as_mut() {
            session.set_change_key(Some(base.ms()));
        }
        self.timing.arm.turn_sample = Some(live);
        due_verdict
    }

    pub(super) fn finish_timed_arrival(&mut self, committed: bool) {
        let sample = self.timing.arm.turn_sample.take();
        if let Some(session) = self.session.as_mut() {
            if committed {
                if let Some(live) = sample {
                    advance_to(session, live);
                }
            }
            session.set_change_key(None);
        }
    }
}
