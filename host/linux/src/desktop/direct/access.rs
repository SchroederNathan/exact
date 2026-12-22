//! Publish the visible controls only while an assistive client needs the tree.
use super::*;
use accesskit::{
    Action as Request, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection,
    TreeId, TreeInfo, TreeUpdate,
};
use accesskit_unix::Adapter;
use std::time::{Duration, Instant};

#[derive(Default)]
struct ScrollUpdates {
    next: Option<Instant>,
    pending: bool,
}

impl ScrollUpdates {
    fn deadline(&self) -> Option<Instant> {
        self.next.filter(|_| self.pending)
    }

    fn publish(&mut self, passive: bool, now: Instant) -> bool {
        self.pending = passive && self.next.is_some_and(|at| now < at);
        if self.pending {
            return false;
        }
        self.next = passive.then(|| now + Duration::from_millis(32));
        true
    }
}

fn named(role: Role, name: &str) -> Node {
    let mut node = Node::new(role);
    if role == Role::Label {
        node.set_value(name);
    } else {
        node.set_label(name);
        node.add_action(Request::Focus);
    }
    if role == Role::Button {
        node.add_action(Request::Click);
    }
    node
}

const ROOT: NodeId = NodeId(1);
const PANE: NodeId = NodeId(2);

// When focus returns to the window, a reader can treat text inserted in
// its immediate child as typing and silently move focus to that field.
fn group_fields(root: &mut Node, nodes: &mut Vec<(NodeId, Node)>, has_fields: bool) {
    if has_fields {
        let mut pane = Node::new(Role::Pane);
        pane.set_bounds(root.bounds().expect("window bounds"));
        pane.set_children(root.children());
        root.set_children([PANE]);
        nodes.insert(0, (PANE, pane));
    }
}

#[derive(Clone)]
struct Notify(Sender<Option<ActionRequest>>, Waker);
impl accesskit::ActivationHandler for Notify {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.0.send(None);
        self.1.wake_by_ref();
        None
    }
}
impl accesskit::ActionHandler for Notify {
    fn do_action(&mut self, r: ActionRequest) {
        let _ = self.0.send(Some(r));
        self.1.wake_by_ref();
    }
}
impl accesskit::DeactivationHandler for Notify {
    fn deactivate_accessibility(&mut self) {}
}

// A field keeps its accessible identity across edits. A selection refers
// to the particular text and editor that were exposed to the reader.
struct Field {
    run: NodeId,
    session: Option<u64>,
    value: String,
}

// The reader narrows both word offsets and positions within a run to a byte.
pub(super) const RUN: usize = u8::MAX as usize;

fn selected_bytes(value: &str, run: NodeId, selection: TextSelection) -> Option<(usize, usize)> {
    let len = value.chars().count();
    let offset = |position: TextPosition| {
        let index = usize::try_from(position.node.0.checked_sub(run.0)?).ok()?;
        if index > len.saturating_sub(1) / RUN || position.character_index > RUN {
            return None;
        }
        value
            .char_indices()
            .map(|(i, _)| i)
            .chain([value.len()])
            .nth(index * RUN + position.character_index)
    };
    Some((offset(selection.anchor)?, offset(selection.focus)?))
}

impl Field {
    fn expose(&self, node: &mut Node, editor: Option<&Editor>, out: &mut Vec<(NodeId, Node)>) {
        let len = self.value.chars().count();
        let mut starts = interaction::word_starts(&self.value, len);
        let mut rest = self.value.as_str();
        for first in (0..len.max(1)).step_by(RUN) {
            let id = NodeId(self.run.0 + (first / RUN) as u64);
            let end = (first + RUN).min(len);
            let bytes = rest.char_indices().nth(RUN).map_or(rest.len(), |(i, _)| i);
            let (part, tail) = rest.split_at(bytes);
            rest = tail;
            let mut text = Node::new(Role::TextRun);
            text.set_value(part);
            text.set_character_lengths(
                part.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>(),
            );
            let mut words = Vec::new();
            while starts.last().is_some_and(|&i| i < end) {
                words.push((starts.pop().unwrap() - first) as u8);
            }
            text.set_word_starts(words);
            if first > 0 {
                text.set_previous_on_line(NodeId(id.0 - 1));
            }
            if end < len {
                text.set_next_on_line(NodeId(id.0 + 1));
            }
            node.push_child(id);
            out.push((id, text));
        }
        if !node.is_disabled() {
            node.add_action(Request::SetTextSelection);
        }
        if let Some(editor) = editor {
            let position = |i| {
                let at = self.value[..i].chars().count();
                let index = at.min(len.saturating_sub(1)) / RUN;
                TextPosition {
                    node: NodeId(self.run.0 + index as u64),
                    character_index: at - index * RUN,
                }
            };
            node.set_text_selection(TextSelection {
                anchor: position(editor.anchor),
                focus: position(editor.cursor),
            });
        }
    }
}

pub(super) struct Bridge {
    adapter: Adapter,
    updates: ScrollUpdates,
    requests: mpsc::Receiver<Option<ActionRequest>>,
    seen: HashMap<Hit, NodeId>,
    fields: HashMap<Target, Field>,
    last_id: u64,
    name: String,
}
impl Bridge {
    pub fn new(name: &str, waker: Waker, active: bool) -> Self {
        let (send, requests) = mpsc::channel();
        let n = Notify(send, waker);
        let mut adapter = Adapter::new(n.clone(), n.clone(), n);
        adapter.update_window_focus_state(active);
        Self {
            adapter,
            updates: ScrollUpdates::default(),
            requests,
            seen: HashMap::new(),
            fields: HashMap::new(),
            last_id: PANE.0,
            name: name.to_string(),
        }
    }
    pub fn window_focus(&mut self, active: bool) {
        self.adapter.update_window_focus_state(active);
    }
    pub fn changed(&mut self, owner: Target, focus: Option<Hit>, next: Option<Hit>) {
        let retained = focus.and_then(|hit| self.seen.get(&hit).copied());
        self.seen
            .retain(|h, _| !matches!(h,Hit::Row(t,_) if *t==owner));
        if let (Some(id), Some(to)) = (retained, next) {
            self.seen.insert(to, id);
        }
    }
    pub fn publish(&mut self, model: &Model, passive: bool) {
        let throttle = passive && !self.seen.is_empty();
        if !self.updates.publish(throttle, Instant::now()) {
            return;
        }
        // Only an active adapter repopulates the current identities.
        let previous = std::mem::take(&mut self.seen);
        let mut fields = std::mem::take(&mut self.fields);
        self.adapter.update_if_active(|| {
            let mut root = Node::new(Role::Window);
            root.set_label(self.name.clone());
            let (w, h) = model.viewport;
            root.set_bounds(accesskit::Rect::new(0., 0., w.into(), h.into()));
            let mut nodes = Vec::new();
            let mut focus = ROOT;
            let mut allocate = |count: usize| {
                let first = NodeId(self.last_id + 1);
                self.last_id += count as u64;
                first
            };
            let mut add = |hit: Hit, mut node: Node, r: Rect| {
                let id = previous.get(&hit).copied().unwrap_or_else(|| allocate(1));
                let origin = (f64::from(r.x), f64::from(r.y));
                let size = (f64::from(r.w), f64::from(r.h));
                node.set_bounds(accesskit::Rect::from_origin_size(origin, size));
                if Some(hit) == model.focused {
                    focus = id;
                }
                if let (Hit::Control(target), Role::TextInput) = (hit, node.role()) {
                    let editor = model.editor.as_ref().filter(|e| e.target == target);
                    let value = node.value().unwrap_or_default();
                    let session = editor.map(|e| e.session);
                    let field = fields
                        .remove(&target)
                        .filter(|f| f.session == session && f.value == value)
                        .unwrap_or_else(|| Field {
                            run: allocate(value.chars().count().max(1).div_ceil(RUN)),
                            value: value.to_owned(),
                            session,
                        });
                    let start = nodes.len();
                    field.expose(&mut node, editor, &mut nodes);
                    if editor.is_none_or(|e| e.mark.is_none()) {
                        model.locate_text(target, &field.value, &mut nodes[start..]);
                    }
                    self.fields.insert(target, field);
                }
                root.push_child(id);
                self.seen.insert(hit, id);
                nodes.push((id, node));
            };
            if let Some((hit, rect)) = model.back_button() {
                add(hit, named(Role::Button, "Back"), rect);
            }
            for p in &model.placed {
                if p.clip.w <= 0 || p.clip.h <= 0 {
                    continue;
                }
                let c = &model.frame.controls[p.index];
                if let Some(data) = c.port.as_ref().and_then(|p| p.program.as_ref()) {
                    let h = data.height;
                    let top = model.top(c.target);
                    for i in data.visible(top, p.rect.h) {
                        let mut node = named(Role::Button, data.rows[i].name());
                        node.set_position_in_set(i + 1);
                        node.set_size_of_set(data.rows.len());
                        let r = Rect::new(p.rect.x, p.rect.y + i as i32 * h - top, p.rect.w, h);
                        add(Hit::Row(c.target, i), node, r.intersect(p.clip));
                    }
                    continue;
                }
                let name = if c.name.is_empty() { &c.title } else { &c.name };
                let mut node = match c.kind {
                    Kind::Field => {
                        let mut field = named(Role::TextInput, name);
                        field.set_value(model.field_value(c));
                        field
                    }
                    Kind::Button | Kind::Pressable => named(Role::Button, name),
                    Kind::Text => named(Role::Label, name),
                    _ => continue,
                };
                if !c.enabled {
                    node.set_disabled();
                }
                add(Hit::Control(c.target), node, p.clip);
            }
            group_fields(&mut root, &mut nodes, !self.fields.is_empty());
            nodes.insert(0, (ROOT, root));
            TreeUpdate {
                nodes,
                tree: Some(TreeInfo::new(ROOT)),
                tree_id: TreeId::ROOT,
                focus,
            }
        });
    }
}
impl Model {
    pub fn access_deadline(&self) -> Option<Instant> {
        self.bridge.as_ref()?.updates.deadline()
    }
    pub fn accessibility(&mut self) {
        if self
            .access_deadline()
            .is_some_and(|at| Instant::now() >= at)
        {
            self.publish_access(true);
        }
        while let Some(request) = self
            .bridge
            .as_ref()
            .and_then(|b| b.requests.try_recv().ok())
        {
            // Activation needs the tree for the current frame. Reconcile pending
            // row changes before resolving an action by its original identity.
            if request.is_none() || self.dirty || self.access_deadline().is_some() {
                self.publish_access(false);
            }
            let Some(r) = request else { continue };
            if r.target_tree != TreeId::ROOT {
                continue;
            }
            let Some(bridge) = &self.bridge else { return };
            let target = bridge.seen.iter().find(|(_, id)| **id == r.target_node);
            let Some((&hit, _)) = target else { continue };
            if let Hit::Control(t) = hit {
                let controls = &self.frame.controls;
                let enabled = |c: &Control| c.target == t && c.enabled && !c.hidden;
                if !controls.iter().any(|c| enabled(c) && c.interactive()) {
                    continue;
                }
            }
            match (r.action, hit, r.data) {
                (
                    Request::SetTextSelection,
                    Hit::Control(t),
                    Some(ActionData::SetTextSelection(s)),
                ) => {
                    let field = bridge.fields.get(&t);
                    let range = field.and_then(|f| selected_bytes(&f.value, f.run, s));
                    let Some((anchor, cursor)) = range else {
                        continue;
                    };
                    self.keyboard_focus = true;
                    self.focus(Some(hit));
                    if let Some(e) = self.editor.as_mut().filter(|e| e.target == t) {
                        self.dirty |= e.cancel_mark();
                        self.dirty |= e.select(anchor, cursor);
                    }
                }
                (Request::Focus, _, _) => {
                    self.keyboard_focus = true;
                    self.focus(Some(hit));
                }
                (Request::Click, _, _) => {
                    self.focus(Some(hit));
                    if self.editor.is_none() {
                        self.activate(hit);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
