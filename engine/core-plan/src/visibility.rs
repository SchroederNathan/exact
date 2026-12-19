use crate::support::{VISIBILITY_ID, VISIBILITY_KEY};
use crate::vocab::{NodeType, PropId};
use exact_plan::{BindingKind, BindingsRow, NodesRow, Opcode, Plan, StrId};

pub fn selected(used: &crate::Counts) -> bool {
    used.contains_key(VISIBILITY_KEY)
}

pub fn declaration(b: &BindingsRow) -> bool {
    b.kind == BindingKind::Style && b.id == VISIBILITY_ID
}

/// Scene projection of an admitted declaration. Admission checked the value and its owner.
pub fn at(p: &Plan, id: exact_plan::NodesId) -> bool {
    p.node(id)
        .bindings
        .iter()
        .any(|b| declaration(&p.binding(b)))
}

/// The bar preflight reads declarations before admission proves that the label
/// has no children and owns its frame at every mount.
pub fn passive_hidden_text(p: &Plan, n: &NodesRow) -> bool {
    if n.node_type != NodeType::Text as u8 || n.handlers.len != 0 {
        return false;
    }
    let (mut hidden, mut text) = (false, false);
    for id in n.bindings.iter() {
        let b = p.binding(id);
        if declaration(&b) {
            if hidden
                || !crate::direct(&p.code_at(b.expr), Opcode::Str)
                    .is_some_and(|s| p.str(StrId(s)) == "hidden")
            {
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
