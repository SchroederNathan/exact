//! Captured Return and shown inputs address the published field and its live mount.
use super::*;
#[cfg(exact_native)]
use exact_plan::{BindingKind, NodesId, Opcode, SlotsId};
use exact_plan::{EventKind, Value};
#[cfg(exact_native)]
use exact_scene::{flag, NativeEvent, Text};
#[cfg(exact_native)]
use exact_schema::{NodeType, PropId};

pub(super) fn focus_events(entering: bool) -> (EventKind, EventKind) {
    if entering {
        (EventKind::Focus, EventKind::Focusin)
    } else {
        (EventKind::Blur, EventKind::Focusout)
    }
}

/// Classification of a shown press target against live session state for external `href` dispatch.
#[cfg(exact_native)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExternalHrefOutcome {
    /// Target is live, interactive, and carries an external `href` destination.
    External(String),
    /// Target is stale, auth-fenced, disabled, inert, or `pointer-events="none"`.
    Blocked,
    /// Target is live and eligible and does not carry an external `href`.
    NotExternal,
}

#[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
/// The worker sees the shown wrapper. A recorded turn can already have unwrapped it.
pub fn activation_input(input: &Event) -> bool {
    match input {
        Event::Shown { input, .. } => activation_input(input),
        Event::Press { .. } => true,
        #[cfg(exact_native)]
        Event::Submit { .. }
        | Event::Native {
            kind: exact_scene::NativeEvent::Submit,
            ..
        } => true,
        #[cfg(exact_native)]
        Event::Native {
            kind: exact_scene::NativeEvent::Activate,
            value,
            ..
        } => !value.is_empty(),
        _ => false,
    }
}

pub(super) fn field_edit(record: &Observation) -> bool {
    use exact_scene::{Observed, Phase};
    matches!(
        (Observed::of(record.kind), Phase::of(record.phase)),
        (
            Some(Observed::Value),
            Some(Phase::Began | Phase::Changed | Phase::Completed)
        ) | (Some(Observed::Composition), Some(Phase::Completed))
    )
}

#[cfg(exact_native)]
pub(super) enum DraftEdit {
    Protect(PrivateText),
    Replace(PrivateText, u32, u32),
    Keep,
}

#[cfg(exact_native)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PrivateText {
    Slot(SlotsId),
    Field(u32, u32),
    // A later Change carries the starting bytes of this editor only.
    Original(u32, u32),
}

pub(super) struct Receiver {
    #[cfg(exact_geometry_observers)]
    pub readings: input::observations::Readings,
    pub(super) epoch: reply_authority::ReplyEpoch,
    pub captured: bool,
    #[cfg(exact_dispatch_receipt)]
    pub dispatched: Verdict,
    #[cfg(all(exact_native, exact_canvas_pans))]
    pub pan: Option<(Target, exact_core::SlotId)>,
    pub refused: Vec<u64>,
    #[cfg(all(test, debug_assertions, exact_native))]
    pub held_visits: usize,
    #[cfg(exact_native)]
    held_text: bool,
    #[cfg(exact_native)]
    readonly_completion: Option<u64>,
    #[cfg(exact_native)]
    pub(super) menu_request: u64,
    #[cfg(exact_native)]
    pub(super) private_drafts: std::collections::BTreeSet<PrivateText>,
    #[cfg(exact_native)]
    composing: std::collections::BTreeMap<u32, (u32, u32, Option<String>)>,
}
impl Receiver {
    pub(super) fn refused(&self, revision: u64) -> bool {
        self.refused.binary_search(&revision).is_ok()
    }

    pub fn new(epoch: reply_authority::ReplyEpoch) -> Self {
        Self {
            #[cfg(exact_geometry_observers)]
            readings: Default::default(),
            epoch,
            captured: false,
            #[cfg(exact_dispatch_receipt)]
            dispatched: Verdict::Idle,
            #[cfg(all(exact_native, exact_canvas_pans))]
            pan: None,
            refused: Vec::new(),
            #[cfg(all(test, debug_assertions, exact_native))]
            held_visits: 0,
            #[cfg(exact_native)]
            held_text: false,
            #[cfg(exact_native)]
            readonly_completion: None,
            #[cfg(exact_native)]
            menu_request: 0,
            #[cfg(exact_native)]
            private_drafts: Default::default(),
            #[cfg(exact_native)]
            composing: Default::default(),
        }
    }
    #[cfg(exact_native)]
    /// Compare tables while text is held and once more to release the last overlay.
    pub fn needs_text_comparison(&self) -> bool {
        self.held_text || !self.composing.is_empty()
    }
    /// Prepare the displayed strings and identify retired mounts. Retire them only
    /// after the publisher accepts these tables.
    #[cfg(exact_native)]
    pub fn hold_text<const DATA: bool, const SELECT: u32>(
        &mut self,
        tables: &mut alloc::borrow::Cow<'_, exact_scene::Tables>,
        numbers: &exact_core::scene_names::NodeNumbers,
        session: &Session<DATA, SELECT>,
    ) -> Vec<u32> {
        let mut retired = Vec::new();
        for (&node, (generation, _, text)) in &self.composing {
            #[cfg(all(test, debug_assertions))]
            {
                self.held_visits += 1;
            }
            if session.shown_target(numbers, node, *generation).is_none() {
                retired.push(node);
            } else if let Some(text) = text {
                publication::insert(&mut tables.to_mut().sides, Text::new(node), text.clone());
            } else {
                tables.to_mut().sides.texts.remove(&u64::from(node));
            }
        }
        retired
    }
    #[cfg(exact_native)]
    pub fn retire(&mut self, retired: Vec<u32>) {
        for node in retired {
            self.composing.remove(&node);
        }
        self.held_text = !self.composing.is_empty();
    }
}

#[cfg(exact_native)]
pub(super) fn text_record<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    site: exact_core_plan::Site,
    mut text: Text,
) -> Text {
    if sites.selectable_paragraphs
        && site.node_type == NodeType::Text as u8
        && site.declaration != exact_core_plan::lists::VIEW
    {
        text.selectable =
            exact_core_plan::selectable_text::<SELECT>(&sites.plan, NodesId(site.declaration))
                as u32;
    }
    text
}

#[cfg(exact_native)]
fn value_code<'a>(
    plan: &'a Plan,
    node: &exact_plan::NodesRow,
) -> Option<exact_plan::CodeSlice<'a>> {
    node.bindings
        .iter()
        .map(|id| plan.binding(id))
        .find(|b| b.kind == BindingKind::Prop && b.id == PropId::Value as u16)
        .map(|b| plan.code_at(b.expr))
}

#[cfg(exact_native)]
pub(super) fn native_flags<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    core: &exact_core::CoreSession,
    site: exact_core_plan::Site,
    row: &exact_core::scene_delta::TextNode,
    mut flags: u32,
) -> (u32, [u32; 3]) {
    let mut preview = [0; 3];
    if site.declaration == exact_core_plan::lists::VIEW {
        return (flags, preview);
    }
    let plan = &sites.plan;
    let node = plan.node(NodesId(site.declaration));
    let field = sites.field_policy && flags & flag::EDITABLE != 0;
    if field {
        if sites.focus_bubbles {
            core.reader().ancestor(row.id, |slot| {
                if let Some((_, site)) = sites
                    .site(core, slot)
                    .filter(|(_, s)| s.declaration != exact_core_plan::lists::VIEW)
                {
                    for handler in sites.plan.node(NodesId(site.declaration)).handlers.iter() {
                        flags |= match sites.plan.handler(handler).event {
                            EventKind::Focusin => flag::FIELDFOCUS,
                            EventKind::Focusout => flag::FIELDBLUR,
                            _ => 0,
                        };
                    }
                }
                let both = flag::FIELDFOCUS | flag::FIELDBLUR;
                flags & both == both
            });
        }
        flags |= flag::FIELDPOLICY;
        if let Some(code) = value_code(plan, &node) {
            flags |= if exact_plan::is_literal(plan, &code) {
                flag::FIELDLITERAL
            } else {
                flag::FIELDCOMPUTED
            };
        }
        flags |= match row.properties.flag(PropId::Editable as u16) {
            None => 0,
            Some(true) => flag::FIELDEDITABLE,
            Some(false) => flag::FIELDREADONLY,
        };
    }
    let submit = field && sites.submit && site.node_type == NodeType::TextInput as u8;
    #[cfg(exact_host_appkit)]
    if exact_core_plan::suppress_focus_ring::<SELECT>(plan, &node) {
        flags |= flag::SUPPRESSFOCUSRING;
    }
    // Emit `FIELDKEY`, `FIELDFOCUS`, and `FIELDBLUR` for any node declaring those handlers
    // (not only `EDITABLE` fields) so desktop/native hosts can dispatch shortcuts and
    // focus/blur on buttons, controls, and containers (`LLP 1258.001` D3).
    for id in node.handlers.iter() {
        match plan.handler(id).event {
            EventKind::Press
                if site.node_type == NodeType::View as u8
                    || site.node_type == NodeType::Text as u8 =>
            {
                flags |= flag::PRESSABLE | flag::FOCUSABLE;
            }
            EventKind::Hover if sites.hover => flags |= flag::NATIVEHOVER,
            EventKind::Dragenter => preview[0] = 1,
            EventKind::Dragover => preview[1] = 1,
            EventKind::Dragleave => preview[2] = 1,
            #[cfg(exact_host_appkit)]
            EventKind::Contextmenu => flags |= flag::NATIVECONTEXTMENU,
            #[cfg(any(exact_host_appkit, exact_key_routes))]
            EventKind::Keycapture => flags |= flag::FIELDKEY | flag::KEYCAPTURE,
            EventKind::Input if field => flags |= flag::FIELDINPUT,
            EventKind::Change if field => flags |= flag::FIELDCHANGE,
            EventKind::Submit if submit => flags |= flag::FIELDSUBMIT,
            EventKind::Key => flags |= flag::FIELDKEY,
            EventKind::Focus => flags |= flag::FIELDFOCUS,
            EventKind::Blur => flags |= flag::FIELDBLUR,
            _ => {}
        }
    }
    (flags, preview)
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> ShownInputs
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    fn shown_identity(&mut self) -> ShownIdentity {
        self.receiver.captured = true;
        ShownIdentity {
            construction: self.receiver.epoch.construction(self.view.scene.session()),
        }
    }
    fn post_shown(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: impl Into<ShownInput>,
    ) -> Verdict {
        let timing = (None, clock_arm::PostedOrder::Arrival);
        self.queue_shown(identity, revision, generation, input.into(), timing)
    }
}
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    pub(super) fn drain(&mut self) {
        // While the companion owns the next turn, leave later posts queued. The caller can still resize or query.
        #[cfg(not(exact_core_no_std))]
        if self.timing.arm.has_parked() {
            self.sync_auth_fence();
            return;
        }
        while self.run_drained() != Verdict::Idle {}
    }

    /// Only the latest context menu can still own a deferred native provider.
    #[cfg(exact_native)]
    pub fn take_menu_delivery(&mut self, request: u64) -> bool {
        if request == 0 || self.receiver.menu_request != request {
            return false;
        }
        self.receiver.menu_request = 0;
        true
    }

    /// Android settles pending scene work before it retries an image callback. A
    /// projection may complete without a visible change or a new revision.
    #[cfg(exact_canvas_image_events)]
    pub fn image_scene_pending(&self) -> bool {
        // Closing a sheet can remove image demand without changing the core scene.
        #[cfg(all(exact_native, exact_dialogs, not(exact_core_no_std)))]
        if self.has_pending_dialog_commands() {
            return true;
        }
        self.session
            .as_ref()
            .is_some_and(|session| self.view.status.has_scene(session.core()))
    }

    /// Wake and scroll reports settle the loader after each queued input.
    pub fn run_drained(&mut self) -> Verdict {
        let mut delivered = false;
        let verdict = self.run_with_delivery(&mut delivered);
        self.retain_drained_activation(delivered, false);
        verdict
    }

    /// Only the image companion can validate a press outside the shown envelope.
    pub fn retain_drained_activation(&mut self, _delivered: bool, _mapped_press: bool) {
        #[cfg(all(feature = "app-modules", not(exact_core_no_std)))]
        if _delivered && DATA && !self.plan.modules.is_empty() {
            let Some(turn) = self.log.turns.last() else {
                return;
            };
            let gesture = match &turn.cause {
                Cause::Event(Event::Press { .. }) => _mapped_press,
                Cause::Event(input) => self.receiver.captured && activation_input(input),
                _ => false,
            };
            if gesture {
                self.calls.drained.extend(&turn.released);
            }
        }
    }

    // A disabled or covered native view still contributes to layout. Its
    // measurement belongs to this mount, independently of input eligibility.
    #[cfg(exact_native)]
    pub(super) fn dispatch_native_size(
        &mut self,
        target: Target,
        request: u64,
        value: &str,
    ) -> Verdict {
        if request != 0 || value.len() > 64 {
            return Verdict::AppRefused;
        }
        let Some((width, height)) = value
            .split_once(',')
            .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
        else {
            return Verdict::AppRefused;
        };
        let size = if width == 0. && height == 0. {
            None
        } else if width.is_finite() && height.is_finite() && width > 0. && height > 0. {
            Some((width, height))
        } else {
            return Verdict::AppRefused;
        };
        let Some(id) = self.displayed(target, |scene, t| {
            t.revision != 0
                && t.revision == scene.header.revision
                && scene.item(t.node).is_some_and(|item| {
                    item.node.generation == t.generation
                        && item.node.kind == Kind::NativeView as u32
                })
        }) else {
            return Verdict::Dropped;
        };
        let Some(session) = self.session.as_mut() else {
            return Verdict::Ended;
        };
        if session.set_intrinsic_size(id, size).is_err() {
            return Verdict::AppRefused;
        }
        self.view.status.changed(false);
        Verdict::Accepted
    }

    /// Live node slot for native callback dispatch after target validation (or in legacy mode).
    #[cfg(any(exact_native, feature = "typed-drag", feature = "form-controls"))]
    pub(super) fn live_native_slot(
        &self,
        target: Target,
        check_disabled: bool,
    ) -> Option<exact_core::SlotId> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, target.node, target.generation)?;
        let reader = session.reader();
        if check_disabled && self.view.slot_disabled(&reader, id) {
            return None;
        }
        if self.view.slot_inert(&reader, id) {
            return None;
        }
        Some(id)
    }

    // A native responder can report an unobserved transition. A shown
    // field action must reach a listener to count as an accepted edit.
    pub(super) fn dispatch_focus(
        &mut self,
        id: exact_core::SlotId,
        entering: bool,
        writes: &mut Vec<Write>,
        mut verdict: Verdict,
    ) -> Verdict {
        let route = match self.focus_route(id, entering) {
            Ok(route) => route,
            Err(verdict) => return verdict,
        };
        for (slot, kind, payload) in route {
            if !self.focus_listener_live(slot) {
                continue;
            }
            verdict = self.deliver_action(slot, kind, payload, writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
        }
        verdict
    }

    pub(super) fn focus_listener_live(&self, slot: exact_core::SlotId) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.reader().get(slot).is_some())
    }

    pub(super) fn focus_route(
        &self,
        id: exact_core::SlotId,
        entering: bool,
    ) -> Result<impl Iterator<Item = (exact_core::SlotId, EventKind, Option<Value>)>, Verdict> {
        use exact_core::scene_delta::StringProperty;
        let (direct, bubble) = focus_events(entering);
        let session = self.session.as_ref().expect("mounted focus target");
        let mut route = Vec::new();
        // Capture the original path and id before a direct handler can edit the tree.
        if self.view.sites.focus_bubbles {
            session.reader().ancestor(id, |slot| {
                if let Some(handler) = session.handler_row(slot, bubble) {
                    route.push((
                        slot,
                        handler.args.len < self.plan.action(handler.action).params.len,
                    ));
                }
                false
            });
        }
        let mut record = None;
        if route.iter().any(|(_, wants)| *wants) {
            let Some(row) = session.reader().get(id) else {
                return Err(Verdict::Dropped);
            };
            let Ok(name) = row.properties.owned(StringProperty::Id) else {
                return Err(Verdict::AppRefused);
            };
            let target = Value::str(name.as_deref().unwrap_or(""));
            record = Some(Value::record(vec![target, Value::Option(None)]));
        }
        let first = session.handler(id, direct).map(|_| (id, direct, None));
        Ok(first
            .into_iter()
            .chain(route.into_iter().map(move |(slot, wants)| {
                let payload = if wants { record.clone() } else { None };
                (slot, bubble, payload)
            })))
    }

    // A single shown event keeps password masking and worker completion tied to
    // the focused field, even when only its parent listens.
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub(super) fn dispatch_routed_key(
        &mut self,
        target: Target,
        id: exact_core::SlotId,
        event: (String, Value),
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted key target");
        let reader = session.reader();
        let mut capture = Vec::new();
        let mut bubble = Vec::new();
        let mut listen = true;
        reader.ancestor(id, |slot| {
            if self.view.sites.key_capture
                && session.handler(slot, EventKind::Keycapture).is_some()
                && !self.view.slot_disabled(&reader, slot)
            {
                capture.push((slot, EventKind::Keycapture));
            }
            if listen {
                if let Some(action) = session.handler(slot, EventKind::Key) {
                    if !self.view.slot_disabled(&reader, slot) {
                        bubble.push((slot, EventKind::Key));
                        listen = self.view.sites.bubbling_keys.contains(&action);
                        if !listen && !self.view.sites.key_capture {
                            return true;
                        }
                    }
                }
            }
            #[cfg(not(exact_core_no_std))]
            if self
                .view
                .numbers
                .held(slot)
                .is_some_and(|n| self.view.dialogs.presented.contains(&n))
            {
                return true;
            }
            self.view.is_active_modal_slot(Some(&reader), slot)
        });
        if capture.is_empty() && bubble.first().map(|entry| entry.0) != Some(id) {
            return Verdict::Dropped;
        }
        let mut route = capture.into_iter().rev().chain(bubble).peekable();
        while let Some((slot, kind)) = route.next() {
            if route.peek().is_none() {
                return self.deliver_key(slot, kind, event, writes);
            }
            let verdict = self.deliver_key(slot, kind, event.clone(), writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
            // Closing a palette can retire or disable the original field.
            if self.live_native_slot(target, true) != Some(id)
                || self.session.as_ref().is_some_and(|s| s.stopped_key())
            {
                return Verdict::Accepted;
            }
        }
        Verdict::Accepted
    }

    /// Sync any pending auth fence, validate `target` against live session state (including
    /// unpublished dirty mutations on routed and unrouted plans), and return the authoritative
    /// external `href` destination if present.
    #[cfg(exact_native)]
    pub fn live_external_href(&mut self, target: Target) -> ExternalHrefOutcome {
        if self.sync_auth_fence() {
            return ExternalHrefOutcome::Blocked;
        }
        let Some(id) = self.displayed(target, exact_scene::Snapshot::accepts_target) else {
            return ExternalHrefOutcome::Blocked;
        };
        let Some(session) = self.session.as_ref() else {
            return ExternalHrefOutcome::Blocked;
        };
        let reader = session.reader();
        if self.view.slot_disabled(&reader, id)
            || self.view.slot_inert(&reader, id)
            || reader
                .extended(id)
                .is_some_and(|ext| ext.interactive == Some(false))
        {
            return ExternalHrefOutcome::Blocked;
        }
        let Some(row) = reader.get(id) else {
            return ExternalHrefOutcome::Blocked;
        };
        if let Some(dest) = row
            .properties
            .owned(exact_core::scene_delta::StringProperty::Href)
            .ok()
            .flatten()
            .filter(|s| !s.is_empty())
        {
            if !dest.starts_with('/') || dest.starts_with("//") {
                return ExternalHrefOutcome::External(dest);
            }
        }
        ExternalHrefOutcome::NotExternal
    }

    /// Whether this construction needs a host presenter for the refresh table.
    #[cfg(exact_native)]
    pub fn uses_refresh(&self) -> bool {
        self.view.sites.refresh
    }

    #[cfg(exact_native)]
    pub(super) fn native_receiver(&self, kind: NativeEvent) -> bool {
        match kind {
            NativeEvent::Key => self.view.key_receiver_installed,
            NativeEvent::HoverEnter | NativeEvent::HoverLeave => self.view.sites.hover,
            _ => true,
        }
    }

    #[cfg(exact_native)]
    pub(super) fn native_payload(
        &self,
        kind: NativeEvent,
        request: u64,
        value: &str,
        target: Option<Target>,
    ) -> Option<Verdict> {
        if kind == NativeEvent::Key && value.len() > MAX_NATIVE_KEY_BYTES {
            return Some(Verdict::AppRefused);
        }
        if !matches!(kind, NativeEvent::Refresh | NativeEvent::ScrollDragStart) {
            return None;
        }
        if request != 0 || !value.is_empty() {
            return Some(Verdict::AppRefused);
        }
        let revision = target?.revision;
        let held = self.view.scene.snapshot().header.revision;
        (revision == 0 || (held != 0 && revision > held)).then_some(Verdict::Dropped)
    }

    #[cfg(exact_native)]
    pub(super) fn dispatch_scroll_action(
        &mut self,
        target: Target,
        event: EventKind,
        request: u64,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if let Some(verdict) =
            self.native_payload(NativeEvent::Refresh, request, value, Some(target))
        {
            return verdict;
        }
        let Some(id) = self.live_native_slot(target, true) else {
            return Verdict::Dropped;
        };
        let accepts = self.session.as_ref().is_some_and(|s| {
            let site = self.view.sites.site(s.core(), id);
            site.is_some_and(|(kind, _)| kind == Kind::Scroll)
                && s.handler(id, event).is_some()
                // The previous turn may already have set busy while its revision is withheld.
                && (event != EventKind::Refresh || s.reader().get(id).is_some_and(|row| {
                    row.properties.flag(PropId::Refreshing as u16) != Some(true)
                }))
        });
        if !accepts {
            return Verdict::Dropped;
        }
        self.deliver_action(id, event, None, writes)
    }

    #[cfg(exact_native)]
    fn edit_text(input: &Event) -> Option<&str> {
        match input {
            Event::Text { text, .. } => Some(text),
            Event::Observed { record, value } => {
                exact_engine_api::observation_text(*record, value).ok()
            }
            _ => None,
        }
    }

    // A direct root binding outlives its editor. Component-local bindings and
    // unbound controls have no shared slot and stay scoped to the live mount.
    #[cfg(exact_native)]
    fn draft_slot(&self, node: u32, generation: u32) -> Option<SlotsId> {
        let session = self.session.as_ref()?;
        let id = session.shown_target(&self.view.numbers, node, generation)?;
        let (Kind::Field, site) = self.view.sites.site(session.core(), id)? else {
            return None;
        };
        let code = value_code(&self.plan, &self.plan.node(NodesId(site.declaration)))?;
        let slot = SlotsId(exact_core_plan::direct(&code, Opcode::LoadSlot)?);
        session.slot(slot).map(|_| slot)
    }

    #[cfg(exact_native)]
    fn field_matches_edit(&self, owner: PrivateText, input: &Event) -> Option<bool> {
        use exact_core::scene_delta::StringProperty;
        let text = Self::edit_text(input)?;
        let session = self.session.as_ref()?;
        match owner {
            PrivateText::Slot(slot) => Some(session.slot(slot)?.as_str()? == text),
            PrivateText::Field(node, generation) | PrivateText::Original(node, generation) => {
                let id = session.shown_target(&self.view.numbers, node, generation)?;
                let row = session.reader().get(id)?;
                Some(row.properties.string(StringProperty::Value)? == text)
            }
        }
    }

    #[cfg(exact_native)]
    pub(super) fn completes_value(input: &Event) -> bool {
        matches!(input, Event::Observed { record, .. }
            if record.kind == exact_scene::Observed::Value as u32
                && record.phase == exact_scene::Phase::Completed as u32)
    }

    #[cfg(exact_native)]
    pub(super) fn draft_edit(&self, input: &Event, secure: bool) -> Option<DraftEdit> {
        use PrivateText::*;
        let private = &self.receiver.private_drafts;
        if !secure && private.is_empty() {
            return None;
        }
        let (node, generation, edit) = match input {
            Event::Text { node, .. } | Event::Paste { node, .. } => {
                (*node, self.node_generation(*node)?, true)
            }
            // Composition and cancellation can carry the draft without committing it.
            Event::Observed { record, .. } => {
                (record.node, record.node_generation, field_edit(record))
            }
            Event::Submit { target } | Event::Native { target, .. } => {
                (target.node, target.generation, false)
            }
            _ => return None,
        };
        let slot = self.draft_slot(node, generation);
        let owner = slot.map_or(Field(node, generation), Slot);
        let original = edit && private.contains(&Original(node, generation));
        if secure && edit {
            Some(DraftEdit::Protect(owner))
        } else if !original && !private.contains(&owner) {
            None
        } else if original || edit && self.field_matches_edit(owner, input) == Some(false) {
            Some(DraftEdit::Replace(owner, node, generation))
        } else {
            Some(DraftEdit::Keep)
        }
    }

    #[cfg(exact_native)]
    pub(super) fn record_protected_input(
        &mut self,
        edit: Option<DraftEdit>,
        input: &Event,
        _writes: &[Write],
    ) {
        use PrivateText::*;
        let mut _public = None;
        match edit {
            // Accepting an edit does not mean the handler kept the proposed text.
            Some(DraftEdit::Replace(owner, node, generation)) => {
                let original = Original(node, generation);
                self.receiver.private_drafts.remove(&original);
                if self.field_matches_edit(owner, input) == Some(true) {
                    self.receiver.private_drafts.remove(&owner);
                    if !Self::completes_value(input) && self.has_change_reader(node) {
                        self.receiver.private_drafts.insert(original);
                    }
                    _public = Self::edit_text(input);
                } else {
                    self.receiver.private_drafts.insert(owner);
                }
            }
            Some(DraftEdit::Protect(owner)) => {
                self.receiver.private_drafts.insert(owner);
            }
            _ => {}
        }
        #[cfg(all(feature = "development", not(exact_core_product)))]
        self.protect_history(_writes, _public);
    }

    fn check_shown_identity(&self, identity: &ShownIdentity) -> Result<(), Verdict> {
        self.receiver.epoch.check_construction(
            self.view.scene.session(),
            &identity.construction,
            |_| true,
        )?;
        self.receiver
            .captured
            .then_some(())
            .ok_or(Verdict::StaleGeneration)
    }

    // Companions supply a published target. A queued callback checks its
    // receiver when dequeued, after earlier inputs have run.
    #[cfg(exact_native)]
    fn refuse_shown(&self, input: &Event, published: Option<Target>) -> Option<Verdict> {
        let expected = match input {
            Event::Submit { .. } if !self.view.sites.submit => return Some(Verdict::AppRefused),
            Event::Submit { target } => target,
            Event::Native {
                target,
                kind,
                request,
                value,
            } => {
                if published.is_some() && !self.native_receiver(*kind) {
                    return Some(Verdict::AppRefused);
                }
                if let Some(v) = self.native_payload(*kind, *request, value, published) {
                    return Some(v);
                }
                if !matches!(kind, NativeEvent::Refresh | NativeEvent::ScrollDragStart) {
                    return None;
                }
                target
            }
            _ => return None,
        };
        published
            .is_some_and(|t| t != *expected)
            .then_some(Verdict::Dropped)
    }

    /// Dispatch an input already checked against a companion scene publisher.
    pub fn dispatch_published_shown(
        &mut self,
        identity: ShownIdentity,
        target: exact_scene::Target,
        event: Event,
        accepts: impl FnOnce(&Self, exact_scene::Target) -> bool,
    ) -> Verdict {
        if let Err(v) = self.check_shown_identity(&identity) {
            return v;
        }
        if !self.queue.is_empty() {
            return Verdict::OutOfOrder;
        }
        if matches!(event, Event::Shown { .. }) {
            return Verdict::Dropped;
        }
        #[cfg(exact_native)]
        if let Some(v) = self.refuse_shown(&event, Some(target)) {
            return v;
        }
        if !accepts(self, target) {
            return Verdict::Dropped;
        }
        match self.enqueue(event, false, true) {
            Verdict::Queued => self.run(),
            other => other,
        }
    }

    pub(super) fn input_capture(&self, _event: &Event, captured: bool) -> Capture {
        if !captured {
            return Capture::Plain;
        }
        match _event {
            // A later unlock must not turn a read-only Return into a text edit.
            #[cfg(exact_native)]
            Event::Observed { record, .. }
                if record.revision != self.view.scene.snapshot().header.revision =>
            {
                Capture::Plain
            }
            #[cfg(exact_native)]
            Event::Observed { record, .. } => match self.completion_editable(record) {
                Some(true) => Capture::Shown,
                Some(false) => Capture::ReadOnly,
                None => Capture::Plain,
            },
            #[cfg(exact_native)]
            Event::Shown { revision, .. } if self.receiver.refused(*revision) => Capture::Blocked,
            // Only a live control can finish after a timer or earlier edit disables it.
            #[cfg(exact_native)]
            Event::Shown { input, .. } => match input.as_ref() {
                Event::Native { target, kind, .. } if input::finishes_control(*kind) => self
                    .navigable(*target, *kind, false)
                    .map_or(Capture::Blocked, |_| Capture::Finish),
                _ => Capture::Shown,
            },
            _ => Capture::Shown,
        }
    }

    // A revealed field can be live while the host still displays the password
    // editor. If its issuing policy has retired, keep the callback private.
    #[cfg(exact_native)]
    pub(super) fn private_at_capture(&self, event: &Event) -> bool {
        let (revision, node) = match event {
            Event::Shown {
                revision, input, ..
            } => match input.as_ref() {
                Event::Text { node, .. } => (*revision, *node),
                Event::Submit { target } => (target.revision, target.node),
                Event::Native { target, .. } if self.field_target(*target) => {
                    (target.revision, target.node)
                }
                _ => return false,
            },
            Event::Observed { record, .. } if input::carries_text(record) => {
                let target = Target::new(record.revision, record.node, record.node_generation);
                if !self.field_target(target) {
                    return false;
                }
                (target.revision, target.node)
            }
            _ => return false,
        };
        self.view
            .scene
            .row_at::<exact_scene::FieldHints>(revision, node)
            .is_none_or(|(field, _)| field.secure != 0)
    }

    pub(super) fn queue_shown(
        &mut self,
        identity: ShownIdentity,
        revision: u64,
        generation: u32,
        input: ShownInput,
        (arrival, order): (Option<Arrival>, clock_arm::PostedOrder),
    ) -> Verdict {
        if let Err(v) = self.check_shown_identity(&identity) {
            return v;
        }
        let (input, secure) = input.into_parts();
        #[cfg(exact_native)]
        if let Some(v) = self.refuse_shown(&input, None) {
            return v;
        }
        let event = match input {
            Event::Observed { record, .. } => {
                if record.kind != exact_scene::Observed::Composition as u32 {
                    return Verdict::AppRefused;
                }
                if record.revision != revision || record.node_generation != generation {
                    return Verdict::Dropped;
                }
                input
            }
            event => Event::Shown {
                revision,
                generation,
                input: Box::new(event),
            },
        };
        self.push_input(event, secure, true, arrival, order)
    }

    pub(super) fn admit_shown_input(
        &mut self,
        event: Event,
        captured: bool,
    ) -> Result<Event, Verdict> {
        if matches!(event, Event::Field { .. }) {
            return Err(Verdict::AppRefused);
        }
        if !captured {
            match &event {
                Event::Shown { .. } if self.receiver.captured => return Err(Verdict::WrongSession),
                #[cfg(all(exact_native, exact_geometry_observers))]
                Event::Shown { input, .. }
                    if matches!(
                        input.as_ref(),
                        Event::Native {
                            kind: NativeEvent::Resize | NativeEvent::Intersect,
                            ..
                        }
                    ) => {}
                Event::Shown { input, .. } if matches!(input.as_ref(), Event::Field { .. }) => {
                    return Err(Verdict::Dropped)
                }
                #[cfg(exact_native)]
                Event::Native { .. } if self.receiver.captured => {
                    return Err(Verdict::WrongSession)
                }
                #[cfg(exact_native)]
                Event::Submit { .. } => return Err(Verdict::AppRefused),
                #[cfg(exact_native)]
                Event::Native { target, kind, .. }
                    if matches!(kind, NativeEvent::Refresh | NativeEvent::ScrollDragStart)
                        && self.navigable(*target, *kind, false).is_none() =>
                {
                    return Err(Verdict::Dropped)
                }
                _ => return Ok(event),
            }
        }
        #[cfg(exact_native)]
        if let Event::Shown {
            revision,
            generation,
            mut input,
        } = event
        {
            let (target, native_kind) = match input.as_mut() {
                Event::Submit { target } if self.view.sites.submit => (*target, None),
                Event::Native { target, kind, .. } if self.native_receiver(*kind) => {
                    (*target, Some(kind))
                }
                Event::Submit { .. } | Event::Native { .. } => return Err(Verdict::AppRefused),
                _ => {
                    return Ok(Event::Shown {
                        revision,
                        generation,
                        input,
                    })
                }
            };
            if (revision, generation) != (target.revision, target.generation) {
                return Err(Verdict::Dropped);
            }
            // A disabled preview can only be cleaned up, even if a timer enables it again.
            if let Some(kind @ NativeEvent::LocalDropPreviewed) = native_kind {
                if self.navigable(target, *kind, false).is_none() {
                    *kind = NativeEvent::LocalLeave;
                }
            }
            return Ok(*input);
        }
        Ok(event)
    }

    // A valid callback still orders due work when a previous input retired its target.
    #[cfg(exact_native)]
    pub(super) fn resolve_native_target(
        &self,
        event: &mut Event,
        shown: bool,
        capture: Capture,
    ) -> bool {
        if capture == Capture::Blocked {
            return false;
        }
        match event {
            Event::Native {
                target,
                kind,
                request: _request,
                ..
            } if shown || matches!(kind, NativeEvent::Refresh | NativeEvent::ScrollDragStart) => {
                // Measurements validate the published site at delivery. They need no input target.
                #[cfg(exact_geometry_observers)]
                if matches!(kind, NativeEvent::Resize | NativeEvent::Intersect) {
                    return true;
                }
                if *kind == NativeEvent::IntrinsicSize
                    || self
                        .navigable(*target, *kind, capture == Capture::Finish)
                        .is_some()
                {
                    return true;
                }
                #[cfg(exact_canvas_pans)]
                if *_request == 0 && self.finishing_pan(*target, *kind).is_some() {
                    return true;
                }
                if *kind == NativeEvent::LocalDropPreviewed {
                    *kind = NativeEvent::LocalLeave;
                    return self.navigable(*target, *kind, false).is_some();
                }
                false
            }
            _ => true,
        }
    }

    #[cfg(exact_native)]
    pub(super) fn completion_editable(&self, record: &Observation) -> Option<bool> {
        let target = Target::new(record.revision, record.node, record.node_generation);
        let scene = self.view.scene.snapshot();
        if record.revision == 0
            || self.receiver.refused(record.revision)
            || !self.has_change_reader(record.node)
            || !scene.accepts_target(&target)
        {
            return None;
        }
        let slot = self.live_native_slot(target, true)?;
        let flags = scene.item(record.node)?.node.flags;
        let reader = self.session.as_ref()?.reader();
        let readonly = flags & flag::FIELDREADONLY != 0 || self.view.slot_readonly(&reader, slot);
        (flags & flag::EDITABLE != 0).then_some(!readonly)
    }

    /// UIKit runs one completion at a time. Later turns can change the field again
    /// before the host reads that completion's result.
    #[cfg(exact_native)]
    pub fn readonly_completion(&self, turn: u64) -> bool {
        self.receiver.readonly_completion == Some(turn)
    }

    #[cfg(exact_native)]
    pub(super) fn has_change_reader(&self, node: u32) -> bool {
        self.view.scene.snapshot().item(node).is_some_and(|item| {
            item.node.kind == exact_scene::Kind::Field as u32
                && item.node.flags & flag::FIELDCHANGE != 0
        })
    }

    #[cfg(exact_native)]
    pub(super) fn field_observation(
        &mut self,
        record: Observation,
        phase: exact_scene::Phase,
        capture: Capture,
        text: &str,
        value: &[u8],
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_scene::{Observed, Phase};
        let target = Target::new(record.revision, record.node, record.node_generation);
        let composition = record.kind == Observed::Composition as u32;
        let terminal = matches!(phase, Phase::Completed | Phase::Cancelled);
        let same = self
            .receiver
            .composing
            .get(&record.node)
            .map(|(g, i, _)| (*g, *i) == (target.generation, record.interaction));
        let Some(id) = self.displayed(target, exact_scene::Snapshot::accepts_target) else {
            if composition
                && terminal
                && same == Some(true)
                && self.view.scene.snapshot().inert(record.node)
            {
                self.receiver.composing.remove(&record.node);
                self.view.status.changed(true);
            }
            return Verdict::Dropped;
        };
        if same == Some(false) {
            return Verdict::Dropped;
        }
        if composition && !terminal {
            self.receiver
                .composing
                .entry(record.node)
                .or_insert_with(|| {
                    let row = self.view.scene.snapshot().row::<Text>(record.node);
                    let held = row.map(|(_, value)| value.clone());
                    (target.generation, record.interaction, held)
                });
            return Verdict::Accepted;
        }
        if composition && self.receiver.composing.remove(&record.node).is_some() {
            self.view.status.changed(true);
        }
        if phase == Phase::Cancelled {
            return Verdict::Accepted;
        }
        // LLP 1172.015, completed values. The editor sends the original
        // bytes followed by the settled text. A completion is not another edit.
        if !composition && phase == Phase::Completed && self.has_change_reader(record.node) {
            // observation_text has already checked the offset and settled UTF-8.
            let (start, settled) = value.split_at(record.value_offset as usize);
            if settled.len() != text.len() || core::str::from_utf8(start).is_err() {
                return Verdict::Dropped;
            }
            match self.completion_editable(&record) {
                Some(true) if capture != Capture::ReadOnly => {}
                Some(_) if self.submit_slot(target, true).is_some() => {
                    self.receiver.readonly_completion = Some(self.recorded());
                    return Verdict::Dropped;
                }
                _ => return Verdict::Dropped,
            }
            if start == settled {
                return Verdict::Accepted;
            }
            return self.deliver_action(id, EventKind::Change, Some(Value::str(text)), writes);
        }
        self.dispatch(
            &mut Event::Text {
                node: record.node,
                text: text.into(),
            },
            Capture::Plain,
            writes,
        )
    }
    #[cfg(all(exact_native, not(exact_core_no_std)))]
    pub(super) fn submit_slot(&self, target: Target, shown: bool) -> Option<exact_core::SlotId> {
        // A companion validates its own published field. Both paths recheck the live
        // mount and handler after earlier edits and due timers.
        if shown {
            self.displayed(target, |scene, t| {
                scene.accepts_target(t) && scene.field_accepts_submit(t.node)
            })?;
        }
        let id = self.live_native_slot(target, true)?;
        self.session.as_ref()?.handler(id, EventKind::Submit)?;
        Some(id)
    }
}

#[cfg(all(test, any(exact_native, not(exact_core_product))))]
mod focus_tests;
