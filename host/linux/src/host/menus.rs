//! Open menus and hints, and how a menu or a dialog closes.
use super::*;
use exact_core_engine::terminal_menus::Binding;

/// A menu that a button of the page opened, for a window that shows it in a menu of the system.
#[cfg(feature = "status-item")]
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    /// Each opening has another number.
    pub serial: u64,
    pub binding: Binding,
    /// `None` is a line between two rows.
    pub rows: Vec<Option<status::Row>>,
    pub children: Vec<Opened>,
}

#[cfg(feature = "status-item")]
impl Opened {
    pub fn child(&self, opener: u32) -> Option<&Self> {
        self.children
            .iter()
            .find(|c| c.binding.opener.node == opener)
    }

    fn command(&self, node: u32, generation: u32) -> Option<&Self> {
        if self
            .rows
            .iter()
            .flatten()
            .any(|r| r.takes(node, generation))
            && self.child(node).is_none()
        {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|c| c.command(node, generation))
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn menu_binding(&self, node: u32) -> Option<Binding> {
        self.companion
            .menu_binding(&self.snapshot, node, &self.menus.stack, |n| {
                self.navigation.covered(&self.snapshot, n)
            })
    }

    pub(super) fn activate_menu(&mut self, binding: Binding) {
        if self.companion.panel(binding.root.node).is_some() {
            let closes = |b: &Binding| {
                b.root == binding.root && (binding.hide || b.opener == binding.opener)
            };
            if let Some(depth) = self.menus.stack.iter().position(closes) {
                self.dismiss_menu(depth);
                return;
            }
        }
        let return_to = self.focus.and_then(|id| {
            let mut panels = self.menus.stack.iter().rev();
            let from = panels.find(|b| {
                self.companion.panel(b.root.node).is_some() && self.inside(id, b.root.node)
            })?;
            Some(from.opener.node)
        });
        let manual = |id| self.companion.panel(id).is_some_and(|p| p.manual);
        if self.menus.activate_with(binding, manual) {
            if let Some(opener) = return_to {
                self.return_panel_focus(self.focus, opener);
            }
            self.project_panes();
            self.stale = true;
        }
    }

    fn last_automatic(&self) -> Option<usize> {
        self.menus
            .stack
            .iter()
            .rposition(|b| self.companion.panel(b.root.node).is_none_or(|p| !p.manual))
    }

    /// A press outside keeps its own target. The opener itself toggles on release.
    #[cfg(feature = "status-item")]
    pub(super) fn dismiss_outside_panel(&mut self, x: f32, y: f32, before: Option<u32>) {
        let Some(depth) = self.last_automatic() else {
            return;
        };
        let open = &self.menus.stack[depth];
        let root = open.root.node;
        let opener = open.opener.node;
        if self.companion.panel(root).is_none() || self.pressed == Some(opener) {
            return;
        }
        let inside = self.presented().is_some_and(|p| {
            p.controls.iter().any(|c| {
                c.covers(x.floor() as i32, y.floor() as i32) && self.menus.in_branch(depth, c.node)
            })
        });
        if !inside {
            self.dismiss_menu(depth);
            if self.focus.is_none() {
                self.return_panel_focus(before, opener);
            }
        }
    }

    /// Retire a panel when its anchor leaves view, even while the panel is display:none.
    #[cfg(feature = "status-item")]
    pub fn settle_panel(&mut self) {
        let mut depth = 0;
        while let Some(open) = self.menus.stack.get(depth) {
            let root = open.root.node;
            if self.companion.panel(root).is_some()
                && self
                    .presented()
                    .is_some_and(|p| p.menu_anchor(&self.companion, open).is_none())
            {
                self.dismiss_menu(depth);
            } else {
                depth += 1;
            }
        }
    }

    /// The box beside which the open menu asks to stand.
    #[cfg(feature = "status-item")]
    pub fn menu_anchor(&self) -> Option<u32> {
        self.companion.anchor(self.menus.stack.last()?.root.node)
    }

    /// Whether the menu of this button is open. `None` for an element that opens no menu.
    #[cfg(feature = "status-item")]
    pub fn unfolds(&self, node: u32) -> Option<bool> {
        let popover = self.companion.node(node)?.popover.as_ref()?;
        let opens = popover.target.is_some() && !popover.hide && self.engine.windows_forms();
        opens.then(|| self.menus.stack.iter().any(|b| b.opener.node == node))
    }

    /// Close the menu of this button, if it is open.
    #[cfg(feature = "status-item")]
    pub fn fold(&mut self, node: u32) {
        let mut open = self.menus.stack.iter();
        if let Some(depth) = open.position(|b| b.opener.node == node) {
            self.dismiss_menu(depth);
        }
    }

    /// The menu for the system to show now.
    #[cfg(feature = "status-item")]
    pub fn opened_menu(&self) -> Option<Opened> {
        let binding = self
            .menus
            .stack
            .last()
            .filter(|b| self.companion.system_menu(b.root.node))?;
        self.read_menu(
            binding.clone(),
            &mut Vec::new(),
            &mut self.snapshot.node_count(),
        )
    }

    /// A row can name the same menu as another row, or even an ancestor. Bound the
    /// native tree by the size of the mounted page and stop at a repeated ancestor.
    #[cfg(feature = "status-item")]
    fn read_menu(
        &self,
        binding: Binding,
        path: &mut Vec<u32>,
        remaining: &mut usize,
    ) -> Option<Opened> {
        let root = binding.root.node;
        if path.contains(&root) || path.len() >= 32 {
            return None;
        }
        let page = status::Page {
            snapshot: &self.snapshot,
            companion: &self.companion,
        };
        let mut rows = Vec::new();
        if self.displayed(root) {
            page.rows(root, &mut rows);
        }
        *remaining = remaining.checked_sub(rows.len())?;
        path.push(root);
        let mut children = Vec::new();
        for row in rows.iter_mut().flatten().filter(|r| r.enabled) {
            let target = self
                .companion
                .node(row.node)
                .and_then(|m| m.popover.as_ref());
            if !target.is_some_and(|p| p.target.is_some() && !p.hide) {
                continue;
            }
            let child = self
                .menu_binding(row.node)
                .filter(|b| self.companion.system_menu(b.root.node))
                .and_then(|b| self.read_menu(b, path, remaining));
            match child {
                Some(menu) if menu.rows.iter().any(Option::is_some) => children.push(menu),
                _ => row.enabled = false,
            }
        }
        path.pop();
        Some(Opened {
            serial: self.menus.serial,
            binding,
            rows,
            children,
        })
    }

    /// The system closed the menu with this number. Press the row that the person picked, by its
    /// node and generation, unless it changed after the system showed it.
    #[cfg(feature = "status-item")]
    pub fn close_menu(&mut self, serial: u64, picked: Option<(u32, u32)>) -> Result<(), String> {
        let Some(menu) = self.opened_menu().filter(|menu| menu.serial == serial) else {
            return Ok(());
        };
        if let Some((node, owner)) = picked.and_then(|(node, generation)| {
            menu.command(node, generation).map(|owner| (node, owner))
        }) {
            // Only the system opens a submenu. Its live rows, like those of a status
            // item, are never pressable on the page.
            if owner.binding.root != menu.binding.root {
                self.press_command(node, Event::Press { node })?;
            } else {
                self.press(node)?;
            }
        }
        // The action or the row can have closed it.
        if self.menus.serial == serial {
            self.dismiss_menu(self.menus.stack.len() - 1);
        }
        Ok(())
    }

    /// The hint of `opener`, while both can be shown.
    #[cfg(any(feature = "desktop", feature = "hints"))]
    pub fn hint(&self, opener: u32) -> Option<Binding> {
        self.companion.hint_binding(&self.snapshot, opener, |n| {
            self.navigation.covered(&self.snapshot, n)
        })
    }

    /// Show the hint of `opener`, or none. The presenter owns the delay.
    #[cfg(feature = "desktop")]
    pub(crate) fn show_hint(&mut self, opener: Option<u32>) {
        let hint = opener.and_then(|node| self.hint(node)).map(Box::new);
        if self.menus.hint != hint {
            self.menus.hint = hint;
            self.project_panes();
            self.stale = true;
        }
    }

    pub(super) fn menu_back(&mut self, repeat: bool) -> bool {
        let Some(depth) = self.last_automatic() else {
            return false;
        };
        if !repeat {
            self.dismiss_menu(depth);
        }
        true
    }

    pub(crate) fn dismiss_menu(&mut self, depth: usize) {
        let Some(open) = self.menus.stack.get(depth) else {
            return;
        };
        let panel = self.companion.panel(open.root.node).is_some();
        let opener = open.opener.node;
        self.menus.dismiss_branch(depth);
        if panel {
            self.return_panel_focus(self.focus, opener);
        }
        self.project_panes();
        self.stale = true;
    }

    fn return_panel_focus(&mut self, from: Option<u32>, opener: u32) {
        let hidden = |id| self.menus.hidden(&self.snapshot, &self.companion, id);
        if from.is_some_and(hidden) {
            self.set_focus((!hidden(opener)).then_some(opener));
        }
    }

    pub(super) fn close_dialog(&mut self, id: &str, request: bool) -> Result<(), String> {
        let Some(node) = self.companion.dialog(id) else {
            return Ok(());
        };
        if !self.companion.open_modals.iter().any(|s| s == id) {
            return Ok(());
        }
        if request {
            #[cfg(feature = "dialogs")]
            let opening = self.dialog_opening(id);
            self.prevented = false;
            self.engine.terminal_dialog_event(node, true)?;
            self.settle()?;
            if self.prevented {
                return Ok(());
            }
            // The cancel handler can replace the opening before dismissal.
            #[cfg(feature = "dialogs")]
            if self.dialog_opening(id) != opening {
                return Ok(());
            }
        }
        if self.engine.close_terminal_modal_silently(id) {
            // The close handler can reopen the same dialog before the next frame.
            #[cfg(feature = "dialogs")]
            self.note_closed(id);
            self.engine.terminal_dialog_event(node, false)?;
            self.settle()?;
        }
        Ok(())
    }
}
