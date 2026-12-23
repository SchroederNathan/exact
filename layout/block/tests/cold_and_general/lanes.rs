//! Grid lanes against Chromium's boxes.
use super::*;

/// Chromium gives lanes without items no height for their rows, whether these are fixed or
/// sized again at the height they give, as flexible and percentage rows are.
#[test]
fn row_lanes_without_items_have_no_height() {
    let percent = GridTrackSize::Length(LengthValue::Percent(0.2));
    let fixed = GridTrackSize::Length(px(40.));
    for (gap, rows) in [
        (0., vec![fixed.clone()]),
        (0., vec![GridTrackSize::Fr(0.5), fixed.clone()]),
        (8., vec![GridTrackSize::Fr(0.5), GridTrackSize::Fr(1.)]),
        (5., vec![percent, fixed]),
    ] {
        let mut lanes = style(Display::GridLanes);
        lanes.gap[1] = px(gap);
        lanes.grid.rows = rows;
        assert_boxes(node(lanes.clone(), vec![]), &[[0., 0., 320., 0.]]);
        lanes.min_size[1] = px(10.);
        assert_boxes(node(lanes, vec![]), &[[0., 0., 320., 10.]]);
    }
}
