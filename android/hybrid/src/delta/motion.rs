//! Android presentation channels and gesture targets on the motion tail.

use super::{push_f32, push_u32, BTreeSet, Gesture, Revision, Snapshot, Table, MASK_ALL};

// LLP 1215.005.000 D1. A height handle has an empty DSL. Keep its event
// identity and ancestor distance independent of the optional string table.
pub(super) fn encode_motion(
    buf: &mut Vec<u8>,
    snapshot: &Snapshot,
    patch: Option<&Revision>,
    nodes: &[(u32, u8)],
) {
    use exact_scene::{NativeEvent, Transform};

    let mut keys = BTreeSet::new();
    if let Some(rev) = patch {
        keys.extend(rev.transforms.iter().map(|row| row.node));
        keys.extend(rev.gestures.iter().map(|row| row.node));
        for r in &rev.removals {
            if r.table == Table::Transform as u32 || r.table == Table::Gesture as u32 {
                keys.insert(r.key as u32);
            }
        }
    }
    for &(id, mask) in nodes {
        if (patch.is_none() || mask == MASK_ALL)
            && (snapshot.row::<Transform>(id).is_some()
                || snapshot
                    .row::<Gesture>(id)
                    .is_some_and(|(g, _)| g.target_depth > 0))
        {
            keys.insert(id);
        }
    }
    keys.retain(|id| snapshot.item(*id).is_some());
    if keys.is_empty() {
        return;
    }
    buf.extend_from_slice(b"MOTN");
    push_u32(buf, keys.len() as u32);
    for id in keys {
        let (kind, depth) = match snapshot.row::<Gesture>(id) {
            Some((g, spec)) if g.target_depth > 0 => {
                let kind = if spec.is_empty() {
                    NativeEvent::HeightRelease
                } else {
                    NativeEvent::TransformGeometry
                };
                (kind as u32, g.target_depth)
            }
            _ => (0, 0),
        };
        let t = snapshot.row::<Transform>(id).map(|(t, _)| t);
        let scale = t.map_or(1.0, |t| t.scale);
        let channel = |bit: u32| t.filter(|t| t.transitions & bit != 0);
        let timing = channel(1).map(|t| t.scale_timing);
        for word in [id, kind, depth, t.map_or(0, |t| t.touch_action)] {
            push_u32(buf, word);
        }
        for value in [t.map_or(0.0, |t| t.tx), t.map_or(0.0, |t| t.ty), scale] {
            push_f32(buf, value);
        }
        let mut flags = u32::from(timing.is_some()) | (t.map_or(0, |t| t.transitions & 32) >> 3);
        #[cfg(exact_layout_motion)]
        let channels = [
            (2, channel(16).map(|t| t.layout_timing)),
            (8, channel(4).map(|t| t.translate_timing)),
            (16, channel(2).map(|t| t.opacity_timing)),
        ];
        #[cfg(not(exact_layout_motion))]
        let channels: [(u32, Option<exact_scene::TransitionTiming>); 0] = [];
        for &(flag, _) in channels.iter().filter(|(_, value)| value.is_some()) {
            flags |= flag;
        }
        push_u32(buf, flags);
        encode_timing(buf, timing.unwrap_or_default());
        for curve in channels.into_iter().filter_map(|(_, value)| value) {
            encode_timing(buf, curve);
        }
    }
}

fn encode_timing(buf: &mut Vec<u8>, mut curve: exact_scene::TransitionTiming) {
    // Keep the channel so the canvas settles a running clock even if its target is unchanged.
    if curve.curve == u32::MAX {
        curve = Default::default();
    }
    push_u32(buf, curve.curve);
    push_f32(buf, curve.duration);
    push_f32(buf, curve.delay);
    if curve.curve == 6 {
        for value in [curve.x1, curve.y1, curve.x2, curve.y2] {
            push_f32(buf, value);
        }
    } else {
        for value in [curve.stiffness, curve.damping, curve.mass] {
            push_f32(buf, value);
        }
    }
}
