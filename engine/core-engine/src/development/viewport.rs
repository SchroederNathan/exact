//! The presentation work owed by an authored test without a native view.
use super::*;
use core::cmp::Ordering;
use exact_core::style_ir::{literal::scroll_snap_type_axes, StylePropId};
use exact_core_plan::{
    native_tables::scroll_edges, presentation::may_drag_along, range_input, BindingKey,
};
use exact_engine_api::{Touch, TouchPhase};
use exact_plan::Value;

pub(super) fn pointer_kind(phase: TouchPhase) -> EventKind {
    match phase {
        TouchPhase::Down => EventKind::Pointerdown,
        TouchPhase::Move => EventKind::Pointermove,
        TouchPhase::Up => EventKind::Pointerup,
    }
}

#[derive(Clone, Default)]
pub(super) struct Sizes {
    epoch: Option<u64>,
    reported: BTreeMap<Mount, [f64; 2]>,
}

fn aligned(
    current: f64,
    span: f32,
    [low, high]: [f64; 2],
    [before, after]: [f64; 2],
    align: u8,
) -> f64 {
    let span = f64::from(span);
    // As on the native hosts, reduce both clearances proportionally if they cannot fit.
    let spare = (span - (high - low)).max(0.);
    let scale = if before + after > spare {
        spare / (before + after)
    } else {
        1.
    };
    let start = low - before * scale;
    let end = high + after * scale - span;
    match align {
        0 => start,
        1 => (start + end) / 2.,
        2 => end,
        _ => current.clamp(start.min(end), start.max(end)),
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// An authored engine leaves editor and window focus requests in action
    /// order. Window opens, including links, have already become intents.
    pub fn unpresented_command(&self) -> Option<&str> {
        let session = self.session.as_ref().filter(|_| self.authored_test())?;
        for (name, args) in session.commands() {
            match name.as_str() {
                "focus" if args.is_empty() => return Some("focus()"),
                "format" => return Some("format"),
                method if exact_core_plan::text_method(method).is_some() => return Some(method),
                _ => {}
            }
        }
        self.window.intents.iter().find_map(|intent| match intent {
            WindowIntent::Open { .. } => Some("openWindow"),
            WindowIntent::Close { .. } => None,
        })
    }

    /// The last text that an authored test's actions put on the clipboard. No host takes it.
    pub fn copied_text(&self) -> Option<&str> {
        let session = self.session.as_ref().filter(|_| self.authored_test())?;
        let copy = |name: &str| exact_core_plan::clipboard_command(&self.plan, name);
        let (name, args) = session.commands().iter().rfind(|(name, _)| copy(name))?;
        crate::data::clipboard_text(&self.plan, name, args)
    }

    /// Resize, scroll and focus handlers can mount more listeners. Settle their
    /// writes and outgoing work before recording the turn so they replay together.
    pub(crate) fn present_authored(
        &mut self,
        verdict: Verdict,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        if verdict != Verdict::Accepted || self.session.is_none() || !self.authored_test() {
            return verdict;
        }
        let refusal = self.settle_authored(writes).err();
        refusal.unwrap_or(Verdict::Accepted)
    }

    fn settle_authored(&mut self, writes: &mut Vec<Write>) -> Result<(), Verdict> {
        let mut image_rounds = 0;
        let mut followed = Vec::new();
        // Allow even a chain that mounts one listener at each level. A cyclic
        // size binding must fail the test instead of hanging the test worker.
        for _ in 0..=exact_core::layout_seam::MAX_LAYOUT_DEPTH {
            if self.run_close_actions(writes) {
                continue;
            }
            self.settle_offline_images(writes, &mut image_rounds)?;
            self.reveal_rows(&mut followed);
            if let Some(mut sizes) = self.inspect.dev.as_mut().unwrap().sizes.take() {
                let resized = self.resize_listeners(&mut sizes, writes);
                self.inspect.dev.as_mut().unwrap().sizes = Some(sizes);
                if resized? {
                    continue;
                }
            }
            let session = self.session.as_mut().expect("open test");
            let commands = session.drain_command_overloads(|name, n| {
                name == "scrollIntoView" && n == 4 || name.starts_with(exact_plan::REVEAL_THEN)
            });
            if commands.is_empty()
                && followed.is_empty()
                && !self.settle_popovers(writes)?
                && !self.settle_focus(writes)?
            {
                return Ok(());
            }
            self.reveal_elements(commands, &mut followed, writes)?;
        }
        self.log.refused.push((
            self.recorded(),
            refusal::Reason::Named("resize, scroll, focus and close handlers did not settle"),
        ));
        Err(Verdict::AppRefused)
    }

    fn resize_listeners(
        &mut self,
        sizes: &mut Sizes,
        writes: &mut Vec<Write>,
    ) -> Result<bool, Verdict> {
        let session = self.session.as_ref().unwrap();
        if sizes.epoch == Some(session.core().scene_base().head) {
            return Ok(false);
        }
        let reader = session.reader();
        let core = session.core();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let mut next = BTreeMap::new();
        let mut changes = Vec::new();
        for (row, _) in reader.preorder(&self.view.sites.roots).flatten() {
            let id = row.id;
            let Some(handler) = session.handler_row(id, EventKind::Resize) else {
                continue;
            };
            if !self
                .judge_wake(&reader, &shown, id)
                .is_some_and(|r| r.eligible)
            {
                continue;
            }
            let [_, _, width, height] = row.frame().map(f64::from);
            let [t, r, b, l] = core
                .layout_driver()
                .map(|d| d.scroll_padding(id).0)
                .unwrap_or_default()
                .map(|v| f64::from(v) / 64.);
            let [bt, br, bb, bl] = reader
                .extended(id)
                .unwrap_or_default()
                .border
                .widths
                .map(|bits| f64::from(f32::from_bits(bits)));
            let w = (width - l - r - bl - br).max(0.);
            let h = (height - t - b - bt - bb).max(0.);
            let target = mount(&row, &session.style_reader());
            let size = [w, h];
            next.insert(target, size);
            if sizes.reported.get(&target) == Some(&size) {
                continue;
            }
            let mut args = vec![Value::Number(w), Value::Number(h)];
            let params = self.plan.action(handler.action).params.len;
            if params.checked_sub(handler.args.len) == Some(3) {
                args.push(Value::record(
                    [l, t, w, h, t, l + w, t + h, l].map(Value::Number).into(),
                ));
            }
            changes.push((target, row.number, args));
        }
        sizes.epoch = Some(reader.epoch());
        sizes.reported = next;
        let changed = !changes.is_empty();
        for ((id, generation), node, args) in changes {
            // An earlier listener can remove or replace a later one.
            let session = self.session.as_ref().unwrap();
            if session.shown_target(&self.view.numbers, node, generation) != Some(id) {
                continue;
            }
            let verdict = self.deliver_action_args(id, EventKind::Resize, &args, writes);
            if verdict != Verdict::Accepted {
                return Err(verdict);
            }
        }
        Ok(changed)
    }

    /// The scrollers that a reveal moved, or `None` for a target that is not shown.
    pub(super) fn reveal_element(
        &mut self,
        args: &[Value],
        writes: &mut Vec<Write>,
    ) -> Result<Option<Vec<SlotId>>, Verdict> {
        let [name, block, inline, _] = args else {
            return Err(Verdict::AppRefused);
        };
        let name = name.as_str().ok_or(Verdict::AppRefused)?;
        let [block, inline] = crate::host_commands::alignment(block, inline);
        let session = self.session.as_ref().unwrap();
        let reader = session.reader();
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let target = reader
            .preorder(&self.view.sites.roots)
            .flatten()
            .find(|(row, _)| {
                row.properties
                    .string(StringProperty::Id)
                    .is_some_and(|id| id == name)
                    && self.shown_mount(&reader, &shown, row.id).is_some()
            });
        let Some((row, _)) = target else {
            return Ok(None);
        };
        self.reveal_mount(row.id, block, inline, writes).map(Some)
    }

    /// A synthetic touch needs pointer handlers or a complete view fixture.
    pub fn pointer_mount(&self, node: u32) -> Result<Option<u32>, Verdict> {
        let session = self
            .session
            .as_ref()
            .filter(|_| self.authored_test())
            .ok_or(Verdict::AppRefused)?;
        let id = session.reader().resolve(node).ok_or(Verdict::Dropped)?;
        let mount = self.focusable_mount(id).ok_or(Verdict::Dropped)?;
        let bound = [TouchPhase::Down, TouchPhase::Move, TouchPhase::Up]
            .into_iter()
            .any(|phase| session.handler(id, pointer_kind(phase)).is_some());
        let mapped = self.view_binding(id, EventKind::Pointerdown).is_some();
        Ok((bound || mapped).then_some(mount))
    }

    /// The axis along which a plain drag scrolls this box, or `None` if a finger does not scroll it.
    pub fn test_scroll_horizontal(&self, node: u32) -> Option<bool> {
        let (session, id) = self.mounted_node(node).filter(|_| self.authored_test())?;
        let (Kind::Scroll, _) = self.view.sites.site(session.core(), id)? else {
            return None;
        };
        let style = session.core().computed_style(id)?;
        // Windowed lists take vertical input even when their rows scroll horizontally.
        let windowed = SELECT & exact_core_plan::WINDOWS != 0
            && session.observed_window_position(id).is_some();
        let horizontal = !windowed && style.horizontal_scroll();
        // Unless written, `overflow-y` of a scroll box is auto (3).
        let [x, mut y] = style.overflow;
        if !style.written(StylePropId::OVERFLOW_Y) {
            y = 3;
        }
        let (along, across) = if horizontal { (x, y) } else { (y, x) };
        // A finger scrolls auto and scroll (2). Visible (0) computes to auto unless the other
        // axis is visible or clip (4).
        let open = matches!(along, 2 | 3) || along == 0 && matches!(across, 1..=3);
        open.then_some(horizontal)
    }

    /// Whether a finger on this node touches it, and not what lies behind.
    pub fn test_takes_finger(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        let reader = session.reader();
        let mut passes = false;
        reader.ancestor(id, |slot| {
            let style = session.core().computed_style(slot);
            let own = style.and_then(|style| style.interactive());
            passes = own == Some(false);
            own.is_some()
        });
        !passes && self.visible_mount(id).is_some() && !self.slot_inert(&reader, id)
    }

    /// Whether this node answers a drag that crosses it. `depth` orders it against the box to
    /// scroll: a node outside the box only hears events.
    pub fn test_answers_drag(&self, node: u32, horizontal: bool, depth: Ordering) -> bool {
        use exact_core_plan::vocab::{NodeType, StyleId};
        let Some((session, id)) = self.mounted_node(node) else {
            return true;
        };
        let hears = |events: &[EventKind]| events.iter().any(|&e| session.handler(id, e).is_some());
        if hears(&[
            EventKind::Pointerdown,
            EventKind::Pointermove,
            EventKind::Pointerup,
            EventKind::Pointercancel,
            EventKind::Pan,
            EventKind::Panrelease,
            EventKind::Pancancel,
            EventKind::Refresh,
            EventKind::Scrolldragstart,
            EventKind::Scrolldragend,
            EventKind::Scrollsnapchange,
        ]) || horizontal
            && hears(&[
                EventKind::Swipeleft,
                EventKind::Swiperight,
                EventKind::Historyswipe,
            ])
        {
            return true;
        }
        if depth == Ordering::Less {
            return false;
        }
        // A windowed list also mounts nodes of its own, which the plan does not have.
        let site = session.node_site(id);
        let Some(site) = site.and_then(|site| self.plan.nodes.get(site.0 as usize)) else {
            return false;
        };
        let bound = site.bindings.iter().any(|binding| {
            let binding = self.plan.binding(binding);
            binding.is_style(StyleId::TouchAction)
                || [
                    PropId::KeyboardDismissMode,
                    PropId::ReorderFor,
                    PropId::HeightDragFor,
                    PropId::TransformDragFor,
                ]
                .iter()
                .any(|&prop| binding.is_prop(prop))
        });
        let kind = NodeType::from_wire(site.node_type);
        let takes_all = matches!(
            kind,
            Some(NodeType::NativeView | NodeType::Canvas | NodeType::WebView)
        ) || horizontal && range_input(&self.plan, &site);
        let moves = if depth == Ordering::Equal {
            let snap = session.core().computed_style(id).map_or(0, |s| s.snap());
            let (x, y, _) = scroll_snap_type_axes(snap);
            x || y
        } else {
            self.test_scroll_horizontal(node) == Some(horizontal)
        };
        bound || takes_all || moves || may_drag_along(&self.plan, &site, horizontal)
    }

    pub(crate) fn authored_touch(&mut self, touch: Touch, writes: &mut Vec<Write>) -> Verdict {
        let (phase, local, client) = (touch.phase, touch.offset, touch.client);
        if self.pointer_mount(touch.node) != Ok(Some(touch.mount))
            || !local.iter().chain(&client).all(|x| (*x as f32).is_finite())
        {
            return Verdict::Dropped;
        }
        let session = self.session.as_ref().unwrap();
        let id = session.reader().resolve(touch.node).unwrap();
        let kind = pointer_kind(phase);
        let bound = session.handler(id, kind).is_some();
        if let Some(verdict) = self.deliver_view_message(id, kind, Some(local), writes) {
            return verdict;
        }
        if !bound {
            return Verdict::Accepted;
        }
        let button = if phase == TouchPhase::Move { -1. } else { 0. };
        let buttons = if phase == TouchPhase::Up { 0. } else { 1. };
        let primary = self.plan.names_primary().then_some(Value::Bool(true));
        let character = self.plan.names_character().then_some(Value::Option(None));
        let record = crate::input::pointer_record(
            "touch",
            local,
            client,
            button,
            buttons,
            buttons / 2.,
            0,
            [primary, character],
        );
        self.deliver_action_args(id, kind, &[record], writes)
    }

    pub(crate) fn authored_reveal(&mut self, node: u32, writes: &mut Vec<Write>) -> Verdict {
        if !self.authored_test() {
            return Verdict::AppRefused;
        }
        let reader = self.session.as_ref().unwrap().reader();
        let Some(id) = reader
            .resolve(node)
            .filter(|&id| self.visible_mount(id).is_some())
        else {
            return Verdict::Dropped;
        };
        // Nearest alignment on both axes leaves an already visible target in place.
        self.reveal_mount(id, 3, 3, writes)
            .map_or_else(|v| v, |_| Verdict::Accepted)
    }

    fn reveal_mount(
        &mut self,
        id: SlotId,
        block: u8,
        inline: u8,
        writes: &mut Vec<Write>,
    ) -> Result<Vec<SlotId>, Verdict> {
        let mut moved = Vec::new();
        let session = self.session.as_ref().unwrap();
        let reader = session.reader();
        let row = reader.get(id).ok_or(Verdict::Dropped)?;
        let [mut x, mut y, w, h] = row.frame().map(f64::from);
        let [mt, mr, mb, ml] =
            scroll_edges(session.core(), row.id, true).map(|v| f64::from(v) / 64.);
        let mut parent = row.layout.and_then(|l| l.parent);
        while let Some(id) = parent {
            let session = self.session.as_ref().unwrap();
            let core = session.core();
            let Some(layout) = core.layout_output(id) else {
                break;
            };
            parent = layout.parent;
            if matches!(self.view.sites.site(core, id), Some((Kind::Scroll, _))) {
                let port = layout.scroll_port(core.layout_extended(id));
                let [pt, pr, pb, pl] = scroll_edges(core, id, false).map(|v| f64::from(v) / 64.);
                let horizontal = core
                    .computed_style(id)
                    .is_some_and(|s| s.horizontal_scroll());
                let [left, top] = Self::travel(session, &self.view.numbers, id);
                let offset = if horizontal {
                    let low = x - f64::from(port.left);
                    aligned(left, port.width, [low - ml, low + w + mr], [pl, pr], inline)
                } else {
                    let low = y - f64::from(port.top);
                    aligned(top, port.height, [low - mt, low + h + mb], [pt, pb], block)
                };
                let Some(node) = reader.number(id) else {
                    break;
                };
                let Some(pos) = self.scroll_event(node, ScrollMotion::Offset(offset), writes)?
                else {
                    break;
                };
                if pos.offset != if horizontal { left } else { top } {
                    moved.push(id);
                }
                // The frame is local to the document. Only the actual clamped movement
                // of this clip changes the rectangle its parent must reveal.
                if horizontal {
                    x -= pos.offset;
                } else {
                    y -= pos.offset;
                }
            }
            x += f64::from(layout.rect.x) / 64.;
            y += f64::from(layout.rect.y) / 64.;
        }
        Ok(moved)
    }
}
