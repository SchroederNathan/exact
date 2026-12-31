//! What `clip-path: inset()` leaves of a text or a button.
use crate::Frame;
use exact_scene::Snapshot;

/// What shows of a node whose frame in the window is `frame`, if the app cuts it. Only the scene of a
/// build whose app does has the rows.
#[cfg(exact_inset_clip)]
pub(crate) fn inset(s: &Snapshot, node: u32, (x, y, width, height): Frame) -> Option<Frame> {
    let (row, _) = s.row::<exact_scene::InsetClip>(node)?;
    let edge = |at: f32, bit: u32, of: f32| match row.percent & bit {
        0 => at,
        _ => at / 100. * of,
    };
    let (left, top) = (edge(row.left, 8, width), edge(row.top, 1, height));
    let right = width - edge(row.right, 2, width);
    let bottom = height - edge(row.bottom, 4, height);
    let (width, height) = ((right - left).max(0.), (bottom - top).max(0.));
    Some((x + left, y + top, width, height))
}

/// Whether the app cuts any.
#[cfg(exact_inset_clip)]
pub(crate) fn has_insets(s: &Snapshot) -> bool {
    !s.rows::<exact_scene::InsetClip>().is_empty()
}

#[cfg(not(exact_inset_clip))]
pub(crate) fn inset(_: &Snapshot, _: u32, _: Frame) -> Option<Frame> {
    None
}

#[cfg(not(exact_inset_clip))]
pub(crate) fn has_insets(_: &Snapshot) -> bool {
    false
}
