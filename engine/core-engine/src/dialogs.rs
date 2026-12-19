//! Native dialog and popover commands on [`CoreEngine`].
//! Compiled only under `#[cfg(all(exact_native, not(exact_core_no_std)))]`.
use super::*;

#[derive(Default)]
pub(super) struct DialogState {
    pub(super) selected: bool,
    // Canvas pans preview named dialog targets before the next scene walk.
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
    /// Select native dialog presentation when the plan uses it,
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
        self.view.sites.back_guards =
            self.view.sites.back_guards || exact_core_plan::back_guards_required(&self.plan);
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
        let Some(session) = self.session.as_mut().filter(|_| self.view.dialogs.selected) else {
            return;
        };
        let commands = session.drain_command_overloads(|name, argc| {
            name == "showModal"
                || (cfg!(exact_host_appkit) && matches!(name, "showPopover" | "hidePopover"))
                || (name == "close" && argc != 0)
        });
        if commands.is_empty() {
            return;
        }
        // For modal-only hosts, a newly mounted target may not have its
        // published node number until the scene walk.
        if !cfg!(exact_host_appkit) {
            let named = commands.into_iter().filter_map(|(name, args)| {
                let id = args.first()?.as_str()?;
                let action = if name == "showModal" {
                    DialogAction::ShowModal
                } else {
                    DialogAction::Close
                };
                Some((action, id.to_owned()))
            });
            self.view.dialogs.pending_ids.extend(named);
            return;
        }
        // AppKit popovers and sheets share an ordered batch. Pin both mounts
        // before a later input can reuse an authored name.
        let session = self.session.as_ref().expect("mounted dialog target");
        let (reader, style) = (session.reader(), session.style_reader());
        let mut by_id = std::collections::BTreeMap::new();
        for (name, node, slot) in self.command_targets(&reader, &self.view.numbers) {
            by_id.entry(name).or_insert((node, slot));
        }
        let resolve = |arg: &exact_plan::Value| {
            let &(node, slot) = by_id.get(arg.as_str()?)?;
            let row = || reader.get(slot).map(|row| row.mount_generation);
            Some((node, style.list_generation(slot).or_else(row)?))
        };
        use DialogAction::{Close, Hide, Show, ShowModal};
        let parsed = commands.into_iter().filter_map(|(name, args)| {
            let (target, generation) = resolve(args.first()?)?;
            let action = match name.as_str() {
                "showModal" => ShowModal,
                "showPopover" => Show,
                "hidePopover" => Hide,
                _ => Close,
            };
            let source = match (action, args.get(1)) {
                (Show, Some(arg)) if arg.as_str().is_some() => Some(resolve(arg)?),
                _ => None,
            };
            let popover =
                matches!(action, Show | Hide).then_some(PopoverTarget { generation, source });
            Some(DialogCommand {
                target,
                action,
                popover,
            })
        });
        self.view.dialogs.pending.extend(parsed);
    }

    /// Prediction and publication must resolve IDs in the same order.
    fn dialog_targets(&self) -> std::collections::BTreeMap<String, Node> {
        let mut targets = std::collections::BTreeMap::new();
        if let Some(session) = self
            .session
            .as_ref()
            .filter(|_| !self.view.dialogs.pending_ids.is_empty())
        {
            for (id, node, _) in self.command_targets(&session.reader(), &self.view.numbers) {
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
            Some(DialogCommand {
                target,
                action,
                popover: None,
            })
        })
    }

    pub(super) fn resolve_dialog_commands(&mut self) {
        use DialogAction::{Close, Hide, Show};
        self.collect_dialog_commands();
        if !self.has_pending_dialog_commands() {
            return;
        }
        if !self.view.dialogs.pending_ids.is_empty() {
            let targets = self.dialog_targets();
            let dialogs = &mut self.view.dialogs;
            let names = core::mem::take(&mut dialogs.pending_ids);
            dialogs.pending.extend(Self::named_dialogs(&names, targets));
        }
        let session = self.session.as_ref().expect("mounted dialog target");
        let live = |(node, g)| session.shown_target(&self.view.numbers, node, g).is_some();
        let scene = self.view.scene.snapshot();
        let is_sheet = |id| {
            cfg!(exact_host_appkit)
                && matches!(scene.row::<exact_scene::Dialog>(id), Some((r, _)) if r.kind == 1)
        };
        let dialogs = &mut self.view.dialogs;
        // Only the host can tell whether a named anchor is visible and attached.
        // Keep a distinct fallback until a window show or a confirmed presentation.
        let mut open: Vec<_> = dialogs.presented.iter().map(|&id| (id, None)).collect();
        dialogs.pending.retain(|command| {
            let id = command.target;
            let dead = |p: PopoverTarget| !live((id, p.generation)) || !p.source.is_none_or(live);
            if command.popover.is_some_and(dead) {
                return false;
            }
            let source = command.popover.and_then(|p| p.source);
            let pos = open.iter().position(|&(node, _)| node == id);
            match (command.action, pos) {
                (Close | Hide, None) => return false,
                (Show, Some(i)) if open[i].1.is_none() || open[i].1 == source => return false,
                (Show, Some(i)) => open[i].1 = source,
                (_, None) => open.push((id, source)),
                // AppKit dismisses every presentation above a closing sheet.
                (Close, Some(i)) if is_sheet(id) => open.truncate(i),
                (Close | Hide, Some(i)) => _ = open.remove(i),
                _ => {}
            }
            true
        });
    }

    /// Resolve and take any queued native dialog commands for a companion publisher.
    pub fn take_companion_dialog_commands(&mut self) -> Vec<DialogCommand> {
        self.resolve_dialog_commands();
        core::mem::take(&mut self.view.dialogs.pending)
    }

    pub(super) fn pending_dialog_command_count(&self) -> usize {
        self.view.dialogs.pending_ids.len() + self.view.dialogs.pending.len()
    }

    pub(super) fn has_pending_dialog_commands(&self) -> bool {
        self.view.dialogs.selected && self.pending_dialog_command_count() != 0
    }

    pub(super) fn bind_dialog_revision(&mut self, revision: Option<&Revision>) {
        if let Some(h) = revision
            .filter(|_| self.view.dialogs.selected)
            .map(|r| r.header)
        {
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
            let targets = self.dialog_targets();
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
        let named = Self::named_dialogs(&d.pending_ids, self.dialog_targets());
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
        match self.acknowledge(shown) {
            Verdict::Accepted => Ok(state::take_commands(
                &mut self.view.dialogs.in_flight,
                shown,
            )),
            verdict => Err(verdict),
        }
    }

    fn set_presented_dialogs(&mut self, open: &[Node]) {
        self.view.dialogs.presented = open.to_vec();
    }
}

#[cfg(all(test, exact_host_appkit))]
mod tests;
