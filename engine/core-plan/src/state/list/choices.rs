//! Focusable items and labels in a row before it mounts (LLP 1172.015 E11).
use super::*;
use crate::visibility::{word, VISIBILITY_COLUMN};
use crate::vocab::{NodeType, PropId};
use exact_core::layout_seam::LayoutKind;
use exact_core::scene_delta::{has_role_token, Field, StringProperty};
use exact_core::style_ir::StylePropId as P;
use exact_plan::EventKind;

/// An item that takes the focus.
#[derive(Debug, PartialEq)]
pub struct RowItem {
    /// Its place among the items of the row, with those that do not take the focus.
    pub at: usize,
    /// Whether another item of the row holds it, as a branch holds its children.
    pub nested: bool,
    pub label: String,
}

/// What takes an element and everything in it from the keys.
pub const OFF: [PropId; 4] = [
    PropId::AccessibilityElementsHidden,
    PropId::AccessibilityDisabled,
    PropId::Disabled,
    PropId::Inert,
];

/// The roles that end a group, as the hosts have it. A `dialog` element does too.
pub const BOUNDARIES: [&str; 8] = [
    "toolbar",
    "grid",
    "listbox",
    "tree",
    "tablist",
    "radiogroup",
    "menu",
    "dialog",
];

struct Reader<'a> {
    plan: &'a Plan,
    role: &'a str,
    count: usize,
    found: Vec<RowItem>,
}

fn string(node: &Node<Value>, wanted: Field) -> Option<&str> {
    let mut fields = node.fields.iter();
    fields.find_map(|(field, value)| value.as_ref()?.as_str().filter(|_| *field == wanted))
}

fn on(node: &Node<Value>, flags: &[PropId]) -> bool {
    node.fields.iter().any(|(field, value)| {
        let asked = |id| flags.iter().any(|flag| *flag as u16 == id);
        matches!(field, Field::Column(id, _) if asked(*id))
            && matches!(value, Some(Value::Bool(true)))
    })
}

fn hidden(node: &Node<Value>) -> bool {
    on(node, &[PropId::AccessibilityElementsHidden]) || undisplayed(node)
}

fn undisplayed(node: &Node<Value>) -> bool {
    node.fields.iter().any(|(field, value)| {
        matches!(field, Field::Style(P::DISPLAY, _))
            && value.as_ref().and_then(Value::as_str) == Some("none")
    })
}

fn visibility(node: &Node<Value>) -> Option<bool> {
    let mut fields = node.fields.iter();
    let value = fields.find_map(|(field, value)| match field {
        Field::Column(VISIBILITY_COLUMN, _) => value.as_ref(),
        _ => None,
    });
    word(value?.as_str()?)
}

/// The name that the host reads from the mounted item.
#[derive(Default)]
struct Name {
    text: String,
    /// The last part is of the paragraph that the walk is in.
    paragraph: bool,
}

impl Reader<'_> {
    /// A space parts the paragraphs, and none parts the runs of one.
    fn name(&self, node: &Node<Value>, in_text: bool, name: &mut Name) {
        let row = self.plan.nodes.get(node.declaration as usize);
        let text = row.is_some_and(|row| row.node_type == NodeType::Text as u8);
        name.paragraph &= text && in_text;
        let label = string(node, Field::String(StringProperty::Label));
        let label = label.filter(|label| !label.trim_ascii().is_empty());
        let part = label.or_else(|| node.row.text.as_ref()?.as_str());
        if let Some(part) = part.filter(|part| !part.is_empty()) {
            if !name.text.is_empty() && !name.paragraph {
                name.text.push(' ');
            }
            name.text.push_str(part);
            name.paragraph = text;
        }
        if label.is_none() {
            for child in node.children.iter().filter(|child| !hidden(child)) {
                self.name(child, text, name);
            }
        }
    }

    fn member(&self, role: &str) -> bool {
        has_role_token(role, self.role)
            || self.role == "menuitem"
                && (has_role_token(role, "menuitemcheckbox")
                    || has_role_token(role, "menuitemradio"))
    }

    /// Fields, selects and sliders keep their own keys, so they are no items.
    fn focusable(&self, node: &Node<Value>) -> bool {
        let Some(row) = self.plan.nodes.get(node.declaration as usize) else {
            return false;
        };
        if row.node_type == NodeType::Control as u8 {
            let kind = crate::sites::form_control(self.plan, &row);
            return matches!(kind, Some(LayoutKind::Checkbox | LayoutKind::Switch))
                || crate::sites::button(self.plan, &row);
        }
        if row.node_type == NodeType::TextInput as u8 {
            return false;
        }
        if string(node, Field::String(StringProperty::Href)).is_some() {
            return true;
        }
        let mut handlers = row.handlers.iter();
        row.node_type == NodeType::Pressable as u8
            || handlers.any(|h| self.plan.handler(h).event == EventKind::Press)
    }

    fn read(&mut self, node: &Node<Value>, off: bool, visible: bool, nested: bool) {
        let role = string(node, Field::Role).unwrap_or("");
        let dialog = string(node, Field::String(StringProperty::SemanticTag)) == Some("dialog");
        if dialog || BOUNDARIES.iter().any(|word| has_role_token(role, word)) {
            return;
        }
        let off = off || undisplayed(node) || on(node, &OFF);
        let visible = visibility(node).unwrap_or(visible);
        let item = self.member(role);
        if item {
            if !off && visible && self.focusable(node) {
                let mut name = Name::default();
                self.name(node, false, &mut name);
                self.found.push(RowItem {
                    at: self.count,
                    nested,
                    label: name.text,
                });
            }
            self.count += 1;
        }
        // The relationship that `exact_scene::choices::branch` reads from mounted items.
        let (mut branch, mut open) = (false, false);
        for child in &node.children {
            let role = string(child, Field::Role).unwrap_or("");
            let held = branch && has_role_token(role, "group");
            self.read(child, off, visible, nested || item || held);
            if self.member(role) {
                open = on(child, &[PropId::AccessibilityExpanded]);
                branch = true;
            } else {
                branch = open;
            }
        }
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// The mounted rows of a list, in order, and how many rows it has. None if its rows form
    /// sections, which mount a part of a row.
    pub fn list_rows_mounted(&self, id: SlotId) -> Option<(Vec<(SlotId, usize)>, usize)> {
        let list = self.list(id)?;
        let rows = list.mounted.iter().filter_map(|m| match m.child {
            Child::Row(at) => Some((m.slot?, at)),
            Child::Space(..) => None,
        });
        let rows: Vec<_> = rows.collect();
        (!list.sections.grouped()).then_some((rows, list.len()))
    }

    /// The items of a row, mounted or not, that take the focus. Menu items include checkboxes and radio items.
    pub fn row_items(&self, id: SlotId, row: usize, role: &str) -> Option<Vec<RowItem>> {
        let list = self.list(id)?;
        list.get_row(row)?;
        let mut reader = Reader {
            plan: &self.plan,
            role,
            count: 0,
            found: Vec::new(),
        };
        reader.read(&self.evaluate_row(list, row)?.node, false, true, false);
        Some(reader.found)
    }
}
