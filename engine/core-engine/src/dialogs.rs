//! Native dialog command carrier (`showModal` / `close`) on [`CoreEngine`].
//! Compiled only under `#[cfg(all(exact_native, not(exact_core_no_std)))]`.
use super::*;

#[derive(Default)]
pub(super) struct DialogState {
    pub(super) selected: bool,
    pending_ids: Vec<(DialogAction, String)>,
    pending: Vec<DialogCommand>,
    pub(super) in_flight: Option<(Acknowledgement, Vec<DialogCommand>)>,
    pub(super) presented: Vec<Node>,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) pan_interrupted: bool,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) invoker_shows: Vec<Node>,
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) live_request: Option<u64>,
}

impl DialogState {
    pub(super) fn clear_open(&mut self) {
        self.clear_commands();
        self.presented.clear();
    }

    pub(super) fn discard_replay(&mut self) -> bool {
        if self.selected {
            self.clear_commands();
        }
        self.selected
    }

    fn projected(&self) -> impl Iterator<Item = &DialogCommand> {
        self.in_flight.iter().flat_map(|(_, batch)| batch)
    }

    fn clear_commands(&mut self) {
        self.pending_ids.clear();
        self.pending.clear();
        self.in_flight = None;
        #[cfg(all(exact_canvas_pans, exact_dialogs))]
        {
            self.invoker_shows.clear();
            self.live_request = None;
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Select native dialog command presentation (`showModal` / `close`) when the plan uses it,
    /// and enable `navigationBack` guard dispatch whenever the plan declares back guards.
    pub fn select_dialog_commands(&mut self) -> Result<bool, String> {
        let required = exact_core_plan::dialog_commands_required(&self.plan);
        self.view.dialogs.selected = required;
        // An attached window has already selected its guards in attach_app.
        if self.window.app.is_none() {
            self.select_declared_back_guards();
        }
        self.enable_dialog_validation();
        Ok(required)
    }

    pub(super) fn select_declared_back_guards(&mut self) {
        if !self.view.sites.back_guards {
            self.view.sites.back_guards = exact_core_plan::back_guards_required(&self.plan);
        }
    }

    pub(super) fn sync_dialog_open(&mut self) {
        self.view.dialogs.clear_open();
        self.enable_dialog_validation();
    }

    fn enable_dialog_validation(&mut self) {
        if let (true, Some(session)) = (self.view.dialogs.selected, &mut self.session) {
            session.set_validate_dialog_commands(true);
        }
    }

    pub(super) fn collect_dialog_commands(&mut self) {
        let (true, Some(session)) = (self.view.dialogs.selected, &mut self.session) else {
            return;
        };
        let commands =
            session.drain_matching_commands(|name| matches!(name, "showModal" | "close"));
        for (name, args) in commands {
            if let Some(id) = args.first().and_then(exact_plan::Value::as_str) {
                let action = if name == "showModal" {
                    DialogAction::ShowModal
                } else {
                    DialogAction::Close
                };
                self.view.dialogs.pending_ids.push((action, id.to_owned()));
            }
        }
    }

    /// Prediction and publication must resolve IDs in the same order.
    fn dialog_targets(
        &self,
        numbers: &exact_core::scene_names::NodeNumbers,
    ) -> std::collections::BTreeMap<String, Node> {
        let mut targets = std::collections::BTreeMap::new();
        if let Some(session) = self
            .session
            .as_ref()
            .filter(|_| !self.view.dialogs.pending_ids.is_empty())
        {
            for (id, node, _) in self.command_targets(&session.reader(), numbers) {
                targets.insert(id, node);
            }
        }
        targets
    }

    fn named_dialogs<'a>(
        names: &'a [(DialogAction, String)],
        targets: std::collections::BTreeMap<String, Node>,
    ) -> impl Iterator<Item = DialogCommand> + 'a {
        names.iter().filter_map(move |&(action, ref name)| {
            let target = *targets.get(name)?;
            Some(DialogCommand { target, action })
        })
    }

    pub(super) fn resolve_dialog_commands(
        &mut self,
        staged: Option<&exact_core::scene_names::NodeNumbers>,
    ) {
        self.collect_dialog_commands();
        if !self.view.dialogs.selected || self.view.dialogs.pending_ids.is_empty() {
            return;
        }
        let targets = self.dialog_targets(staged.unwrap_or(&self.view.numbers));
        let names = core::mem::take(&mut self.view.dialogs.pending_ids);
        let commands = Self::named_dialogs(&names, targets);
        let dialogs = &mut self.view.dialogs;
        dialogs.pending.extend(commands);
        // The host reports its stack after acknowledgement. A close in this
        // batch already sees the effect of every preceding command.
        let mut open: std::collections::BTreeSet<_> = dialogs.presented.iter().copied().collect();
        dialogs.pending.retain(|command| {
            if command.action == DialogAction::Close {
                open.remove(&command.target)
            } else {
                open.insert(command.target);
                true
            }
        });
    }

    /// Resolve and take any queued native dialog commands for a companion publisher.
    pub fn take_companion_dialog_commands(&mut self) -> Vec<DialogCommand> {
        self.resolve_dialog_commands(None);
        core::mem::take(&mut self.view.dialogs.pending)
    }

    pub(super) fn pending_dialog_command_count(&self) -> usize {
        self.view.dialogs.pending_ids.len() + self.view.dialogs.pending.len()
    }

    pub(super) fn has_pending_dialog_commands(&self) -> bool {
        self.view.dialogs.selected && self.pending_dialog_command_count() != 0
    }

    pub(super) fn has_resolved_dialog_commands(&self) -> bool {
        self.view.dialogs.selected && !self.view.dialogs.pending.is_empty()
    }

    pub(super) fn bind_dialog_revision(&mut self, revision: Option<&Revision>) {
        if let Some(rev) = revision.filter(|_| self.view.dialogs.selected) {
            let h = rev.header;
            let ack = Acknowledgement::new(h.session, h.revision, h.generation);
            let commands = core::mem::take(&mut self.view.dialogs.pending);
            self.view.dialogs.in_flight = Some((ack, commands));
        }
    }

    /// Does the host need to acknowledge this revision to receive a dialog command?
    pub fn has_in_flight_dialog_commands(&self) -> bool {
        matches!(&self.view.dialogs.in_flight, Some((_, commands)) if !commands.is_empty())
    }

    /// A close followed by a reopen can leave both the final stack and mount unchanged.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn interrupt_dialog_pan(&mut self) {
        self.view.dialogs.pan_interrupted = self.receiver.pan.is_some();
    }

    /// A pending invoker uses the policy that will be projected after due work.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn check_live_request(&mut self, request: u64) {
        self.view.dialogs.live_request = Some(request);
    }

    /// If an earlier transition wins after due work, leave the request in the host
    /// queue. It must run in order when that transition is presented.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn take_waiting_request(&mut self) -> bool {
        self.view.dialogs.live_request.take().is_some()
    }

    /// The Android host supplies unprojected shows before a request or pan sample.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn set_pan_shows(&mut self, shows: &[Node]) {
        shows.clone_into(&mut self.view.dialogs.invoker_shows);
    }

    /// The host applies a projected show to the frozen snapshot, even when
    /// a later input has already changed the live target.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn dialog_can_open(&self, target: Node, projected: bool) -> bool {
        let eligible = |scene: &exact_scene::Snapshot| {
            scene
                .row::<exact_scene::Dialog>(target)
                .is_some_and(|(row, _)| row.commanded != 0)
                && !scene.inert(target)
        };
        if projected {
            eligible(self.view.scene.snapshot())
        } else {
            self.with_input_scene(eligible).unwrap_or(false)
        }
    }

    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub(super) fn dialog_interrupts_pan(&self, target: Target) -> bool {
        self.view.dialogs.pan_interrupted
            && self
                .finishing_pan(target, exact_scene::NativeEvent::PanRelease)
                .is_some()
            || self.dialog_transition_pending(false)
    }

    /// A redundant show before a deferred close must not replay after the close.
    /// Commit only the prefix whose ordering was checked, before cancel or close
    /// handlers can append a new show. Keep unresolved names for their own revision.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    pub fn begin_pan_request(&mut self, projected_only: bool) -> bool {
        if self.dialog_transition_pending(projected_only) {
            return false;
        }
        let d = &mut self.view.dialogs;
        let keep = |c: &DialogCommand| {
            c.action != DialogAction::ShowModal || !d.presented.contains(&c.target)
        };
        if let Some((_, commands)) = &mut d.in_flight {
            commands.retain(keep);
        }
        if !projected_only {
            d.pending.retain(keep);
            let targets = self.dialog_targets(&self.view.numbers);
            let d = &mut self.view.dialogs;
            d.pending_ids.retain(|(action, name)| {
                *action != DialogAction::ShowModal
                    || !targets
                        .get(name)
                        .is_some_and(|node| d.presented.contains(node))
            });
        }
        true
    }

    /// The first effective transition interrupts even if later commands restore the stack.
    /// A projected request follows only the commands in the same frozen revision.
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    fn dialog_transition_pending(&self, projected_only: bool) -> bool {
        let d = &self.view.dialogs;
        let changes = |c: DialogCommand, projected| {
            let open = d.presented.contains(&c.target);
            match c.action {
                DialogAction::ShowModal => !open && self.dialog_can_open(c.target, projected),
                _ => open,
            }
        };
        if d.projected().any(|&c| changes(c, true)) {
            return true;
        }
        if projected_only {
            return false;
        }
        let named = Self::named_dialogs(&d.pending_ids, self.dialog_targets(&self.view.numbers));
        d.pending
            .iter()
            .copied()
            .chain(named)
            .any(|c| changes(c, false))
            || d.invoker_shows
                .iter()
                .any(|&id| self.dialog_can_open(id, false))
    }

    /// True when an imperative `showModal` command is staged or in flight to the host.
    pub fn has_pending_dialog_show(&self) -> bool {
        let (d, s) = (&self.view.dialogs, DialogAction::ShowModal);
        d.pending_ids.iter().any(|(a, _)| *a == s)
            || d.projected().chain(&d.pending).any(|c| c.action == s)
    }

    /// True when `Event::Back` on the live stack top will intercept through an active back guard.
    pub fn back_top_is_guarded(&self) -> bool {
        self.view.sites.back_guards && self.find_active_back_guard().is_some()
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> DialogCommands
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    fn acknowledge_dialogs(
        &mut self,
        shown: Acknowledgement,
    ) -> Result<Vec<DialogCommand>, Verdict> {
        let verdict = self.acknowledge(shown);
        if verdict != Verdict::Accepted {
            return Err(verdict);
        }
        Ok(state::take_commands(
            &mut self.view.dialogs.in_flight,
            shown,
        ))
    }

    fn set_presented_dialogs(&mut self, open: &[Node]) {
        self.view.dialogs.presented = open.to_vec();
    }
}
