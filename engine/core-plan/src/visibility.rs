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

/// The build-time style check runs before plan admission verifies the child lists.
pub fn carried(p: &Plan, n: &NodesRow, b: &BindingsRow) -> bool {
    declaration(b) && hidden_label(p, n)
}

/// A paragraph can draw its descendants' glyphs. Only an independent label
/// can suppress all of its drawing and accessibility rows at its own site.
pub fn hidden_label(p: &Plan, n: &NodesRow) -> bool {
    admits_label::<{ u32::MAX }>(p, n)
}

pub(super) fn admits_label<const SELECT: u32>(p: &Plan, n: &NodesRow) -> bool {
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
    let independent = |id| {
        let kind = p.node(id).node_type;
        kind == NodeType::View as u8 || kind == NodeType::ScrollView as u8
    };
    hidden
        && text
        && match crate::sites::enclosing_row(p, n) {
            Some(parent) => independent(parent),
            None if n.arm.is_none() => true,
            None if SELECT & crate::COMPONENTS != 0 => {
                let parents = crate::sites::ancestors_until(p, None, n.arm, None, |_| true);
                !parents.is_empty() && parents.into_iter().all(independent)
            }
            None => false,
        }
}
