//! CSS visibility is inherited through the mounted tree, including component calls.
use super::*;
use exact_core::scene_delta::{columns::Value, Properties, ReaderProjection};
use exact_core_plan::visibility::{word, VISIBILITY_COLUMN};

pub(crate) fn declared(properties: &Properties) -> Option<bool> {
    let columns = properties.carried()?;
    let Value::Str(text) = columns.get(VISIBILITY_COLUMN)? else {
        return None;
    };
    text.with_str(word)
}

pub(crate) fn hidden(reader: &ReaderProjection, id: SlotId) -> bool {
    let mut own = None;
    reader.ancestor(id, |slot| {
        own = reader
            .with_row(slot, |row| declared(&row.properties))
            .flatten();
        own.is_some()
    });
    own == Some(false)
}

/// The box that keeps the frame of a hidden element. Inertness covers children too, so only a leaf
/// or a control that owns its caption can take it unconditionally.
pub(super) fn empty_box(
    host: &HostRow,
    site: &Site,
    generation: u32,
    [x, y, width, height]: [f32; 4],
) -> Node {
    let inert = host.children.is_empty()
        || site.node_type != NodeType::View as u8
        || host.row.properties.flag(PropId::Inert as u16) == Some(true);
    let flags = if inert {
        exact_scene::flag::AUTHOREDINERT
    } else {
        0
    };
    let kind = Kind::Box as u32;
    Node::new(host.node, generation, kind, flags, x, y, width, height)
}

pub(crate) fn changed(core: &exact_core::CoreSession, id: SlotId) -> bool {
    core.pending_properties_differ(id, |old, new| declared(old) != declared(new))
}

/// Only descendants up to the next declaration inherit the change. Newly
/// mounted nodes already read the new value on their first projection.
pub(crate) fn inherit(
    core: &exact_core::CoreSession,
    last: &Projection,
    updates: &mut Vec<TextNode>,
) {
    use exact_core::SmallSort;
    let reader = core.reader();
    let mut pending = Vec::new();
    for row in updates.iter() {
        if changed(core, row.id) {
            reader.append_children(row.id, &mut pending);
        }
    }
    let original = updates.len();
    while let Some(id) = pending.pop() {
        if last.rows.index(id).is_none() {
            continue;
        }
        let Some(row) = reader.get(id) else { continue };
        if declared(&row.properties).is_none() {
            reader.append_children(id, &mut pending);
            updates.push(row);
        }
    }
    if updates.len() != original {
        updates.small_sort_by_key(|row| row.id);
        updates.dedup_by_key(|row| row.id);
    }
}
