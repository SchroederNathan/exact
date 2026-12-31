//! The atoms, decorations, Markdown and line room of a text or a field.
use super::*;

pub fn field_decorations(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::Decorations)
}

/// Whether a text or a field supplies faces for its atoms, which need a reader on the host.
pub fn atom_faces(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::AtomFaces)
}

/// Select the font descriptor lookup only for a plan that requests it.
pub fn font_leading(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(requests_leading(plan))
}

/// Whether a text can have room between lines that keep their height.
pub fn line_room(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(gaps_lines(plan))
}

/// Whether a text can show Markdown.
pub fn shows_markdown(plan: &Plan) -> bool {
    native_tables::node_has(
        plan,
        exact_schema::NodeType::Text,
        crate::vocab::PropId::Markup,
    )
}

/// Whether a press on a pill runs an action.
pub fn atom_press(plan: &Plan) -> bool {
    atom_faces(plan)
        && plan
            .handlers
            .iter()
            .any(|h| h.event == exact_plan::EventKind::Atompress)
}

/// Whether a field supplies them, which draws and edits its atoms as pills.
pub fn field_atoms(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node.node_type == exact_schema::NodeType::TextInput as u8
            && sites::node_bindings(plan, &node).any(|b| b.is_prop(crate::vocab::PropId::AtomFaces))
    })
}
