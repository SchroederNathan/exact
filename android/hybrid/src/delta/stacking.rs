//! The child list is always in source order. A parent with a different
//! paint order carries an EXZO permutation before the motion payload.

use super::{push_u32, MASK_CHILDREN};
use exact_scene::{PaintOrder, Revision, Snapshot, Table};
use std::collections::BTreeSet;

/// A rank can change without a geometry or child-list edit. Reissue the
/// source list even when the new order is identity, clearing any old sort.
pub(super) fn changed_parents(s: &Snapshot, rev: &Revision, parents: &mut BTreeSet<u32>) {
    for id in rev.stacking.iter().map(|row| row.node).chain(
        rev.removals
            .iter()
            // Replacing a node in place drops its rank without a separate rank removal.
            .filter(|r| r.table == Table::PaintOrder as u32 || r.table == Table::Node as u32)
            .map(|r| r.key as u32),
    ) {
        if let Some(parent) = s.parent(id) {
            parents.insert(parent);
        }
    }
}

pub(super) fn encode(buf: &mut Vec<u8>, s: &Snapshot, entries: &[(u32, u8)]) {
    let order = s.rows::<PaintOrder>();
    if order.is_empty() {
        return;
    }
    let rank = |&c: &u32| order.get(&u64::from(c)).map_or(0, |(row, _)| row.rank);
    let start = buf.len();
    let mut count = 0u32;
    let mut indices = Vec::new();
    for &(parent, mask) in entries {
        if mask & MASK_CHILDREN == 0 {
            continue;
        }
        let Some(item) = s.item(parent) else {
            continue;
        };
        let children = &item.children;
        if children.len() < 2 || children.iter().map(rank).is_sorted() {
            continue;
        }
        if count == 0 {
            buf.extend_from_slice(b"EXZO");
            push_u32(buf, 0);
        }
        count += 1;
        push_u32(buf, parent);
        indices.clear();
        indices.extend(0..children.len());
        indices.sort_by_key(|&i| rank(&children[i]));
        for &i in &indices {
            push_u32(buf, i as u32);
        }
    }
    if count != 0 {
        buf[start + 4..start + 8].copy_from_slice(&count.to_le_bytes());
    }
}
