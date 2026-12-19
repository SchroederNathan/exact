use super::*;
#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use exact_plan::{EventKind, Value};

pub(super) enum ActionTarget {
    Handler(exact_core::SlotId, exact_plan::EventKind),
    #[cfg(exact_native)]
    Reorder(exact_core::SlotId),
}

/// Clock batches project each turn immediately but issue window intents together.
#[derive(Default)]
pub(super) struct WindowCommit {
    routed: bool,
    reset: bool,
    opened: Vec<(String, Option<String>, bool)>,
}

impl WindowCommit {
    pub(super) fn append(&mut self, next: Self) {
        self.routed |= next.routed;
        self.reset |= next.reset;
        self.opened.extend(next.opened);
    }
}

#[cfg(not(exact_core_no_std))]
pub(super) fn field_kind(action: &exact_engine_api::FieldAction) -> EventKind {
    use exact_engine_api::FieldAction::*;
    match action {
        Focus => EventKind::Focus,
        Hover(_) => EventKind::Hover,
        Dialog(input) if input.command.is_none() => EventKind::Cancel,
        Dialog(_) => EventKind::Press,
        Control(exact_engine_api::ControlEdit::Adjust { commit: false, .. }) => EventKind::Input,
        Change(_) | Control(_) | Choose(_) | Files(_) => EventKind::Change,
        Blur => EventKind::Blur,
        Submit => EventKind::Submit,
    }
}

/// What a secure field's typed value is recorded as.
const MASKED: &str = "•••";

#[cfg(exact_native)]
pub(super) fn finishes_control(kind: exact_scene::NativeEvent) -> bool {
    use exact_scene::NativeEvent::*;
    matches!(kind, Blur | Close | RequestClose)
}

#[cfg(exact_native)]
pub(super) fn carries_text(record: &Observation) -> bool {
    use exact_scene::Observed;
    matches!(
        Observed::of(record.kind),
        Some(Observed::Value | Observed::Composition)
    )
}

/// Bound the key before decoding it, even in a session without a key receiver.
#[cfg(exact_native)]
fn check_key_bytes(kind: exact_scene::NativeEvent, len: usize) -> Result<(), &'static str> {
    if kind == exact_scene::NativeEvent::Key && len > MAX_NATIVE_KEY_BYTES {
        return Err("key input exceeds 256 UTF-8 bytes; send one keyboard record");
    }
    Ok(())
}

/// Drop the captured buffers. Clearing their length would keep the private bytes
/// allocated for the lifetime of the turn.
#[cfg(exact_native)]
pub(super) fn mask(event: &mut Event, writes: &mut [Write]) {
    match event {
        Event::Text { text, .. } | Event::Paste { text, .. } => *text = String::new(),
        Event::Shown { input, .. } => mask(input, &mut []),
        Event::Observed { record, value } => {
            record.value_offset = 0;
            record.value_count = 0;
            *value = Vec::new();
        }
        Event::Native { value, .. } => *value = String::new(),
        _ => {}
    }
    for write in writes {
        write.value = format!("\"{MASKED}\"");
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(super) fn refuse_posted<const DIRECT: bool>(&self, event: &Event) -> Option<Verdict> {
        match event {
            #[cfg(not(exact_core_no_std))]
            Event::Shown { .. } if self.receiver.captured => Some(Verdict::WrongSession),
            #[cfg(all(exact_native, not(exact_core_no_std)))]
            Event::Native { .. } if self.receiver.captured => Some(Verdict::WrongSession),
            #[cfg(exact_native)]
            Event::Submit { .. } if self.view.sites.submit => Some(Verdict::WrongSession),
            #[cfg(exact_native)]
            Event::Shown { input, .. }
                if DIRECT
                    && self.view.sites.submit
                    && matches!(input.as_ref(), Event::Submit { .. }) =>
            {
                None
            }
            #[cfg(not(exact_core_no_std))]
            _ if self.refuses_raw_clock(event) => Some(Verdict::AppRefused),
            _ => self.refused_at_posting(event),
        }
    }

    fn refused_at_posting(&self, event: &Event) -> Option<Verdict> {
        match event {
            Event::Field { .. } => Some(Verdict::AppRefused),
            Event::Shown { input, .. } => self.refused_at_posting(input),
            #[cfg(exact_native)]
            Event::Native {
                kind,
                value,
                request,
                ..
            } => {
                if *kind == exact_scene::NativeEvent::ReorderDrop
                    && exact_scene::parse_reorder_drop_payload(value).is_none()
                {
                    return Some(Verdict::AppRefused);
                }
                self.validate_native_payload(*kind, None, *request, value)
                    .or_else(|| {
                        (!self.native_receiver_installed(*kind)).then_some(Verdict::WrongSession)
                    })
            }
            #[cfg(exact_native)]
            Event::Submit { .. } => Some(Verdict::AppRefused),
            _ => None,
        }
    }

    pub(super) fn is_secure_slot(
        &self,
        session: &Session<DATA, SELECT>,
        id: exact_core::SlotId,
        site: exact_core_plan::Site,
    ) -> bool {
        let row = session.reader().get(id);
        let textarea = row.as_ref().is_some_and(|row| {
            row.properties
                .string(exact_core::scene_delta::StringProperty::SemanticTag)
                .is_some_and(|tag| tag == "textarea")
        }) || (site.declaration != exact_core_plan::lists::VIEW
            && self
                .plan
                .node(exact_plan::NodesId(site.declaration))
                .bindings
                .iter()
                .any(|b_id| {
                    let b = self.plan.binding(b_id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_core_plan::vocab::PropId::SemanticTag as u16
                        && exact_core_plan::literal_value(&self.plan, &b)
                            .is_some_and(|v| v.as_str() == Some("textarea"))
                }));
        if textarea {
            return false;
        }
        let properties = row.as_ref().map(|row| &row.properties);
        carried::control_is(properties, self.view.sites.control(site), "password")
    }

    /// Whether the event and all its writes require masking. A field handler
    /// can copy the draft into another state slot.
    #[cfg(exact_native)]
    pub(super) fn secure(&self, event: &Event) -> bool {
        let node = match event {
            Event::Text { node, .. } | Event::Paste { node, .. } => *node,
            Event::Submit { target } => target.node,
            Event::Shown { input, .. } => return self.secure(input),
            Event::Native { target, kind, .. }
                if *kind == exact_scene::NativeEvent::Key || self.field_target(*target) =>
            {
                target.node
            }
            Event::Observed { record, .. } if carries_text(record) => {
                let mounted = self.session.as_ref().and_then(|s| {
                    s.shown_target(&self.view.numbers, record.node, record.node_generation)
                });
                if mounted.is_none() {
                    return true;
                }
                record.node
            }
            _ => return false,
        };
        let Some(session) = &self.session else {
            return false;
        };
        let Some(id) = self.view.numbers.resolve(&session.reader(), node) else {
            return false;
        };
        self.view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| self.is_secure_slot(session, id, site))
    }

    pub(super) fn test_target(&self, name: &str) -> Option<exact_core::SlotId> {
        let session = self.session.as_ref()?;
        let first = session.target(name)?;
        #[cfg(all(
            feature = "development",
            not(exact_core_no_std),
            not(exact_core_product)
        ))]
        if self.inspect.dev.as_ref().is_some_and(|dev| dev.authored)
            && self.visible_mount(first).is_none()
        {
            // Visits can repeat an ID. Keep a covered match for inspection and
            // explicit refusal when the active surface has no copy.
            let mut active = None;
            session.for_each_test_identifier(|id, key| {
                if active.is_none()
                    && key == name
                    && id != first
                    && self.visible_mount(id).is_some()
                {
                    active = Some(id);
                }
            });
            return active.or(Some(first));
        }
        Some(first)
    }

    /// Each text and input value in the node's subtree, in displayed order. A text node
    /// without a text binding contributes nothing; a password field's value is masked.
    pub(super) fn texts(&self, node: u32) -> Result<Vec<String>, Verdict> {
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        let reader = session.reader();
        let root = self.view.numbers.resolve(&reader, node);
        use exact_core::scene_delta::TextQuery;
        reader
            .shown_texts(root, |id| match self.view.sites.site(session.core(), id) {
                Some((Kind::Text, _)) => session.role(id)?.0.then_some(TextQuery::Text),
                Some((Kind::Field, site)) => Some(TextQuery::Field {
                    mask: self.is_secure_slot(session, id, site).then_some(MASKED),
                }),
                Some((Kind::Progress | Kind::Select, _)) => Some(TextQuery::Field { mask: None }),
                #[cfg(any(not(exact_core_product), exact_date_input))]
                Some((Kind::Date | Kind::Time, _)) => Some(TextQuery::Field { mask: None }),
                _ => None,
            })
            .map_err(|_| Verdict::AppRefused)
    }

    #[cfg(exact_core_no_std)]
    pub(super) fn drain(&mut self) {
        while self.run() != Verdict::Idle {}
    }

    #[cfg(exact_native)]
    fn mounted_item<'a>(
        scene: &'a exact_scene::Snapshot,
        t: &Target,
    ) -> Option<&'a exact_scene::Item> {
        let item = scene.item(t.node)?;
        let current = (1..=scene.header.revision).contains(&t.revision);
        (current && item.node.generation == t.generation).then_some(item)
    }

    /// A release can follow a movement which covered or disabled its own target
    /// before the canvas received the resulting scene.
    #[cfg(all(exact_native, exact_canvas_pans))]
    pub(super) fn finishing_pan(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
    ) -> Option<exact_core::SlotId> {
        use exact_scene::NativeEvent as E;
        let (start, slot) = self.receiver.pan?;
        if !matches!(kind, E::PanCancel | E::PanRelease)
            || (start.node, start.generation) != (target.node, target.generation)
            || target.revision < start.revision
        {
            return None;
        }
        self.displayed(target, |scene, t| Self::mounted_item(scene, t).is_some())
            .filter(|id| *id == slot)
    }

    /// Before resolving deferred dialog commands, reject malformed or stale pan input.
    /// Only the original captured lift can become a cancellation when the stack changes.
    #[cfg(all(exact_native, exact_canvas_pans, exact_dialogs))]
    pub fn pan_before_dialog(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
        value: &str,
    ) -> Option<bool> {
        use exact_scene::NativeEvent::{Pan, PanRelease};
        let (event, _) = gesture_commit::parse_core_gesture_commit(kind, value)?;
        if kind == PanRelease && self.finishing_pan(target, kind).is_some() {
            return Some(true);
        }
        let session = self.session.as_ref()?;
        let id = self.live_native_slot(target, true)?;
        if !matches!(kind, Pan | PanRelease)
            || self.navigable(target, kind, false) != Some(id)
            || session
                .reader()
                .extended(id)
                .and_then(|ext| ext.interactive)
                == Some(false)
            || (kind == PanRelease && session.handler(id, EventKind::Pan).is_some())
        {
            return None;
        }
        session.handler(id, event).map(|_| false)
    }

    /// A navigation's target: as a shown input's, but a link need not take input.
    #[cfg(exact_native)]
    pub(super) fn navigable(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
        cleanup: bool,
    ) -> Option<exact_core::SlotId> {
        use exact_scene::NativeEvent as E;
        // Finishing an existing drag needs the original mount, even under a modal.
        let finish = match kind {
            E::DragEnd => Some(exact_plan::EventKind::Dragend),
            E::LocalLeave => Some(exact_plan::EventKind::Dragleave),
            _ => None,
        };
        let id = self.displayed(target, |scene, t| {
            let Some(item) = Self::mounted_item(scene, t) else {
                return false;
            };
            let node = &item.node;
            if finish.is_some() {
                return true;
            }
            if !cleanup && node.flags & exact_scene::flag::DISABLED != 0 {
                return false;
            }
            !scene.inert(t.node)
                || kind == E::Navigate
                    && scene.row::<exact_scene::Href>(t.node).is_some()
                    && scene.accepts_target(t)
                || matches!(kind, E::Focus | E::Blur | E::Key | E::RequestClose)
                    && node.kind == Kind::Field as u32
                    && (scene.accepts_target(t) || cleanup && scene.permits_header_cleanup(t.node))
        })?;
        if let Some(handler) = finish {
            self.session.as_ref()?.handler(id, handler)?;
        }
        Some(id)
    }

    pub(super) fn accepts_shown(&self, target: Target, input: &Event) -> bool {
        #[cfg(all(
            feature = "form-controls",
            not(any(exact_core_no_std, exact_native, exact_core_product))
        ))]
        if let Event::Field { action, .. } = input {
            // Receiving a crossing or a control action need not grant a press.
            use exact_engine_api::{ControlEdit, FieldAction};
            let kind = match action {
                FieldAction::Hover(_) => None,
                FieldAction::Control(ControlEdit::Adjust { .. }) => Some(Kind::Range),
                FieldAction::Dialog(d) if d.command.is_none() => Some(Kind::Box),
                _ => {
                    return self
                        .displayed(target, exact_scene::Snapshot::accepts_target)
                        .is_some();
                }
            };
            return self
                .displayed(target, |scene, t| {
                    t.revision <= scene.header.revision
                        && scene.item(t.node).is_some_and(|item| {
                            let node = &item.node;
                            node.generation == t.generation
                                && (kind.is_none() || Kind::of(node.kind) == kind)
                                && node.flags & exact_scene::flag::DISABLED == 0
                                && !scene.inert(t.node)
                        })
                })
                .is_some();
        }
        let _ = input;
        self.displayed(target, exact_scene::Snapshot::accepts_target)
            .is_some()
    }

    pub(super) fn displayed(
        &self,
        mut target: Target,
        accepts: impl Fn(&exact_scene::Snapshot, &Target) -> bool,
    ) -> Option<exact_core::SlotId> {
        // A recovery can reuse the node and generation from a rejected presentation.
        #[cfg(not(exact_core_no_std))]
        if self.receiver.refused(target.revision) {
            return None;
        }
        let s = self.session.as_ref()?;
        let id = s.shown_target(&self.view.numbers, target.node, target.generation)?;
        if self.view.status.recovering() || !accepts(&self.view.scene.snapshot(), &target) {
            return None;
        }
        if self.view.last.is_some() && self.view.status.offset_only(s.core()) {
            return Some(id);
        }
        if self.view.status.dirty() && self.plan.router.is_some() {
            // A design replacement discards the base and requires a fresh walk.
            if self.view.last.is_some() {
                let base = s.core().scene_base();
                if !self.view.status.routed()
                    && base.head == base.frozen.unwrap_or(base.acknowledged)
                {
                    return Some(id);
                }
                #[cfg(exact_native)]
                return self.with_input_scene(|scene| {
                    target.revision = scene.header.revision;
                    accepts(scene, &target).then_some(id)
                })?;
            }
            let tables = self.view.sites.project::<EDITS>(
                &s.style_reader(),
                &self.view.entries,
                &mut self.view.numbers.clone(),
            );
            #[cfg(exact_native)]
            {
                let mut producer =
                    Producer::new(self.view.scene.session(), self.view.generation).ok()?;
                producer.walked(tables.ok()?.tables).ok()?;
                target.revision = producer.snapshot().header.revision;
                return accepts(producer.snapshot(), &target).then_some(id);
            }
            #[cfg(not(exact_native))]
            {
                let mut fresh = Scene::new(self.view.scene.session(), self.view.generation).ok()?;
                fresh.make(None, &tables.ok()?.tables).ok()?;
                let shown = fresh.snapshot();
                target.revision = shown.header.revision;
                return accepts(&shown, &target).then_some(id);
            }
        }
        Some(id)
    }

    pub(super) fn edit_kind(&self, id: exact_core::SlotId) -> Option<EventKind> {
        let session = self.session.as_ref()?;
        [EventKind::Input, EventKind::Change]
            .into_iter()
            .find(|&kind| session.handler(id, kind).is_some())
    }

    pub(super) fn dispatch(
        &mut self,
        event: &mut Event,
        capture: Capture,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(session) = &mut self.session else {
            return if matches!(event, Event::Observed { .. }) {
                Verdict::Dropped
            } else {
                Verdict::Ended
            };
        };
        match event {
            #[cfg(any(exact_core_no_std, exact_native, exact_core_product))]
            Event::Field { .. } => Verdict::AppRefused,
            #[cfg(not(any(exact_core_no_std, exact_native, exact_core_product)))]
            Event::Field { node, action } => self.dispatch_field(*node, action, writes),
            Event::KeyboardHeight { points } => self.posted_keyboard(*points, writes),
            #[cfg(all(
                feature = "development",
                not(any(exact_core_no_std, exact_core_product))
            ))]
            Event::Pick { node, wire } => self.authored_pick(*node, wire.as_deref(), writes),
            #[cfg(all(
                not(exact_core_no_std),
                any(not(feature = "development"), exact_core_product)
            ))]
            Event::Pick { .. } => Verdict::AppRefused,
            Event::Clock { by_ms } => {
                if by_ms.is_none() && self.timing.clock.is_some() {
                    return Verdict::AppRefused;
                }
                let delta = by_ms.unwrap_or(0.);
                let before = session.now();
                if !delta.is_finite() || delta < 0. || session.advance(delta).is_err() {
                    return Verdict::AppRefused;
                }
                // The record names the advance the clock settled, after rounding.
                *by_ms = Some(session.now() - before);
                Verdict::Accepted
            }
            Event::Press { node }
            | Event::Text { node, .. }
            | Event::Enter { node }
            | Event::Paste { node, .. }
            | Event::ContextMenu { node } => {
                use exact_plan::EventKind::{Input, Press};
                let session = self.session.as_ref().expect("mounted target");
                let reader = session.reader();
                let Some(id) = self.view.numbers.resolve(&reader, *node) else {
                    return Verdict::CommitRefused;
                };
                if self.view.slot_inert(&reader, id)
                    || self.view.slot_disabled(&reader, id)
                    || (matches!(event, Event::Text { .. } | Event::Paste { .. })
                        && self.view.slot_readonly(&reader, id))
                {
                    return Verdict::Dropped;
                }
                let paste = matches!(event, Event::Paste { .. });
                let (kind, payload) = if let Event::Text { text, .. } | Event::Paste { text, .. } =
                    event
                {
                    let Some(row) = reader.get(id) else {
                        return Verdict::Dropped;
                    };
                    let props = &row.properties;
                    let site = self.view.sites.site(session.core(), id);
                    let kind = self.edit_kind(id).unwrap_or(Input);
                    #[cfg(all(
                        feature = "development",
                        not(exact_core_no_std),
                        not(exact_core_product)
                    ))]
                    let kind = {
                        if matches!(site, Some((Kind::Field, _)))
                            && self.inspect.dev.as_ref().is_some_and(|dev| dev.authored)
                        {
                            return self.authored_text(id, kind, props, text, paste, writes);
                        }
                        self.authored_kind(id, kind)
                    };
                    if paste {
                        return Verdict::AppRefused;
                    }
                    #[cfg(any(not(exact_core_product), exact_date_input))]
                    if let Some((k @ (Kind::Date | Kind::Time), _)) = site {
                        return self.dispatch_date_or_time_text(id, k, text, writes);
                    }
                    let control = site.and_then(|(_, site)| self.view.sites.control(site));
                    let value = if carried::control_is(Some(props), control, "range") {
                        match text.trim().parse::<f64>() {
                            Ok(n) if n.is_finite() => Value::Number(n),
                            _ => return Verdict::CommitRefused,
                        }
                    } else {
                        Value::str(text)
                    };
                    (kind, Some(value))
                } else {
                    #[cfg(all(
                        feature = "development",
                        not(exact_core_no_std),
                        not(exact_core_product)
                    ))]
                    let session = match self.authored_activation(id, event, writes) {
                        Some(verdict) => return verdict,
                        None => self.session.as_ref().expect("mounted target"),
                    };
                    if !matches!(event, Event::Press { .. }) {
                        return Verdict::AppRefused;
                    }
                    if session.handler(id, Press).is_none() {
                        let href_and_target = session.reader().get(id).and_then(|row| {
                            let target = carried::target_prop(&row.properties).unwrap_or_default();
                            let href = row
                                .properties
                                .owned(exact_core::scene_delta::StringProperty::Href)
                                .ok()
                                .flatten()?;
                            Some((href, target))
                        });
                        #[cfg(not(exact_core_no_std))]
                        let dialog_cmd = if SELECT & exact_core_plan::CARRIED != 0 {
                            crate::carried::dialog_command_of(session, id)
                        } else {
                            None
                        };
                        if let Some((href, link_target)) = href_and_target {
                            if let Some(verdict) = self.open_link_target(&href, &link_target) {
                                return verdict;
                            }
                            if href.starts_with('/')
                                && !href.starts_with("//")
                                && (link_target.is_empty()
                                    || link_target.eq_ignore_ascii_case("_self"))
                            {
                                return self.navigate_link(id, &href, None, writes);
                            }
                        }
                        #[cfg(not(exact_core_no_std))]
                        if let Some((cmd, target_id)) = dialog_cmd {
                            let session = self.session.as_mut().expect("mounted target");
                            return crate::carried::run_dialog_command_button(
                                session, &cmd, &target_id,
                            );
                        }
                        #[cfg(all(not(exact_core_product), not(exact_native)))]
                        if let Some(verdict) = self.dispatch_toggle_press(id, writes) {
                            return verdict;
                        }
                    }
                    (Press, None)
                };
                self.deliver_action(id, kind, payload, writes)
            }
            Event::Back if self.plan.router.is_none() => Verdict::Accepted,
            #[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
            Event::Back if back_guard::enabled(self.view.sites.back_guards, &self.plan) => {
                self.dispatch_back_guard(writes)
            }
            Event::Back => self.back(writes),
            Event::DismissModal { .. } if self.plan.router.is_none() => Verdict::Accepted,
            Event::DismissModal { modal_root_visit } => {
                self.dismiss_modal_writes(*modal_root_visit, writes)
            }
            Event::Scroll {
                node,
                motion,
                position,
            } => {
                let result = self.scroll_event(*node, *motion, writes);
                *position = result.ok().flatten();
                result.map_or_else(|v| v, |_| Verdict::Accepted)
            }
            Event::Shown { .. } => Verdict::Dropped,
            Event::Observed { record, .. } if record.session != self.view.scene.session() => {
                Verdict::WrongSession
            }
            Event::Observed { record, .. } if record.generation != self.view.generation => {
                Verdict::StaleGeneration
            }
            Event::Observed { record, value } => self.observed(*record, value, capture, writes),
            #[cfg(exact_native)]
            Event::Native {
                target,
                kind,
                request,
                value,
            } => self.dispatch_native(*target, *kind, *request, value, writes),
            #[cfg(exact_native)]
            Event::Submit { .. } => Verdict::AppRefused,
        }
    }

    #[cfg(exact_native)]
    fn dispatch_native(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        request: u64,
        value: &mut String,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_plan::EventKind as E;
        use exact_scene::NativeEvent as N;

        let session = self.session.as_ref().expect("mounted target");
        let live = || self.live_native_slot(target, !finishes_control(kind));
        let mounted = || session.shown_target(&self.view.numbers, target.node, target.generation);
        let event = match kind {
            N::Activate | N::Close | N::RequestClose => {
                return self.dispatch_native_dialog(target, kind, request, value, writes);
            }
            N::IntrinsicSize => return self.dispatch_native_size(target, request, value),
            N::Refresh | N::ScrollDragStart => {
                let event = if kind == N::Refresh {
                    E::Refresh
                } else {
                    E::Scrolldragstart
                };
                return self.dispatch_scroll_action(target, event, request, value, writes);
            }
            N::ReorderDrop => return self.dispatch_native_reorder_drop(target, value, writes),
            N::Navigate => {
                let Some(id) = live() else {
                    return Verdict::Dropped;
                };
                let link_target = session
                    .reader()
                    .get(id)
                    .and_then(|row| carried::target_prop(&row.properties));
                let verdict = self.navigate_link(id, value, link_target.as_deref(), writes);
                if verdict == Verdict::Accepted {
                    self.view.native_decision = exact_scene::NativeDecision::new(
                        request,
                        target.node,
                        target.generation,
                        0,
                    );
                }
                return verdict;
            }
            N::LocalDrop | N::LocalDropPreviewed | N::LocalEnter | N::LocalOver | N::LocalLeave => {
                if request != 0 {
                    return Verdict::AppRefused;
                }
                let event = match kind {
                    N::LocalEnter => E::Dragenter,
                    N::LocalOver => E::Dragover,
                    N::LocalLeave => E::Dragleave,
                    _ => E::Drop,
                };
                let delivery = |event| {
                    let id = if event == E::Dragleave {
                        mounted()?
                    } else {
                        live()?
                    };
                    session.handler(id, event)?;
                    let reader = session.reader();
                    let row = reader.get(id)?;
                    let payload = crate::native::local_drop(&row.properties, value, event)?;
                    Some((id, event, payload))
                };
                // A queued edit can disable the target or add the same member.
                // Only a receiver with an open preview still needs its leave.
                let Some((id, event, payload)) = delivery(event).or_else(|| {
                    if kind == N::LocalDropPreviewed {
                        delivery(E::Dragleave)
                    } else {
                        None
                    }
                }) else {
                    return Verdict::Dropped;
                };
                return self.deliver_action(id, event, Some(payload), writes);
            }
            N::DragStart | N::DragEnd => {
                if request != 0 || !value.is_empty() {
                    return Verdict::AppRefused;
                }
                let (slot, event) = if kind == N::DragStart {
                    (live(), E::Dragstart)
                } else {
                    (mounted(), E::Dragend)
                };
                let Some(id) = slot.filter(|&id| session.handler(id, event).is_some()) else {
                    return Verdict::Dropped;
                };
                return self.deliver_action(id, event, None, writes);
            }
            N::SwipeRight
            | N::SwipeLeft
            | N::PointerDown
            | N::PointerMove
            | N::PointerUp
            | N::DetentRelease
            | N::HeightRelease
            | N::TransformRelease
            | N::TransformGeometry
            | N::DoubleTap
            | N::LongPress
            | N::Pan
            | N::PanCancel
            | N::PanRelease => {
                let Some((event_kind, args)) =
                    gesture_commit::parse_core_gesture_commit(kind, value)
                else {
                    return Verdict::AppRefused;
                };
                let slot = live();
                #[cfg(exact_canvas_pans)]
                let slot = slot.filter(|&id| {
                    if !matches!(kind, N::Pan | N::PanCancel | N::PanRelease) {
                        return true;
                    }
                    let reader = session.reader();
                    // Host checks precede due work. A timer or the last move can open or
                    // close a surface before the corresponding dialog tail is acknowledged.
                    #[cfg(all(exact_dialogs, not(exact_core_no_std)))]
                    if self.dialog_interrupts_pan(target) {
                        return false;
                    }
                    reader.extended(id).and_then(|ext| ext.interactive) != Some(false)
                        && self.navigable(target, kind, false) == Some(id)
                });
                #[cfg(exact_canvas_pans)]
                if let Some(id) = self.finishing_pan(target, kind) {
                    self.receiver.pan = None;
                    let (event, values) = if slot.is_some() && event_kind != E::Pancancel {
                        (event_kind, args)
                    } else if session.handler(id, E::Pancancel).is_some() {
                        (E::Pancancel, Vec::new())
                    } else {
                        (E::Panrelease, vec![Value::Number(0.); 2])
                    };
                    return if session.handler(id, event).is_some() {
                        self.deliver_action_args(id, event, &values, writes)
                    } else {
                        Verdict::Accepted
                    };
                }
                let Some(id) = slot else {
                    return Verdict::Dropped;
                };
                // A gesture program can commit a release on its own. A layout
                // listener can only finish a contact whose movement was accepted.
                #[cfg(exact_canvas_pans)]
                if kind == N::PanCancel
                    || (kind == N::PanRelease && session.handler(id, E::Pan).is_some())
                {
                    return Verdict::Dropped;
                }
                if session.handler(id, event_kind).is_none()
                    || (kind == N::HeightRelease
                        && !gesture_commit::height_release_allowed(session, id))
                {
                    return Verdict::Dropped;
                }
                let result = self.deliver_action_args(id, event_kind, &args, writes);
                #[cfg(exact_canvas_pans)]
                if kind == N::Pan && result == Verdict::Accepted {
                    self.receiver.pan = Some((target, id));
                    #[cfg(all(exact_dialogs, not(exact_core_no_std)))]
                    {
                        self.view.dialogs.pan_interrupted = false;
                    }
                }
                return result;
            }
            N::Key => {
                if !self.view.key_receiver_installed {
                    return Verdict::AppRefused;
                }
                let Some(id) = live() else {
                    return Verdict::Dropped;
                };
                let Some(event) = crate::carried::parse_keyboard_event(value) else {
                    return Verdict::AppRefused;
                };
                value.clear();
                #[cfg(any(exact_host_appkit, exact_key_routes))]
                if self.view.sites.key_capture || !self.view.sites.bubbling_keys.is_empty() {
                    return self.dispatch_routed_key(target, id, event, writes);
                }
                return self.deliver_key(id, E::Key, event, writes);
            }
            N::HoverEnter | N::HoverLeave if !self.view.sites.hover => return Verdict::AppRefused,
            N::HoverEnter | N::HoverLeave => E::Hover,
            N::Focus => E::Focus,
            N::Blur => E::Blur,
            N::Contextmenu => E::Contextmenu,
            N::ControlInput => E::Input,
            N::ControlChange => E::Change,
            N::Load => E::Load,
            N::ImageError => E::Error,
            N::Message => E::Message,
            N::Submit => E::Submit,
        };
        let Some(id) = live() else {
            return Verdict::Dropped;
        };
        if matches!(kind, N::Focus | N::Blur) {
            return self.dispatch_focus(id, kind == N::Focus, writes, Verdict::Accepted);
        }
        if matches!(kind, N::Load | N::ImageError | N::Message | N::Submit) {
            // Field Return goes through submit_slot. A native view supplies its own Submit.
            // Only images can signal an image error.
            let site = self.view.sites.site(session.core(), id);
            if kind == N::ImageError
                && !site.is_some_and(|(_, n)| {
                    n.node_type == exact_core_plan::vocab::NodeType::Image as u8
                })
            {
                return Verdict::Dropped;
            }
            // Due work may have replaced the bitmap. Android rechecks the
            // source, size, fit and mount after publication.
            #[cfg(exact_canvas_image_errors)]
            if kind == N::ImageError
                && (self.image_scene_pending()
                    || self.view.status.in_flight()
                    || self.view.status.acknowledged_revision() != target.revision)
            {
                return Verdict::Dropped;
            }
            let node = site.map(|(kind, _)| kind);
            if node == Some(Kind::Field) || (kind == N::Submit && node != Some(Kind::NativeView)) {
                return Verdict::Dropped;
            }
        }
        if session.handler(id, event).is_none() {
            return if event == E::Hover {
                Verdict::Dropped
            } else {
                Verdict::Accepted
            };
        }
        let payload = match event {
            E::Input | E::Change => {
                let Some((payload, record)) = self.control_value(id, value) else {
                    return Verdict::CommitRefused;
                };
                return self.deliver_control_event(id, event, payload, record, writes);
            }
            E::Hover => Some(Value::Bool(kind == N::HoverEnter)),
            E::Message => Some(Value::str(value)),
            E::Error => Some(Value::str("error")),
            _ => None,
        };
        self.deliver_action(id, event, payload, writes)
    }

    pub(super) fn sample_turn_clock(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        if let Some(sample) = self.timing.arm.turn_sample {
            return Some(sample);
        }
        self.timing.clock.as_mut().map(|clock| clock())
    }

    #[cfg(exact_native)]
    pub(super) fn deliver_key(
        &mut self,
        id: exact_core::SlotId,
        kind: exact_plan::EventKind,
        (key, record): (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(handler) = self.session.as_ref().and_then(|s| s.handler_row(id, kind)) else {
            return Verdict::Dropped;
        };
        let mut params = self
            .plan
            .action(handler.action)
            .params
            .iter()
            .skip(handler.args.len as usize);
        let mut record_arg = || {
            params.next().is_some_and(|p| {
                self.plan.type_(self.plan.param(p).ty).kind == exact_plan::TypeKind::Record
            })
        };
        if record_arg() {
            self.deliver_action(id, kind, Some(record), writes)
        } else if record_arg() {
            self.deliver_action_args(id, kind, &[Value::str(&key), record], writes)
        } else {
            self.deliver_action(id, kind, Some(Value::str(&key)), writes)
        }
    }

    pub(super) fn deliver_action_args(
        &mut self,
        id: exact_core::SlotId,
        kind: exact_plan::EventKind,
        extra_args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at_args(id, kind, extra_args, sample);
        self.finish_action(ActionTarget::Handler(id, kind), result, writes)
    }

    #[cfg(exact_native)]
    fn dispatch_native_dialog(
        &mut self,
        target: Target,
        kind: exact_scene::NativeEvent,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let Some(id) = self.live_native_slot(target, !finishes_control(kind)) else {
            return Verdict::Dropped;
        };
        use exact_plan::EventKind as E;
        use exact_scene::NativeEvent as N;
        let event = match kind {
            N::Activate => E::Press,
            N::Close => E::Close,
            N::RequestClose => E::Cancel,
            _ => return Verdict::Dropped,
        };
        let mouse = if cfg!(exact_host_appkit) && kind == N::Activate && !value.is_empty() {
            let Some(record) = gesture_commit::mouse(value) else {
                return Verdict::AppRefused;
            };
            Some(record)
        } else {
            None
        };
        #[cfg(all(exact_canvas_pans, exact_dialogs, not(exact_core_no_std)))]
        if kind == N::RequestClose
            && self.view.dialogs.live_request == Some(request)
            && !self.begin_pan_request(false)
        {
            return Verdict::Dropped;
        }
        let session = self.session.as_mut().expect("displayed document");
        #[cfg(all(exact_canvas_pans, exact_dialogs, not(exact_core_no_std)))]
        if kind == N::RequestClose && self.view.dialogs.live_request == Some(request) {
            self.view.dialogs.live_request = None;
            let reader = session.reader();
            let Some(row) = reader.get(id) else {
                return Verdict::Dropped;
            };
            if !native::dialog_kind(&row.properties).0
                || self
                    .links
                    .native
                    .and_then(|l| l.dialog)
                    .is_some_and(|read| {
                        !read(&row.properties).is_ok_and(|(closes, _, _)| closes != 0)
                    })
            {
                return Verdict::Dropped;
            }
        }
        let has = session.handler(id, event).is_some();
        // Only a close request asks for a decision. Isolate commands from this callback.
        let prior = (kind == N::RequestClose).then(|| session.drain_commands());
        #[cfg(not(exact_core_no_std))]
        let before = prior.as_ref().map(|_| self.pending_dialog_command_count());
        let verdict = if has {
            self.deliver_action(id, event, mouse, writes)
        } else {
            Verdict::Accepted
        };
        let mut allowed = false;
        if let Some(mut prior) = prior {
            allowed = true;
            #[cfg(not(exact_core_no_std))]
            if before.is_some_and(|count| self.pending_dialog_command_count() > count) {
                allowed = false;
            }
            let session = self.session.as_mut().expect("displayed document");
            for command in session.drain_commands() {
                if command.0 == "haptic" {
                    prior.push(command);
                } else {
                    allowed = false;
                }
            }
            if !prior.is_empty() {
                session.restore_commands(prior);
            }
        }
        if verdict == Verdict::Accepted {
            self.view.native_decision = exact_scene::NativeDecision::new(
                request,
                target.node,
                target.generation,
                u32::from(allowed),
            );
        }
        verdict
    }

    pub(super) fn deliver_action(
        &mut self,
        id: exact_core::SlotId,
        kind: exact_plan::EventKind,
        payload: Option<Value>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let sample = self.prepare_input();
        let session = self.session.as_mut().expect("mounted target");
        let result = session.dispatch_at(id, kind, payload, sample);
        self.finish_action(ActionTarget::Handler(id, kind), result, writes)
    }

    pub(super) fn prepare_input(&mut self) -> Option<f64> {
        #[cfg(not(exact_core_no_std))]
        self.sync_geometry_frames();
        self.sample_turn_clock()
    }

    pub(super) fn finish_action(
        &mut self,
        target: ActionTarget,
        result: Result<Vec<exact_plan::SlotsId>, exact_core_plan::ActionError>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_mut().expect("mounted target");
        let (id, kind) = match target {
            ActionTarget::Handler(id, kind) => (id, kind),
            #[cfg(exact_native)]
            ActionTarget::Reorder(id) => (id, exact_plan::EventKind::Reorderdrop),
        };
        #[cfg(not(exact_core_no_std))]
        let origin = matches!(target, ActionTarget::Handler(..)).then_some(id);
        let changed = match result {
            Ok(changed) => changed,
            Err(error) => {
                let refusal = ActionRefusal::new(session.handler(id, kind), error, false);
                self.log
                    .refused
                    .push((self.log.next_index(), refusal::Reason::Action(refusal)));
                return Verdict::CommitRefused;
            }
        };
        let offset_only = kind == exact_plan::EventKind::Scroll
            && changed.is_empty()
            && session.commands().is_empty();
        self.append_writes(&changed, writes);
        let windows = self.project_changes(&changed, offset_only);
        #[cfg(not(exact_core_no_std))]
        if let Some(id) = origin {
            self.collect_host_commands(Some(id));
        }
        self.apply_changes(windows);
        Verdict::Accepted
    }

    /// Emit the link's window intent before committing a local route (LLP 1212.002 D3).
    pub(super) fn open_link_target(&mut self, url: &str, link_target: &str) -> Option<Verdict> {
        let named = cfg!(exact_host_appkit)
            && exact_core_plan::native_tables::appkit_window_name(link_target)
            && url.starts_with('/')
            && !url.starts_with("//");
        let session = self.session.as_ref()?;
        let (target_id, reuse) = if named {
            (Some(format!("exact:window:{link_target}")), true)
        } else if link_target.starts_with("_exact_") {
            let reuse = match link_target {
                "_exact_reuse" => Some(true),
                "_exact_auto" => None,
                _ => Some(false),
            };
            let Some(target) = Self::window_target(session, &self.window, url, reuse) else {
                return Some(Verdict::AppRefused);
            };
            target
        } else if link_target.eq_ignore_ascii_case("_blank") {
            (None, false)
        } else {
            return None;
        };
        self.open_window(url.to_owned(), target_id, reuse);
        Some(Verdict::Accepted)
    }

    fn window_target(
        session: &Session<DATA, SELECT>,
        window: &WindowState,
        url: &str,
        reuse: Option<bool>,
    ) -> Option<(Option<String>, bool)> {
        let route = if ROUTES { session.route() } else { None };
        let (routes, _) = route?;
        let key = routes
            .entity_key(url, reuse, window.webpage_origin.as_deref())
            .ok()?;
        let reuse = reuse.unwrap_or_else(|| key.is_some());
        Some((key, reuse))
    }

    fn open_window(&mut self, url: String, target_id: Option<String>, reuse: bool) {
        #[cfg(not(exact_core_no_std))]
        let issued_epoch = self.window.seen_auth_epoch;
        #[cfg(exact_core_no_std)]
        let issued_epoch = 0u64;
        self.window.intents.push(WindowIntent::Open {
            url,
            target_id,
            reuse,
            issued_epoch,
        });
    }

    /// Current shared app-level scheme preference (`0 = system`, `1 = light`, `2 = dark`).
    #[cfg(not(exact_core_no_std))]
    pub fn app_scheme(&self) -> u8 {
        if let Some(app) = self.window.app.as_ref() {
            app.app_scheme()
        } else {
            self.window.local_app_scheme
        }
    }

    /// Drain resolved host commands on command-only turns (when `take_revision` returned `None`)
    /// or after revision acknowledgement (`LLP 1258.001` D3).
    #[cfg(not(exact_core_no_std))]
    pub fn take_host_commands(&mut self) -> Vec<HostCommand> {
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } {
            return Vec::new();
        }
        // A blocked take also returns None. Keep later commands for the next projection.
        if self.view.status.in_flight() {
            return Vec::new();
        }
        self.resolve_host_commands();
        core::mem::take(&mut self.window.resolved_host_commands)
    }

    /// The AppKit presenter applies an instant reveal with its scene or
    /// discards it on refusal. Keep mixed effects in worker order.
    #[cfg(all(exact_native, exact_host_appkit, not(exact_core_no_std)))]
    pub fn take_frame_reveals(&mut self, shown: Acknowledgement) -> Vec<HostCommand> {
        use HostCommand::{Reveal, RevealInsets};
        use RevealPosition::Align;
        let dialogs = &self.view.dialogs.in_flight;
        let flight = &mut self.window.in_flight_host_commands;
        if let Some((_, commands)) = flight {
            let instant = |cmd: &HostCommand| {
                matches!(
                    cmd,
                    RevealInsets(..) | Reveal(_, Align { smooth: false, .. })
                )
            };
            if dialogs.as_ref().is_none_or(|(_, d)| d.is_empty())
                && matches!(commands.last(), Some(Reveal(..)))
                && commands.iter().all(instant)
            {
                return state::take_commands(flight, shown);
            }
        }
        Vec::new()
    }

    /// Transfer only this publication's batch to a presenter that applies it with
    /// the scene and discards it on refusal. Later commands stay with the engine.
    #[cfg(not(exact_core_no_std))]
    pub fn take_frame_commands(&mut self, shown: Acknowledgement) -> Vec<HostCommand> {
        state::take_commands(&mut self.window.in_flight_host_commands, shown)
    }

    /// Drain host commands bound to an acknowledged revision (in exact post-apply order).
    #[cfg(not(exact_core_no_std))]
    pub fn take_acknowledged_host_commands(
        &mut self,
        shown: exact_scene::Acknowledgement,
    ) -> Vec<HostCommand> {
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } {
            return Vec::new();
        }
        let mut out = self.take_frame_commands(shown);
        out.append(&mut self.window.resolved_host_commands);
        out
    }

    pub(super) fn project_changes(
        &mut self,
        slots: &[exact_plan::SlotsId],
        offset_only: bool,
    ) -> WindowCommit {
        let routed = ROUTES && self.plan.router.is_some_and(|id| slots.contains(&id));
        self.project_window(routed, offset_only)
    }

    pub(super) fn project_window(&mut self, routed: bool, offset_only: bool) -> WindowCommit {
        let session = self.session.as_mut().expect("committed session");
        if routed {
            self.view.project_route::<DATA, ROUTES>(
                &self.plan,
                session,
                &self.window,
                &mut self.url,
            );
        }
        let (reset, opened) = Self::collect_window_commit(session, &mut self.view, &self.window);
        if offset_only {
            self.view.status.scrolled(session.core());
        } else {
            self.view.status.changed(routed);
        }
        WindowCommit {
            routed,
            reset,
            opened,
        }
    }

    /// Collect host commands in the turn that issued them.
    fn collect_window_commit(
        session: &mut exact_core_plan::Session<DATA, SELECT>,
        view: &mut PublicationState<SELECT>,
        window: &WindowState,
    ) -> (bool, Vec<(String, Option<String>, bool)>) {
        if const { SELECT & exact_core_plan::WINDOWS != 0 && !Self::HOST_REVEALS }
            && !session.hostless_lists()
        {
            for (_, args) in
                session.drain_command_overloads(|name, n| name == "scrollIntoView" && n == 7)
            {
                if let [id, key, _, _, _, _, _] = args.as_slice() {
                    let Some(list_id) = id.as_str() else { continue };
                    view.forget_frames();
                    let _ = session.seek_window_by_id(list_id, key);
                }
            }
        }
        let did_reset = session.take_did_reset();
        let commands = session.drain_named_commands("openWindow");
        let mut opened_windows = Vec::new();
        for args in commands {
            if let Some(url) = args.first().and_then(Value::as_str) {
                let reuse_override = args.get(1).and_then(Value::as_bool);
                let (target_id, reuse) = Self::window_target(session, window, url, reuse_override)
                    .unwrap_or((None, reuse_override.unwrap_or(false)));
                opened_windows.push((url.to_owned(), target_id, reuse));
            }
        }
        (did_reset, opened_windows)
    }

    fn collect_surface_messages(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.commands().is_empty() {
            return;
        }
        for (_, args) in
            session.drain_command_overloads(|name, arity| name == "postMessage" && arity == 2)
        {
            if let (Some(text), Some(target)) = (args[0].as_str(), args[1].as_str()) {
                self.window.surface_messages.push(crate::SurfaceMessage {
                    target: target.to_owned(),
                    text: text.to_owned(),
                });
            }
        }
    }

    pub(super) fn apply_changes(&mut self, windows: WindowCommit) {
        self.collect_surface_messages();
        if windows.routed {
            self.sync_window_target();
        }
        if windows.reset && !self.plan.route_guards.is_empty() {
            self.broadcast_auth_fence_if_attached();
        }
        for (url, target_id, reuse) in windows.opened {
            self.open_window(url, target_id, reuse);
        }
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        self.collect_dialog_commands();
    }

    /// Read the retained host offset after a refused scroll without sending another input.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn probe_window_position(&self, node: u32) -> Option<ScrollPosition> {
        let session = self.session.as_ref()?;
        let id = self.view.numbers.resolve(&session.reader(), node)?;
        let (offset, maximum) = session.observed_window_position(id)?;
        Some(ScrollPosition { offset, maximum })
    }

    /// Safe scroll-offset interval over which active drag/deceleration frames
    /// need not wake the engine.
    pub fn scroll_quiet_interval(&self, node: u32) -> Option<(f64, f64)> {
        let session = self.session.as_ref()?;
        let id = self.view.numbers.resolve(&session.reader(), node)?;
        if !matches!(
            self.view.sites.site(session.core(), id),
            Some((Kind::Scroll, _))
        ) {
            return None;
        }
        if session.handler(id, exact_plan::EventKind::Scroll).is_some() {
            return None;
        }
        if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            if session.window_position(id).is_some() {
                return session.window_quiet_interval(id);
            }
        }
        Some((f64::NEG_INFINITY, f64::INFINITY))
    }

    /// Live views renewed in place by row rebinding since the previous read.
    /// The incremental core retires and creates row slots rather than rebinding in place.
    pub fn take_renewed_views(&mut self) -> Vec<u32> {
        Vec::new()
    }

    #[cfg(exact_native)]
    pub fn install_field_policy(&mut self) {
        self.view.sites.field_policy = true;
    }

    #[cfg(exact_native)]
    pub fn install_field_submit(&mut self) {
        self.view.sites.submit = true;
    }

    #[cfg(exact_native)]
    pub fn install_key_receiver(&mut self) {
        self.view.key_receiver_installed = true;
    }

    #[cfg(exact_native)]
    pub fn install_hover_receiver(&mut self) {
        self.view.sites.hover = true;
    }

    #[cfg(exact_native)]
    pub fn install_gesture_receiver(&mut self) {}

    #[cfg(exact_native)]
    pub fn key_payload_bound(
        &self,
    ) -> Option<fn(exact_scene::NativeEvent, usize) -> Result<(), &'static str>> {
        Some(check_key_bytes)
    }

    #[cfg(exact_native)]
    pub fn native_decision(&self) -> exact_scene::NativeDecision {
        self.view.native_decision
    }

    #[cfg(exact_native)]
    pub fn live_alert_target(&self, target: Target) -> bool {
        self.view
            .scene
            .snapshot()
            .item(target.node)
            .is_some_and(|item| item.node.generation == target.generation)
    }

    /// Update or clear a replaced image node's host-reported natural size in points.
    pub fn set_image_intrinsic(&mut self, node: u32, size: Option<(f32, f32)>) -> Verdict {
        let Some(session) = &mut self.session else {
            return Verdict::Ended;
        };
        let Some(id) = self.view.numbers.resolve(&session.reader(), node) else {
            return Verdict::Dropped;
        };
        let is_image = self
            .view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| {
                site.node_type == exact_core_plan::vocab::NodeType::Image as u8
            });
        if !is_image {
            return Verdict::AppRefused;
        }
        if let Some((w, h)) = size {
            if !(w.is_finite() && h.is_finite() && w > 0. && h > 0.) {
                return Verdict::AppRefused;
            }
        }
        if session.set_intrinsic_size(id, size).is_err() {
            return Verdict::AppRefused;
        }
        #[cfg(not(exact_core_no_std))]
        {
            match size {
                Some(dim) => {
                    self.host
                        .image_intrinsics
                        .insert(node, (id.generation, dim));
                }
                None => {
                    self.host.image_intrinsics.remove(&node);
                }
            }
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }
}

#[path = "input_scroll.rs"]
pub(crate) mod input_scroll;

#[cfg(exact_native)]
#[path = "gesture_commit.rs"]
mod gesture_commit;

#[cfg(any(
    exact_native,
    not(exact_core_product),
    exact_date_input,
    all(feature = "form-controls", not(exact_core_no_std))
))]
pub(super) mod controls;

#[cfg(all(not(exact_core_no_std), any(exact_native, not(exact_core_product))))]
mod back_guard;
