use crate::sites::{bindings, literal_string};
use crate::support::{VISIBILITY_ID, VISIBILITY_KEY};
use crate::vocab::{NodeType, PropId};
use exact_plan::{BindingKind, BindingsRow, NodesRow, Plan};

pub fn selected(used: &crate::Counts) -> bool {
    used.contains_key(VISIBILITY_KEY)
}

pub fn declaration(b: &BindingsRow) -> bool {
    b.kind == BindingKind::Style && b.id == VISIBILITY_ID
}

/// Scene projection of an admitted declaration. Admission checked the value and its owner.
pub fn at(p: &Plan, id: exact_plan::NodesId) -> bool {
    bindings(p, &p.node(id)).any(|b| declaration(&b))
}

/// The bar preflight reads declarations before admission proves that the label
/// has no children and owns its frame at every mount.
pub fn passive_hidden_text(p: &Plan, n: &NodesRow) -> bool {
    if n.node_type != NodeType::Text as u8 || n.handlers.len != 0 {
        return false;
    }
    let (mut hidden, mut text) = (false, false);
    for b in bindings(p, n) {
        if declaration(&b) {
            if hidden || literal_string(p, b.expr) != Some("hidden") {
                return false;
            }
            hidden = true;
        } else if b.kind == BindingKind::Prop {
            match PropId::from_wire(b.id) {
                Some(PropId::Text) => text = true,
                Some(PropId::TestId | PropId::AccessibilityLabel) => {}
                _ => return false,
            }
        }
    }
    hidden && text
}
