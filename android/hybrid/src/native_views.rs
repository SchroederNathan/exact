//! Opt-in `EXNV` native-view delta wire tail for `android/hybrid` (`LLP 1024`, `P9`).
//!
//! Only compiled when `--cfg exact_native_views` is enabled (and `exact_native` carries
//! `Table::NativeViewData`), keeping zero native-view bytes on apps without custom views.

use exact_scene::{Kind, NativeViewData, Revision, Snapshot, Table};
use std::collections::{BTreeMap, BTreeSet};

/// 4-byte magic (`0x45584E56u32` encoded little-endian as `[0x56, 0x4E, 0x58, 0x45]`, matching
/// `EXVD`/`EXDG` tail tags) identifying the trailing native-view table in a delta frame.
pub const NATIVE_VIEW_TAIL_MAGIC: u32 = 0x4558_4E56;

/// Decoded native-view row emitted over the `EXNV` delta tail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeViewTailRow {
    pub node: u32,
    pub tag: String,
    pub props_json: String,
}

/// Decoded `EXNV` delta tail payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeViewTail {
    pub whole: bool,
    pub upserts: Vec<NativeViewTailRow>,
    pub removals: Vec<u32>,
}

/// Split a `Table::NativeViewData` payload (`"{tag}\0{props_json}"`) into `(tag, props_json)`.
pub(crate) fn split_payload(payload: &str) -> (&str, &str) {
    match payload.split_once('\0') {
        Some((tag, props)) if !props.is_empty() => (tag, props),
        Some((tag, _)) => (tag, "{}"),
        None => (payload, "{}"),
    }
}

/// Dynamic ABI export verified directly in shipped stripped `libexact_android.so` by
/// `verify-hybrid` (`P9`, `P13`). Compiled out when `--cfg exact_native_views` is absent.
#[no_mangle]
pub extern "system" fn Java_exact_android_ExactNativeViewHost_nativeCapability() -> i32 {
    1
}

/// Return true when `rev` can affect any live or newly appearing native view's ancestor path
/// `(inert, covered)` flags, avoiding ancestor walks on unrelated or props-only mutations.
pub(crate) fn rev_touches_native_view_paths(
    snapshot: &Snapshot,
    live_native_views: &BTreeSet<u32>,
    live_flags: &BTreeMap<u32, (bool, bool)>,
    rev: &Revision,
) -> bool {
    !rev.entries.is_empty()
        || !rev.covered.is_empty()
        || rev.native_views.iter().any(|row| {
            live_native_view_payload(snapshot, row.node).is_some()
                != live_native_views.contains(&row.node)
        })
        || rev.removals.iter().any(|r| {
            r.table == Table::Entry as u32
                || r.table == Table::Covered as u32
                || (r.table == Table::NativeViewData as u32
                    && live_native_views.contains(&(r.key as u32)))
                || ((r.table == Table::Node as u32 || r.table == Table::Authored as u32)
                    && live_flags.contains_key(&(r.key as u32)))
        })
        || rev.roles.iter().any(|a| live_flags.contains_key(&a.node))
        || rev.nodes.iter().any(|n| {
            n.kind == Kind::NativeView as u32
                || live_flags.contains_key(&n.node)
                || snapshot
                    .item(n.node)
                    .is_some_and(|i| i.children.iter().any(|c| live_flags.contains_key(c)))
        })
}

fn node_covered(snapshot: &Snapshot, cover_roots: &BTreeSet<u32>, id: u32) -> bool {
    cover_roots.contains(&id)
        || snapshot
            .row::<exact_scene::Authored>(id)
            .is_some_and(|(a, _)| a.state & exact_scene::state::DISPLAYNONE != 0)
}

/// Collect every node on any live or newly appearing native view's ancestor path (including the
/// native view itself) whose wire-encoded `(inert, covered)` state differs from `sent_flags`.
/// Matches `delta.rs` (`covered = cover_roots.contains(&id) || ax & DISPLAYNONE != 0`,
/// `inert = covered || authored_inert(id)`)
/// so non-entry `authored_inert` toggles and late-mounted native views under stale ancestors always
/// receive `MASK_GEOM` without re-encoding unaffected descendants on route cover transitions.
pub(crate) fn collect_native_view_flag_updates(
    snapshot: &Snapshot,
    cover_roots: &BTreeSet<u32>,
    rev: Option<&Revision>,
    live_native_views: &BTreeSet<u32>,
    sent_flags: &BTreeMap<u32, (bool, bool)>,
) -> Vec<u32> {
    let mut visited = BTreeSet::new();
    let mut dirty = Vec::new();
    let mut walk_path = |nv_id: u32, force_self: bool| {
        if snapshot.item(nv_id).is_none() {
            return;
        }
        if force_self {
            dirty.push(nv_id);
        }
        let mut cur = Some(nv_id);
        for _ in 0..=crate::MAX_SCENE_DEPTH {
            let Some(id) = cur else { break };
            if id == 0 || !visited.insert(id) {
                break;
            }
            let covered = node_covered(snapshot, cover_roots, id);
            let now = (covered || snapshot.authored_inert(id), covered);
            if sent_flags.get(&id) != Some(&now) {
                dirty.push(id);
            }
            cur = snapshot.parent(id);
        }
    };
    for &nv_id in live_native_views {
        walk_path(nv_id, live_native_view_payload(snapshot, nv_id).is_none());
    }
    if let Some(rev) = rev {
        for row in &rev.native_views {
            let flipped = live_native_view_payload(snapshot, row.node).is_some()
                != live_native_views.contains(&row.node);
            walk_path(row.node, flipped);
        }
        for n in &rev.nodes {
            if n.kind == Kind::NativeView as u32 {
                walk_path(n.node, false);
            }
        }
    }
    dirty
}

/// Snapshot the wire-encoded `(inert, covered)` state along every live native view's ancestor path
/// so subsequent incremental deltas detect non-entry `authored_inert` and cover-root transitions.
pub(crate) fn record_native_view_path_flags(
    snapshot: &Snapshot,
    cover_roots: &BTreeSet<u32>,
    live_native_views: &BTreeSet<u32>,
    sent_flags: &mut BTreeMap<u32, (bool, bool)>,
) {
    sent_flags.clear();
    for &nv_id in live_native_views {
        if snapshot.item(nv_id).is_none() {
            continue;
        }
        let mut cur = Some(nv_id);
        for _ in 0..=crate::MAX_SCENE_DEPTH {
            let Some(id) = cur else { break };
            if id == 0 || sent_flags.contains_key(&id) {
                break;
            }
            let covered = node_covered(snapshot, cover_roots, id);
            sent_flags.insert(id, (covered || snapshot.authored_inert(id), covered));
            cur = snapshot.parent(id);
        }
    }
}

pub(crate) fn live_native_view_payload<'a>(snapshot: &'a Snapshot, id: u32) -> Option<&'a str> {
    snapshot
        .item(id)
        .filter(|item| item.node.kind == Kind::NativeView as u32)
        .and_then(|_| snapshot.row::<NativeViewData>(id))
        .map(|(_, payload)| payload.as_str())
        .filter(|payload| !payload.is_empty())
}

/// Encode incremental or whole `NativeViewData` rows into `buf` as an `EXNV` tail block.
///
/// Returns `true` when the live native-view ID set changed (insertion, removal, or whole rebuild).
/// Always appends the tail when `whole` is true with live native views or when any native view
/// was added, updated, or removed; appends zero bytes on unrelated deltas (`P1`).
#[inline(never)]
pub(crate) fn encode_native_views_tail(
    buf: &mut Vec<u8>,
    whole: bool,
    rev: Option<&Revision>,
    snapshot: &Snapshot,
    node_entries: &[(u32, u8)],
    live_native_views: &mut BTreeSet<u32>,
) -> bool {
    let mut upserts = BTreeMap::new();
    let mut removals = BTreeSet::new();
    let mut live_set_changed = whole;
    if whole {
        live_native_views.clear();
    }
    let delta = rev.filter(|_| !whole);
    if let Some(rev) = delta {
        for row in &rev.removals {
            let id = row.key as u32;
            if (row.table == Table::NativeViewData as u32 || row.table == Table::Node as u32)
                && live_native_views.contains(&id)
                && live_native_view_payload(snapshot, id).is_none()
            {
                live_native_views.remove(&id);
                removals.insert(id);
            }
        }
    }
    // An explicit props write must reach an existing mount. Geometry alone only
    // needs a payload for a new mount.
    let writes = delta
        .into_iter()
        .flat_map(|r| &r.native_views)
        .map(|row| (row.node, true));
    for (id, update) in writes.chain(node_entries.iter().map(|&(id, _)| (id, false))) {
        if !update && upserts.contains_key(&id) {
            continue;
        }
        if let Some(payload) = live_native_view_payload(snapshot, id) {
            let fresh = live_native_views.insert(id);
            live_set_changed |= fresh;
            if update || fresh {
                upserts.insert(id, split_payload(payload));
            }
        } else if !whole && live_native_views.remove(&id) {
            removals.insert(id);
        }
    }
    live_set_changed |= !removals.is_empty();
    if upserts.is_empty() && removals.is_empty() {
        return live_set_changed;
    }

    let rem_len = u32::try_from(removals.len()).expect("EXNV removals length fits in u32");
    let upsert_len = u32::try_from(upserts.len()).expect("EXNV upserts length fits in u32");
    buf.extend_from_slice(&NATIVE_VIEW_TAIL_MAGIC.to_le_bytes());
    buf.push(u8::from(whole));
    buf.extend_from_slice(&rem_len.to_le_bytes());
    for id in removals {
        buf.extend_from_slice(&id.to_le_bytes());
    }
    buf.extend_from_slice(&upsert_len.to_le_bytes());
    for (id, (tag, props_json)) in upserts {
        buf.extend_from_slice(&id.to_le_bytes());
        for field in [tag, props_json] {
            let len = u32::try_from(field.len()).expect("EXNV field length fits in u32");
            buf.extend_from_slice(&len.to_le_bytes());
            buf.extend_from_slice(field.as_bytes());
        }
    }
    live_set_changed
}

/// Decode an `EXNV` tail block starting at `slice[0..]` (for hostless tests and wire checks).
pub fn decode_native_views_tail(slice: &[u8]) -> Option<NativeViewTail> {
    let (tail, used) = decode_native_views_tail_prefix(slice)?;
    (used == slice.len()).then_some(tail)
}

/// Decode one EXNV block without consuming a later optional table.
pub fn decode_native_views_tail_prefix(slice: &[u8]) -> Option<(NativeViewTail, usize)> {
    let mut r = crate::wire::Reader::block(slice, NATIVE_VIEW_TAIL_MAGIC)?;
    let whole = match r.byte()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    // A node can occur at most once, even across the two lists.
    let mut seen = BTreeSet::new();
    let mut unique = |id| seen.insert(id).then_some(id);
    let removals = r.rows(4, |r| unique(r.word()?))?;
    let upserts = r.rows(12, |r| {
        Some(NativeViewTailRow {
            node: unique(r.word()?)?,
            tag: r.text()?,
            props_json: r.text()?,
        })
    })?;
    let tail = NativeViewTail {
        whole,
        upserts,
        removals,
    };
    Some((tail, slice.len() - r.remaining()))
}

#[cfg(test)]
#[path = "native_views_tests.rs"]
mod tests;
