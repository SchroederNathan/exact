//! Mounted popovers. Each window owns one stack (LLP 1231.000 D27).
use crate::TerminalCompanion;
use exact_scene::{flag, Snapshot};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub manual: bool,
    pub anchored: bool,
    pub default_surface: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Popover {
    /// A panel drawn with the page's controls, in a window with system menus.
    pub panel: Option<Panel>,
    pub system_menu: bool,
    pub site: u32,
    pub target: Option<String>,
    pub hide: bool,
    pub area: exact_schema::PositionArea,
    /// The box that `position-anchor` names.
    pub anchor: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq)]
pub struct Occurrence {
    pub node: u32,
    pub generation: u32,
    /// The first visit is zero. A node of the window has none.
    pub(crate) visit: Option<u64>,
    surface: Option<u32>,
}

/// An open menu whose column folds away is shown outside its visit and stays the same menu.
impl PartialEq for Occurrence {
    fn eq(&self, other: &Self) -> bool {
        (self.node, self.generation, self.surface) == (other.node, other.generation, other.surface)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub opener: Occurrence,
    pub root: Occurrence,
    pub area: exact_schema::PositionArea,
    pub rtl: bool,
    pub hide: bool,
    /// Where a context menu was asked for, in the window: x, y, width and height.
    pub anchor: Option<[i32; 4]>,
    name: String,
    site: u32,
    pub parent: Option<u32>,
    label: String,
}

#[derive(Default)]
pub struct Menus {
    pub stack: Vec<Binding>,
    pub serial: u64,
    /// The open `interestfor` hint. It takes no input and is not part of the stack.
    /// Boxed, so a host without one stores a pointer.
    pub hint: Option<Box<Binding>>,
}

/// The copy of an id in the smallest subtree around a node, such as its keyed row.
pub struct Nearest<'a>(HashMap<(&'a str, u32), u32>);

impl Nearest<'_> {
    pub fn find(&self, scene: &Snapshot, from: u32, id: &str) -> Option<u32> {
        ancestors(scene, from).find_map(|around| self.0.get(&(id, around)).copied())
    }
}

fn ancestors(scene: &Snapshot, node: u32) -> impl Iterator<Item = u32> + '_ {
    std::iter::successors(Some(node), |&n| scene.parent(n))
}

impl TerminalCompanion {
    pub fn authored_inert(&self, scene: &Snapshot, node: u32) -> bool {
        scene.authored_inert_with(node, |id| self.open_dialog(id))
    }

    fn open_dialog(&self, node: u32) -> bool {
        !self.open_modals.is_empty()
            && self.node(node).is_some_and(|m| {
                m.semantic_tag.as_deref() == Some("dialog")
                    && m.id
                        .as_ref()
                        .is_some_and(|name| self.open_modals.contains(name))
            })
    }

    /// The elements around this node that can hide it by their `visibility`, from the inside out.
    /// An open modal dialog shows also in a hidden box.
    pub fn hiders<'a>(&'a self, scene: &'a Snapshot, node: u32) -> impl Iterator<Item = u32> + 'a {
        let mut next = Some(node);
        std::iter::from_fn(move || {
            let id = next?;
            next = scene.parent(id).filter(|_| !self.open_dialog(id));
            Some(id)
        })
    }

    /// Whether the nearest `visibility` around this node hides it. A transition can still show it.
    pub fn unseen(&self, scene: &Snapshot, node: u32) -> bool {
        let own = |id| self.node(id)?.motion.as_ref()?.visible;
        self.hiders(scene, node).find_map(own) == Some(false)
    }

    /// Whether an animation or a transition around this node can hide it while its styles show it.
    pub fn can_play_away(&self, scene: &Snapshot, node: u32) -> bool {
        self.hiders(scene, node).any(|id| {
            let motion = self.node(id).and_then(|meta| meta.motion.as_ref());
            motion.is_some_and(|m| m.animation.is_some() || m.transition.is_some())
        })
    }

    /// The box that the `position-anchor` of this menu names.
    pub fn anchor(&self, menu: u32) -> Option<u32> {
        self.nodes.get(&menu)?.popover.as_ref()?.anchor
    }

    pub fn system_menu(&self, node: u32) -> bool {
        self.node(node)
            .and_then(|m| m.popover.as_ref())
            .is_some_and(|p| p.system_menu)
    }

    pub fn panel(&self, node: u32) -> Option<&Panel> {
        self.node(node)?.popover.as_ref()?.panel.as_ref()
    }

    /// Whether this element opens as a popover. A `dialog` with `popover` is a modal dialog, and
    /// no popover, while `showModal` or `show-modal` has it open.
    pub fn menu_root(&self, node: u32) -> bool {
        self.popover_root(node) && !self.open_dialog(node)
    }

    fn popover_root(&self, node: u32) -> bool {
        self.nodes
            .get(&node)
            .and_then(|m| m.popover.as_ref())
            .is_some_and(|p| p.target.is_none())
    }

    /// Whether this element is a `dialog`, and not one that opens as a popover now.
    pub fn modal_box(&self, node: u32) -> bool {
        self.node(node)
            .is_some_and(|m| m.semantic_tag.as_deref() == Some("dialog"))
            && !self.menu_root(node)
    }

    /// Whether this element is a modal dialog that is closed.
    pub fn closed_dialog(&self, node: u32) -> bool {
        self.modal_box(node) && !self.open_dialog(node)
    }

    pub fn mounted(&self, scene: &Snapshot, node: u32) -> Option<Occurrence> {
        let n = scene.item(node)?.node;
        let entries = scene.entries();
        let visit = ancestors(scene, node).find_map(|id| {
            entries
                .iter()
                .find(|(e, _)| e.node == id)
                .map(|(e, _)| e.visit)
        });
        let surface = ancestors(scene, node).find(|&id| self.modal_box(id));
        let modal = surface.and_then(|id| self.nodes.get(&id)?.id.as_ref());
        if modal != self.open_modals.last()
            || (surface.is_some() && modal.is_none())
            || self.authored_inert(scene, node)
        {
            return None;
        }
        Some(Occurrence {
            node,
            generation: n.generation,
            visit,
            surface,
        })
    }

    /// A repeated id in another mounted visit is independent, unless `reaches` says that
    /// `from` acts on that node too. Within the same surface ambiguity disables the action,
    /// even for a hidden root.
    pub fn resolve_id(
        &self,
        scene: &Snapshot,
        from: Occurrence,
        id: &str,
        reaches: impl Fn(Occurrence) -> bool,
        covered: impl Fn(u32) -> bool,
    ) -> Option<Occurrence> {
        if id.is_empty() {
            return None;
        }
        let mut candidates = self.nodes.iter().filter_map(|(&n, m)| {
            if m.id.as_deref() != Some(id) || covered(n) {
                return None;
            }
            let to = self.mounted(scene, n)?;
            (from.surface == to.surface && (from.visit == to.visit || reaches(to))).then_some(to)
        });
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first)
    }

    /// Index the mounted elements whose id `wanted` accepts.
    pub fn nearest(&self, scene: &Snapshot, wanted: impl Fn(&str) -> bool) -> Nearest<'_> {
        let mut named = HashMap::new();
        for (&node, meta) in &self.nodes {
            let Some(id) = meta.id.as_deref().filter(|id| wanted(id)) else {
                continue;
            };
            for around in ancestors(scene, node) {
                named.entry((id, around)).or_insert(node);
            }
        }
        Nearest(named)
    }

    /// Resolve the hint that `node` names, while both can be shown.
    pub fn hint_binding(
        &self,
        scene: &Snapshot,
        node: u32,
        covered: impl Fn(u32) -> bool,
    ) -> Option<Binding> {
        let name = self.nodes.get(&node)?.interest.as_ref()?;
        if covered(node) || scene.item(node)?.node.flags & flag::DISABLED != 0 {
            return None;
        }
        let root = self
            .nearest(scene, |id| id == name)
            .find(scene, node, name)?;
        let hint = self.nodes.get(&root)?.popover.as_ref()?;
        Some(Binding {
            opener: self.mounted(scene, node)?,
            root: self.mounted(scene, root).filter(|_| !covered(root))?,
            area: hint.area,
            rtl: self.rtl(scene, root),
            hide: false,
            anchor: None,
            name: name.clone(),
            site: hint.site,
            parent: None,
            label: String::new(),
        })
    }

    fn rtl(&self, scene: &Snapshot, node: u32) -> bool {
        ancestors(scene, node)
            .last()
            .and_then(|id| self.nodes.get(&id)?.paragraph.as_ref()?.rtl)
            .unwrap_or(false)
    }

    /// Every visit reaches the menus of the window.
    pub fn window_menu(&self, to: Occurrence) -> bool {
        to.visit.is_none() && self.menu_root(to.node)
    }

    pub fn menu_binding(
        &self,
        scene: &Snapshot,
        node: u32,
        open: &[Binding],
        covered: impl Fn(u32) -> bool,
    ) -> Option<Binding> {
        let meta = self.nodes.get(&node)?;
        let p = meta.popover.as_ref()?;
        let name = p.target.as_ref()?;
        if covered(node) || scene.item(node)?.node.flags & flag::DISABLED != 0 {
            return None;
        }
        let opener = self.mounted(scene, node)?;
        let parent = ancestors(scene, node).find(|&n| self.menu_root(n));
        // A choice also reaches the open menus that lead to its own.
        let chain = open
            .iter()
            .position(|b| Some(b.root.node) == parent)
            .map_or(&[][..], |own| &open[..=own]);
        let reaches = |to| self.window_menu(to) || chain.iter().any(|b| b.root == to);
        let root = self.resolve_id(scene, opener, name, reaches, &covered)?;
        if !self.popover_root(root.node) {
            return None;
        }
        let menu = self.nodes[&root.node].popover.as_ref()?;
        Some(Binding {
            opener,
            root,
            area: menu.area,
            rtl: self.rtl(scene, root.node),
            // A popover command does not change an open modal dialog.
            hide: p.hide || !self.menu_root(root.node),
            anchor: None,
            name: name.clone(),
            site: p.site,
            parent,
            label: scene.name(node).unwrap_or_default(),
        })
    }

    /// The menu that `contextPopover` names on `node`, asked for at `anchor`.
    #[cfg(feature = "shortcut-menu")]
    pub fn context_binding(
        &self,
        scene: &Snapshot,
        node: u32,
        anchor: [i32; 4],
        covered: impl Fn(u32) -> bool,
    ) -> Option<Binding> {
        let name = self.nodes.get(&node)?.context_popover.as_ref()?;
        if covered(node) || scene.item(node)?.node.flags & flag::DISABLED != 0 {
            return None;
        }
        let opener = self.mounted(scene, node)?;
        let root = self.resolve_id(scene, opener, name, |to| self.window_menu(to), covered)?;
        let menu = self.nodes.get(&root.node)?;
        (menu.auto_menu && self.menu_root(root.node)).then(|| Binding {
            opener,
            root,
            area: Default::default(),
            rtl: self.rtl(scene, root.node),
            hide: false,
            anchor: Some(anchor),
            name: name.clone(),
            site: 0,
            parent: None,
            label: String::new(),
        })
    }

    /// The menu that the opener of `was` names now.
    pub fn rebind(
        &self,
        scene: &Snapshot,
        was: &Binding,
        open: &[Binding],
        covered: impl Fn(u32) -> bool,
    ) -> Option<Binding> {
        let opener = was.opener.node;
        match was.anchor {
            #[cfg(feature = "shortcut-menu")]
            Some(at) => self.context_binding(scene, opener, at, covered),
            _ => self.menu_binding(scene, opener, open, covered),
        }
    }

    /// Where a secondary click on `hit` goes: the closest element with a
    /// `contextmenu` action and the closest one that names a menu. A disabled
    /// element passes the click outward.
    #[cfg(feature = "shortcut-menu")]
    pub fn context_owners(&self, scene: &Snapshot, hit: u32) -> (Option<u32>, Option<u32>) {
        let near = |wants: fn(&crate::TerminalNodeMeta) -> bool| {
            ancestors(scene, hit)
                .take_while(|&n| !self.menu_root(n))
                .filter(|&n| {
                    let item = scene.item(n);
                    item.is_some_and(|i| i.node.flags & flag::DISABLED == 0)
                })
                .find(|n| self.nodes.get(n).is_some_and(|m| wants(m)))
        };
        (
            near(|m| m.has_context),
            near(|m| m.context_popover.is_some()),
        )
    }

    /// Whether an open dialog covers `node`. A window learns this before it draws the dialog.
    #[cfg(feature = "shortcut-menu")]
    pub fn behind_dialog(&self, scene: &Snapshot, node: u32) -> bool {
        self.open_modals.last().is_some_and(|top| {
            !ancestors(scene, node).any(|n| {
                self.nodes.get(&n).is_some_and(|m| {
                    m.semantic_tag.as_deref() == Some("dialog") && m.id.as_ref() == Some(top)
                })
            })
        })
    }
}

/// Brings the menus that were shown up to date with those to show, and says whether the writing
/// direction changed. An open menu that only moves is then the same menu and keeps its focus.
pub fn turn(shown: &mut [Binding], next: &[Binding]) -> bool {
    let mut turned = false;
    for (old, new) in shown.iter_mut().zip(next) {
        turned |= old.follow(new);
    }
    turned
}

impl Menus {
    /// The popovers to show, from back to front.
    pub fn layers(&self) -> impl Iterator<Item = &Binding> {
        self.stack.iter().chain(self.hint.as_deref())
    }

    pub fn hidden(&self, scene: &Snapshot, companion: &TerminalCompanion, node: u32) -> bool {
        ancestors(scene, node)
            .any(|n| companion.menu_root(n) && !self.layers().any(|b| b.root.node == n))
    }

    pub fn refresh(
        &mut self,
        scene: &Snapshot,
        companion: &TerminalCompanion,
        covered: impl Fn(u32) -> bool,
    ) {
        let mut depth = 0;
        while depth < self.stack.len() {
            let next = companion.rebind(scene, &self.stack[depth], &self.stack, &covered);
            if let Some(next) = &next {
                self.stack[depth].follow(next);
            }
            if next.as_ref() != Some(&self.stack[depth]) {
                self.dismiss_branch(depth);
            } else {
                depth += 1;
            }
        }
        self.hint = self.hint.take().and_then(|open| {
            companion
                .hint_binding(scene, open.opener.node, &covered)
                .filter(|next| next.same_menu(&open))
                .map(Box::new)
        });
    }

    pub fn dismiss(&mut self, depth: usize) {
        if depth < self.stack.len() {
            self.stack.truncate(depth);
            self.serial += 1;
        }
    }

    /// An opener always precedes the layer it opened, even when another panel sits between them.
    pub fn in_branch(&self, depth: usize, mut root: u32) -> bool {
        for layer in self.stack[depth + 1..].iter().rev() {
            if layer.root.node == root {
                let Some(parent) = layer.parent else {
                    return false;
                };
                root = parent;
            }
        }
        root == self.stack[depth].root.node
    }

    /// An unrelated panel above this one can still have a visible anchor.
    pub fn dismiss_branch(&mut self, depth: usize) {
        for i in (depth..self.stack.len()).rev() {
            if self.in_branch(depth, self.stack[i].root.node) {
                self.stack.remove(i);
            }
        }
        self.serial += 1;
    }

    /// Apply a button's command and report whether the menu stack changed.
    pub fn activate(&mut self, binding: Binding) -> bool {
        self.activate_with(binding, |_| false)
    }

    /// Manual panels neither replace nor are replaced by independent openings.
    pub fn activate_with(&mut self, binding: Binding, manual: impl Fn(u32) -> bool) -> bool {
        let depth = match binding.parent {
            None => 0,
            Some(parent) => {
                let Some(i) = self.stack.iter().position(|b| b.root.node == parent) else {
                    return false;
                };
                i + 1
            }
        };
        let serial = self.serial;
        let open = self.stack.iter().position(|b| b.root == binding.root);
        if binding.hide {
            if let Some(i) = open.filter(|i| *i < depth) {
                self.dismiss_branch(i);
            }
        } else if open.is_none_or(|i| i >= depth) {
            if let Some(i) = open {
                let toggle = self.stack[i].opener == binding.opener;
                self.dismiss_branch(i);
                if toggle {
                    return true;
                }
            }
            if !manual(binding.root.node) {
                for i in (depth..self.stack.len()).rev() {
                    if !manual(self.stack[i].root.node) {
                        self.dismiss_branch(i);
                    }
                }
            }
            self.stack.push(binding);
            self.serial += 1;
        }
        self.serial != serial
    }
}

impl Binding {
    /// Whether the same live opener names the same menu. What the opener is called does not count.
    pub fn same_menu(&self, other: &Self) -> bool {
        (self.opener, self.root) == (other.opener, other.root)
    }

    /// Without what its opener is called, which a press can change before the next one arrives.
    pub fn unnamed(mut self) -> Self {
        self.label.clear();
        self
    }

    /// Takes the name and the writing direction that an open menu has now, and says whether the
    /// direction changed.
    fn follow(&mut self, next: &Self) -> bool {
        self.label.clone_from(&next.label);
        core::mem::replace(&mut self.rtl, next.rtl) != next.rtl
    }

    fn resolve(&self, word: &str) -> u32 {
        use exact_core_plan::paint::{physical_side, popover_side};
        physical_side(popover_side(word).unwrap_or_default(), self.rtl)
    }

    /// The physical side of the opener, 1 to 4 for top, bottom, left and right, or 0.
    pub fn side(&self) -> u32 {
        let first = self.area.name().split_ascii_whitespace().next();
        first.map_or(0, |word| self.resolve(word))
    }

    /// The side of the box, 1 to 4 for top, bottom, left and right or 0, and what lies along the
    /// box: 0 for its middle, the side toward which the menu extends from the opposite edge, or
    /// that side plus 4 in a corner.
    pub fn sides(&self) -> [u32; 2] {
        let area = crate::anchors::area(self.area.name(), self.rtl);
        [area & 7, area >> 3]
    }

    /// Try the opposite side before shifting the menu inside the window.
    pub fn place(
        &self,
        [x, y, w, h]: [i32; 4],
        [width, height]: [i32; 2],
        (vw, vh): (u32, u32),
    ) -> (i32, i32) {
        let xmax = (vw as i32 - width).max(0);
        let ymax = (vh as i32 - height).max(0);
        let resolve = |word| self.resolve(word);
        let side = self.side();
        let mut words = self.area.name().split_ascii_whitespace().skip(1);
        let cross = words.next().unwrap_or("");
        let align = |start, length, size| match cross.strip_prefix("span-").map(resolve) {
            Some(1 | 3) => start + length - size,
            Some(2 | 4) => start,
            _ => start + (length - size) / 2,
        };
        let place = |start: i32, length: i32, size: i32, max: i32, before: bool| {
            let first = start - size;
            let last = start + length;
            if (before && first >= 0) || (last > max && last - max > -first) {
                first
            } else {
                last
            }
        };
        let (left, top) = match side {
            3 | 4 => (place(x, w, width, xmax, side == 3), align(y, h, height)),
            1 | 2 => {
                let left = match resolve(cross) {
                    3 | 4 => place(x, w, width, xmax, resolve(cross) == 3),
                    _ => align(x, w, width),
                };
                (left, place(y, h, height, ymax, side == 1))
            }
            _ if self.area == exact_schema::PositionArea::Center => {
                (x + (w - width) / 2, y + (h - height) / 2)
            }
            _ => (x, place(y, h, height, ymax, false)),
        };
        (left.clamp(0, xmax), top.clamp(0, ymax))
    }
}

#[cfg(test)]
#[path = "terminal_menus_tests.rs"]
mod tests;
