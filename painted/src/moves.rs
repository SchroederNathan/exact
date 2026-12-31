//! Which boxes are elsewhere than the layout puts them.
use exact_scene::{KeyframeAnim, Snapshot, Transform};

/// Whether the row of a box that stays in its place says only how its corners curve.
pub fn stays(row: &Transform) -> bool {
    row.continuous != 0 && row.touch_action == 0 && row.transitions == 0 && !moved(row)
}

/// The boxes that are elsewhere than the layout puts them, and those with an animation. One with only a
/// `transition` is in its place until it changes.
pub fn movers(s: &Snapshot) -> impl Iterator<Item = u32> + '_ {
    let rows = s.rows::<Transform>().values();
    let elsewhere = rows.filter(|(row, _)| moved(row));
    let animated = s.rows::<KeyframeAnim>().values();
    elsewhere
        .map(|(row, _)| row.node)
        .chain(animated.map(|(row, _)| row.node))
}

/// Whether a box is elsewhere than the layout puts it. The row of one that is not says how it goes there.
pub(crate) fn moved(row: &Transform) -> bool {
    let by = [row.tx, row.ty, row.tx_pct, row.ty_pct, row.tz, row.angle];
    let moved = by != [0.; 6] || [row.scale, row.scale_y] != [1.; 2];
    #[cfg(exact_box_transforms)]
    let moved = moved || row.has_list != 0;
    moved
}
