//! A bottom bar and its scroller share a layout parent, even inside a sheet.
use super::*;
#[cfg(exact_native)]
use exact_core::scene_delta::PendingChange;
use exact_core::scene_delta::ReaderProjection;
#[cfg(exact_native)]
use exact_scene::ScrollPolicy;

fn bar<R>(row: &TextNode, read: impl FnOnce(&str, f32) -> R) -> Option<R> {
    let set = row.properties.carried()?;
    let text = carried::column_text(set.as_ref(), PropId::ScrollContentInset)?;
    text.with_str(|value| {
        let (id, gap) = exact_schema::safe_area::bottom_bar(value)?;
        Some(read(id, gap))
    })
}

fn siblings(reader: &ReaderProjection, row: &TextNode) -> impl Iterator<Item = SlotId> {
    let order = row
        .layout
        .and_then(|l| l.parent)
        .map(|p| reader.child_order(p))
        .unwrap_or_default();
    let id = row.id;
    (0..order.len()).filter_map(move |i| order.get(i).filter(|&s| s != id))
}

/// Overlapping bars occupy one band. Only the document needs the gap after
/// its last row, so measure the content and indicator reservations separately.
pub(crate) fn reservation(reader: &ReaderProjection, port: &TextNode) -> (f32, f32) {
    let Some(id) = port.properties.string(StringProperty::Id) else {
        return (0., 0.);
    };
    let (mut content, mut track) = (0f32, 0f32);
    for slot in siblings(reader, port) {
        reader.with_row(slot, |row| {
            if row
                .layout
                .is_none_or(|layout| layout.display == Display::None)
            {
                return;
            }
            bar(row, |target, gap| {
                if id == target {
                    let height = row.frame()[3];
                    if height > 0. {
                        content = content.max(height + gap);
                        track = track.max(height);
                    }
                }
            });
        });
    }
    (content, track)
}

#[cfg(exact_native)]
pub(super) fn reserve(
    reader: &ReaderProjection,
    port: &TextNode,
    node: u32,
    sides: &mut exact_scene::Sides,
) {
    let (content, track) = reservation(reader, port);
    if track > 0. {
        let (policy, _) = sides.scroll_policies.entry(node.into()).or_insert_with(|| {
            (
                ScrollPolicy {
                    node,
                    ..Default::default()
                },
                String::new(),
            )
        });
        policy.content_bottom += content;
        policy.vertical_bottom += track;
    }
}

/// A mounted bar can change targets without moving either port. A former
/// target still has a policy in the last scene, even if it has no margins.
#[cfg(exact_native)]
pub(crate) fn refresh(
    reader: &ReaderProjection,
    numbers: &NodeNumbers,
    last: &Projection,
    change: &mut PendingChange,
) {
    let mut ports = BTreeSet::new();
    let mut include = |row: &TextNode| {
        bar(row, |target, _| {
            for id in siblings(reader, row) {
                let Some(at) = last.rows.index(id) else {
                    continue;
                };
                let node = last.tables.items[at].node.node;
                if last.tables.sides.scroll_policies.contains_key(&node.into())
                    || reader.with_row(id, |sibling| {
                        sibling
                            .properties
                            .string(StringProperty::Id)
                            .is_some_and(|name| name == target)
                    }) == Some(true)
                {
                    ports.insert(id);
                }
            }
        });
    };
    change.updated.iter().for_each(&mut include);
    for &id in &change.created {
        reader.with_row(id, &mut include);
    }
    if !change.removed.is_empty() {
        for (policy, _) in last.tables.sides.scroll_policies.values() {
            let Some(id) = numbers.id(policy.node) else {
                continue;
            };
            if let Some(Some(parent)) = reader.with_row(id, |row| row.layout?.parent) {
                if change.parents.contains(&parent) {
                    ports.insert(id);
                }
            }
        }
    }
    for id in ports {
        if let Err(at) = change.updated.binary_search_by_key(&id, |row| row.id) {
            if let Some(row) = reader.get(id) {
                change.updated.insert(at, row);
            }
        }
    }
}
