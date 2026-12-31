//! Boxes that a host shows somewhere between two layouts.
use crate::*;

/// Where a node is shown, as its rows say it: its frame, and the clip and the height of what is in it,
/// which only a node with those rows has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub node: u32,
    pub frame: [f32; 4],
    pub clip: [f32; 4],
    pub content: f32,
}

impl Snapshot {
    /// Moves the top edge of a box up, and what is in the box with it, until a revision has it again.
    #[cfg(target_os = "linux")]
    pub fn extend_up(&mut self, node: u32, by: f32) {
        if let Some(item) = self.items.get_mut(&node) {
            item.node.y -= by;
            item.node.height += by;
        }
    }

    /// Shows a node there until a revision has it again. Whether it was elsewhere.
    pub fn place(&mut self, placed: Placed) -> bool {
        let Placed { node, frame, clip, content } = placed;
        let Some(item) = self.items.get_mut(&node) else { return false };
        let Node { x, y, width, height, .. } = &mut item.node;
        let mut moved = set([x, y, width, height], frame);
        let node = u64::from(node);
        if let Some((ClipRect { x, y, width, height, .. }, _)) = self.sides.clips.get_mut(&node) {
            moved |= set([x, y, width, height], clip);
        }
        if let Some((extent, _)) = self.sides.scroll_extents.get_mut(&node) {
            moved |= set([&mut extent.height], [content]);
        }
        moved
    }
}

fn set<const N: usize>(places: [&mut f32; N], next: [f32; N]) -> bool {
    let mut moved = false;
    for (place, next) in places.into_iter().zip(next) {
        moved |= *place != next;
        *place = next;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of a height, with a scroller and a bar below it.
    fn page(height: f32) -> Snapshot {
        let item = |node, y, height, children: &[u32]| Item {
            node: Node { node, y, width: 100., height, ..Node::default() },
            children: children.to_vec(),
        };
        let (page, scroller) = (item(1, 0., height, &[2, 3]), item(2, 0., height - 20., &[]));
        let bar = item(3, height - 20., 20., &[]);
        let mut sides = Sides::default();
        let clip = ClipRect { node: 2, width: 100., height: height - 20., ..ClipRect::default() };
        sides.clips.insert(2, (clip, String::new()));
        let height = height.max(500.);
        let extent = ScrollExtent { node: 2, width: 100., height, ..ScrollExtent::default() };
        sides.scroll_extents.insert(2, (extent, String::new()));
        let header = Header {
            schema: SCHEMA,
            session: 1,
            generation: 1,
            revision: 1,
            whole: 1,
            ..Header::default()
        };
        let mut made = Snapshot::default();
        made.apply(&encode(header, &[1], &[&page, &scroller, &bar], &sides, vec![]).unwrap())
            .unwrap();
        made
    }

    #[test]
    fn a_page_with_its_boxes_placed_is_the_page_that_is_laid_out_so() {
        let (high, low) = (page(800.), page(300.));
        let of = |page: &Snapshot, node| {
            let Node { x, y, width, height, .. } = page.item(node).unwrap().node;
            let clip = page.row::<ClipRect>(node);
            Placed {
                node,
                frame: [x, y, width, height],
                clip: clip.map_or([0.; 4], |(clip, _)| [clip.x, clip.y, clip.width, clip.height]),
                content: page.row::<ScrollExtent>(node).map_or(0., |(extent, _)| extent.height),
            }
        };
        let mut shown = low.clone();
        for (to, moves) in [(&high, true), (&high, false), (&low, true)] {
            for node in 1..=3 {
                assert_eq!(shown.place(of(to, node)), moves, "{node}");
            }
            assert_eq!(shown.tables(), to.tables());
        }
        // One that is gone.
        assert!(!shown.place(Placed { node: 4, ..of(&high, 1) }));
    }
}
