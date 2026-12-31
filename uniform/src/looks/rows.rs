//! What the scene's rows of `:hover`, which are also those of `:focus-visible` and `:active` on some
//! hosts, change of a page.
use super::{Look, Other, State};
use crate::{Colours, Use};
use exact_scene::{HoverFeedback, Snapshot, motion::hover_flag as flag};

/// What `:hover` changes in a scene.
pub fn hovered(scene: &Snapshot, colours: Colours) -> Vec<Look> {
    let rows = scene.rows::<HoverFeedback>().values();
    rows.flat_map(|(row, _)| Look::of(scene, State::Over, row.node, row, colours))
        .collect()
}

impl Look {
    /// What `row` says of a node for a state. A colour that the platform does not have changes nothing.
    pub fn of(
        scene: &Snapshot,
        state: State,
        node: u32,
        row: &HoverFeedback,
        colours: Colours,
    ) -> Vec<Self> {
        let above = |up: u32| {
            let around = std::iter::successors(Some(node), |&node| scene.parent(node));
            around.into_iter().nth(up as usize)
        };
        let colour = |of, own, role: u32| colours.pair(node, of, role & 255, own).ok();
        let has = |bit| row.flags & bit != 0;
        let ink = |of| colour(of, [row.ink_light, row.ink_dark], row.roles >> 8);
        let sides = [
            [row.top_light, row.top_dark],
            [row.right_light, row.right_dark],
            [row.bottom_light, row.bottom_dark],
            [row.left_light, row.left_dark],
        ];
        let mut looks = vec![];
        let mut add = |up, other: Option<Other>| {
            looks.extend(above(up).zip(other).map(|(element, other)| Self {
                node,
                state,
                element,
                other,
            }));
        };
        if has(flag::HAS_OPACITY) {
            add(row.up, Some(Other::Opacity(row.opacity)));
        }
        if has(flag::HAS_SCALE) {
            add(row.up, Some(Other::Scale([row.scale_x, row.scale_y])));
        }
        if has(flag::HAS_BG) {
            let colour = colour(Use::Ground, [row.bg_light, row.bg_dark], row.roles);
            add(row.up, colour.map(Other::Background));
        }
        for (shift, up) in [
            (flag::HAS_SIDE_SHIFT, row.up),
            (flag::INK_SIDE_SHIFT, row.ink_up),
        ] {
            let mut left = row.flags >> shift & 15;
            while left != 0 {
                let own = |side: u32| match shift == flag::INK_SIDE_SHIFT {
                    true => ink(Use::Edge),
                    false => {
                        let role = row.border_roles >> (8 * side);
                        colour(Use::Edge, sides[side as usize], role)
                    }
                };
                let first = own(left.trailing_zeros());
                let alike = (0..4).filter(|side| left >> side & 1 != 0 && own(*side) == first);
                let alike = alike.fold(0, |all, side| all | 1 << side);
                left &= !alike;
                add(up, first.map(|colour| Other::Border(alike as u8, colour)));
            }
        }
        if has(flag::HAS_INK) {
            add(row.ink_up, ink(Use::Ink).map(Other::Ink));
        }
        if has(flag::TINT_INK) {
            add(row.ink_up, ink(Use::Tint).map(Other::Tint));
        }
        looks
    }
}
