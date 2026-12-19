//! Opt-in `EXVC` vector-paint delta wire tail for `android/hybrid` (`vectors.bin`, `P9`).
//!
//! Only compiled when `--cfg exact_vectors` is enabled, keeping zero vector bytes on
//! non-vector Android APKs.

use crate::{
    delta::{rgba_to_argb, MASK_CHILDREN, MASK_PAINT},
    MAX_SCENE_DEPTH,
};
#[cfg(exact_bound_path)]
use base64::{engine::general_purpose::STANDARD, Engine as _};
use exact_scene::{Kind, Revision, Snapshot, Table, VectorPaint};
#[cfg(exact_bound_path)]
use exact_vector::record::RUNTIME_MAX_WIRE_BYTES;
use std::collections::{BTreeMap, BTreeSet};

/// 4-byte magic (`"EXVC"`) identifying the trailing inline-SVG vector paint table in a delta frame.
pub const VECTOR_TAIL_MAGIC: u32 = 0x4558_5643;

#[cfg(exact_bound_path)]
pub const PATH_REPLACE: u8 = 8;
#[cfg(exact_bound_path)]
pub const PATH_RETAIN: u8 = 16;

/// Per-part dynamic paint override relative to an `<svg>` root's plan site.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(exact_bound_path), derive(Copy))]
pub struct VectorPartOverride {
    pub rel_site: u32,
    /// Bit 0 = fill set, bit 1 = stroke set, bit 2 = currentColor set.
    pub flags: u8,
    pub fill_argb: u32,
    pub stroke_argb: u32,
    pub current_argb: u32,
    /// PATH_REPLACE carries one parsed record. PATH_RETAIN reuses that instance's
    /// last outline. Neither flag clears a bound outline, including invalid data.
    #[cfg(exact_bound_path)]
    pub path: Vec<u8>,
}

/// Decoded vector root row emitted over the `EXVC` delta tail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorTailRow {
    pub node: u32,
    pub site: u32,
    /// Bit 0 = effective dark scheme, bit 1 = explicit `currentColor` set.
    pub flags: u8,
    pub current_argb: u32,
    pub overrides: Vec<VectorPartOverride>,
}

fn find_svg_root(snapshot: &Snapshot, start: u32) -> Option<u32> {
    let mut cur = Some(start);
    for _ in 0..MAX_SCENE_DEPTH {
        let id = cur?;
        if snapshot
            .item(id)
            .is_some_and(|item| item.node.kind == Kind::Svg as u32)
        {
            return Some(id);
        }
        cur = snapshot.parent(id);
    }
    None
}

fn build_svg_row(
    snapshot: &Snapshot,
    svg_id: u32,
    dark: bool,
    #[cfg(exact_bound_path)] changed: Option<&BTreeSet<u32>>,
) -> Option<VectorTailRow> {
    let (root, _) = snapshot.row::<VectorPaint>(svg_id)?;
    let colour = |present, light, night| {
        if present == 0 {
            0
        } else {
            rgba_to_argb(if dark { night } else { light })
        }
    };
    let mut overrides = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut stack = vec![svg_id];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        if let Some(item) = snapshot.item(id) {
            stack.extend(&item.children);
        }
        let Some((vp, _payload)) = snapshot.row::<VectorPaint>(id) else {
            continue;
        };
        let Some(rel_site) = vp.site.checked_sub(root.site) else {
            continue;
        };
        let flags = u8::from(vp.fill != 0)
            | (u8::from(vp.stroke != 0) << 1)
            | (u8::from(vp.current != 0) << 2);
        #[cfg(exact_bound_path)]
        let (flags, path) = if _payload.is_empty() {
            (flags, Vec::new())
        } else if changed.is_some_and(|nodes| !nodes.contains(&id)) {
            (flags | PATH_RETAIN, Vec::new())
        } else {
            // VectorPaint stores the bounded path_wire record in its scene string.
            let path = (_payload.len() <= RUNTIME_MAX_WIRE_BYTES.div_ceil(3) * 4)
                .then(|| STANDARD.decode(_payload).ok())
                .flatten()
                .filter(|p| p.len() <= RUNTIME_MAX_WIRE_BYTES)
                .unwrap_or_default();
            (flags | if path.is_empty() { 0 } else { PATH_REPLACE }, path)
        };
        overrides.insert(
            rel_site,
            VectorPartOverride {
                rel_site,
                flags,
                fill_argb: colour(vp.fill, vp.fill_light, vp.fill_dark),
                stroke_argb: colour(vp.stroke, vp.stroke_light, vp.stroke_dark),
                current_argb: colour(vp.current, vp.light, vp.dark),
                #[cfg(exact_bound_path)]
                path,
            },
        );
    }
    Some(VectorTailRow {
        node: svg_id,
        site: root.site,
        flags: u8::from(dark) | (u8::from(root.current != 0) << 1),
        current_argb: colour(root.current, root.light, root.dark),
        overrides: overrides.into_values().collect(),
    })
}

/// Encode incremental or whole `VectorPaint` rows for `Kind::Svg` nodes into `buf` as an `EXVC`
/// tail block. Writes 0 bytes when no vector nodes changed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_vector_tail(
    buf: &mut Vec<u8>,
    whole: bool,
    rev: Option<&Revision>,
    snapshot: &Snapshot,
    node_entries: &[(u32, u8)],
    host_dark: bool,
    ignore_colour_scope: bool,
    live_vectors: &mut BTreeSet<u32>,
) {
    let mut dirty = BTreeMap::new();
    let mut removals = BTreeSet::new();
    #[cfg(exact_bound_path)]
    let mut changed = BTreeSet::new();
    if whole {
        live_vectors.clear();
    } else if let Some(rev) = rev {
        for row in &rev.vectors {
            #[cfg(exact_bound_path)]
            changed.insert(row.node);
            if let Some(root) = find_svg_root(snapshot, row.node) {
                dirty.entry(root).or_insert(false);
            }
        }
        for r in &rev.removals {
            if r.table != Table::VectorPaint as u32 && r.table != Table::Node as u32 {
                continue;
            }
            let id = r.key as u32;
            if live_vectors.remove(&id) {
                removals.insert(id);
            }
            if let Some(root) = find_svg_root(snapshot, id) {
                dirty.insert(root, true);
            }
        }
    }
    // A retained shape may share a baked drawing with other roots. Resend the
    // complete instance on a replacement or subtree change, never a stale path.
    for &(id, mask) in node_entries {
        if !whole && mask & (MASK_PAINT | MASK_CHILDREN) == 0 {
            continue;
        }
        let Some(item) = snapshot.item(id) else {
            continue;
        };
        if item.node.kind == Kind::Svg as u32 {
            let full = whole || mask & MASK_CHILDREN != 0 || !live_vectors.contains(&id);
            *dirty.entry(id).or_default() |= full;
        } else if !whole && mask & MASK_CHILDREN != 0 && item.node.kind == Kind::SvgPart as u32 {
            if let Some(root) = find_svg_root(snapshot, id) {
                dirty.insert(root, true);
            }
        }
    }
    let mut upserts = Vec::new();
    for (id, _full) in dirty {
        let dark = effective_dark(snapshot, id, host_dark, ignore_colour_scope);
        if let Some(row) = build_svg_row(
            snapshot,
            id,
            dark,
            #[cfg(exact_bound_path)]
            (!_full && live_vectors.contains(&id)).then_some(&changed),
        ) {
            live_vectors.insert(id);
            removals.remove(&id);
            upserts.push(row);
        }
    }
    if upserts.is_empty() && removals.is_empty() {
        return;
    }
    buf.extend_from_slice(&VECTOR_TAIL_MAGIC.to_le_bytes());
    buf.push(u8::from(whole));
    buf.extend_from_slice(&(removals.len() as u32).to_le_bytes());
    for id in removals {
        buf.extend_from_slice(&id.to_le_bytes());
    }
    buf.extend_from_slice(&(upserts.len() as u32).to_le_bytes());
    for row in upserts {
        buf.extend_from_slice(&row.node.to_le_bytes());
        buf.extend_from_slice(&row.site.to_le_bytes());
        buf.push(row.flags);
        buf.extend_from_slice(&row.current_argb.to_le_bytes());
        buf.extend_from_slice(&(row.overrides.len() as u32).to_le_bytes());
        for ov in row.overrides {
            buf.extend_from_slice(&ov.rel_site.to_le_bytes());
            buf.push(ov.flags);
            buf.extend_from_slice(&ov.fill_argb.to_le_bytes());
            buf.extend_from_slice(&ov.stroke_argb.to_le_bytes());
            buf.extend_from_slice(&ov.current_argb.to_le_bytes());
            #[cfg(exact_bound_path)]
            if ov.flags & PATH_REPLACE != 0 {
                buf.extend_from_slice(&(ov.path.len() as u32).to_le_bytes());
                buf.extend_from_slice(&ov.path);
            }
        }
    }
}

/// Decoded `EXVC` vector delta wire tail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorTail {
    pub whole: bool,
    pub removals: Vec<u32>,
    pub upserts: Vec<VectorTailRow>,
}

/// Decode an `EXVC` tail starting at its 4-byte magic. Returns `None` on mismatch or truncation.
pub fn decode_vector_tail(bytes: &[u8]) -> Option<VectorTail> {
    let mut r = crate::wire::Reader::block(bytes, VECTOR_TAIL_MAGIC)?;
    let whole = match r.byte()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let removals = r.rows(4, |r| r.word())?;
    let upserts = r.rows(17, |r| {
        let node = r.word()?;
        let site = r.word()?;
        let flags = r.byte()?;
        if flags > 3 {
            return None;
        }
        let current_argb = r.word()?;
        let overrides = r.rows(17, |r| {
            let rel_site = r.word()?;
            let flags = r.byte()?;
            let fill_argb = r.word()?;
            let stroke_argb = r.word()?;
            let current_argb = r.word()?;
            #[cfg(not(exact_bound_path))]
            if flags > 7 {
                return None;
            }
            #[cfg(exact_bound_path)]
            let path = match flags & !7 {
                0 => Vec::new(),
                PATH_RETAIN if !whole => Vec::new(),
                PATH_REPLACE => {
                    let n = r.word()? as usize;
                    if n > RUNTIME_MAX_WIRE_BYTES {
                        return None;
                    }
                    let record = r.take(n)?;
                    let parsed = exact_vector::record::decode_runtime(record).ok()?;
                    if parsed.nodes.len() != 1
                        || !parsed.rows.is_empty()
                        || !matches!(
                            &parsed.nodes[0].shape.as_ref()?.geometry,
                            exact_vector::record::Geometry::Path(segments) if !segments.is_empty()
                        )
                    {
                        return None;
                    }
                    record.to_vec()
                }
                _ => return None,
            };
            Some(VectorPartOverride {
                rel_site,
                flags,
                fill_argb,
                stroke_argb,
                current_argb,
                #[cfg(exact_bound_path)]
                path,
            })
        })?;
        Some(VectorTailRow {
            node,
            site,
            flags,
            current_argb,
            overrides,
        })
    })?;
    Some(VectorTail {
        whole,
        removals,
        upserts,
    })
}

fn effective_dark(
    snapshot: &Snapshot,
    node: u32,
    host_dark: bool,
    ignore_colour_scope: bool,
) -> bool {
    #[cfg(exact_native)]
    {
        crate::material::effective_dark(snapshot, node, host_dark, ignore_colour_scope)
    }
    #[cfg(not(exact_native))]
    {
        let _ = (snapshot, node, ignore_colour_scope);
        host_dark
    }
}
