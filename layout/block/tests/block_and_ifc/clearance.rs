use super::*;

#[test]
fn a_zero_width_box_needs_one_inline_position_throughout_its_height() {
    for (height, x, y) in [(30., 1, 0), (31., 50, 30)] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let mut parent = block();
            parent.writing.direction = Direction::Rtl;
            let root = tree.insert(None, parent.clone());
            tree.insert(Some(root), float(49., 30., FloatSide::Right));
            let mut later = float(10., 10., FloatSide::Left);
            later.clear = ClearSide::Right;
            tree.insert(Some(root), later);
            let wrapper = tree.insert(Some(root), parent);
            let mut item = sized(0., height);
            item.display = Display::FlowRoot;
            tree.insert(Some(wrapper), item);
            let mut job = session(tree);
            let id = run(&mut job, root, 50, budget).root;
            let (_, wrapper) = child(&job, id, 2);
            let offset = wrapper.children.get(0).unwrap().offset;
            assert_eq!([offset.x, offset.y], [px(x), px(y)], "height {height}");
        }
    }
}

#[test]
fn an_inline_margin_can_take_a_zero_width_box_past_an_overflowing_float() {
    for (direction, side, start) in [
        (Direction::Ltr, FloatSide::Left, 3),
        (Direction::Rtl, FloatSide::Right, 1),
    ] {
        for (margin, top) in [(51, 0), (52, 30)] {
            for budget in [1, u32::MAX] {
                let mut tree = SimpleTree::default();
                let mut parent = block();
                parent.writing.direction = direction;
                let root = tree.insert(None, parent);
                tree.insert(Some(root), float(51., 30., side));
                let mut item = sized(0., 10.);
                item.display = Display::FlowRoot;
                item.margin[start] = LengthValue::Px(margin as f32);
                tree.insert(Some(root), item);
                let mut job = session(tree);
                let root = run(&mut job, root, 50, budget).root;
                let (offset, _) = child(&job, root, 1);
                let x = if direction == Direction::Ltr {
                    margin
                } else {
                    50 - margin
                };
                assert_eq!([offset.x, offset.y], [px(x), px(top)], "{direction:?}");
            }
        }
    }
}

#[test]
fn only_an_opposite_float_with_width_closes_an_inverted_band() {
    use Direction::{Ltr, Rtl};
    use FloatSide::{Left, Right};
    for (direction, first, second, size, width, x, y) in [
        (Ltr, Left, Left, [10., 10.], 0., 51, 0),
        (Ltr, Right, Right, [10., 10.], 0., 0, 0),
        (Rtl, Left, Left, [10., 10.], 0., 50, 0),
        (Rtl, Right, Right, [10., 10.], 0., -1, 0),
        (Ltr, Left, Right, [10., 0.], 0., 0, 30),
        (Ltr, Right, Left, [10., 10.], 0., 10, 30),
        (Ltr, Left, Right, [0., 10.], 0., 51, 0),
        (Ltr, Left, Left, [10., 10.], 1., 10, 30),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let mut parent = block();
            parent.writing.direction = direction;
            let root = tree.insert(None, parent.clone());
            tree.insert(Some(root), float(51., 30., first));
            let mut later = float(size[0], size[1], second);
            later.clear = ClearSide::Both;
            tree.insert(Some(root), later);
            let wrapper = tree.insert(Some(root), parent);
            let mut item = sized(width, 10.);
            item.display = Display::FlowRoot;
            tree.insert(Some(wrapper), item);
            let mut job = session(tree);
            let id = run(&mut job, root, 50, budget).root;
            let (_, wrapper) = child(&job, id, 2);
            let offset = wrapper.children.get(0).unwrap().offset;
            assert_eq!(
                [offset.x, offset.y],
                [px(x), px(y)],
                "{direction:?} {first:?} {second:?}"
            );
            assert_eq!(wrapper.size.height, px(y + 10));
        }
    }
}

#[test]
fn clearance_keeps_a_descendant_margin_only_after_the_parent_edge_is_separate() {
    for (preceding, y) in [(true, 83), (false, 30)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        let parent = tree.insert(Some(root), block());
        tree.insert(Some(parent), float(30., 30., FloatSide::Left));
        if preceding {
            tree.insert(Some(parent), sized(10., 5.));
        }
        let cleared = tree.insert(
            Some(parent),
            BoxStyle {
                clear: ClearSide::Both,
                ..block()
            },
        );
        let mut inner = sized(10., 12.);
        inner.margin[0] = LengthValue::Px(78.);
        tree.insert(Some(cleared), inner);
        let mut job = session(tree);
        let id = run(&mut job, root, 100, 1).root;
        let (offset, fragment) = child(&job, id, 0);
        assert_eq!(offset.y, px(0));
        assert_eq!(fragment.children.iter().last().unwrap().offset.y, px(y));
        assert_eq!(fragment.size.height, px(y + 12));
    }
}

#[test]
fn an_empty_block_tests_clearance_before_its_bottom_margin_collapses() {
    for (top, bottom, parent_y, empty_y, next_y) in [
        (-5, 50, 10, 20, 70),
        (5, 50, 10, 20, 65),
        (19, 50, 10, 20, 51),
        (20, 50, 60, 0, 0),
        (22, -9, 23, 0, 0),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(30., 30., FloatSide::Left));
            tree.insert(Some(root), sized(100., 10.));
            let parent = tree.insert(Some(root), block());
            let mut empty = block();
            empty.clear = ClearSide::Both;
            empty.margin[0] = LengthValue::Px(top as f32);
            empty.margin[2] = LengthValue::Px(bottom as f32);
            tree.insert(Some(parent), empty);
            tree.insert(Some(parent), sized(100., 10.));
            let mut job = session(tree);
            let id = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, id, 2);
            assert_eq!(offset.y, px(parent_y), "top {top}");
            assert_eq!(parent.size.height, px(next_y + 10));
            assert_eq!(parent.children.get(0).unwrap().offset.y, px(empty_y));
            assert_eq!(parent.children.get(1).unwrap().offset.y, px(next_y));
        }
    }
}

#[test]
fn clearance_distinguishes_a_negative_margin_on_the_block_from_one_inside_it() {
    for (outer, inner, top) in [(-10., 15., -3), (5., -9., 0)] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(30., 30., FloatSide::Left));
            tree.insert(Some(root), float(30., 20., FloatSide::Right));
            let mut preceding = sized(100., 18.);
            preceding.margin[2] = LengthValue::Px(5.);
            tree.insert(Some(root), preceding);
            let parent = tree.insert(Some(root), block());
            let mut cleared = block();
            cleared.clear = ClearSide::Right;
            cleared.margin[0] = LengthValue::Px(outer);
            let cleared = tree.insert(Some(parent), cleared);
            let mut wide = sized(80., 10.);
            wide.display = Display::FlowRoot;
            wide.margin[0] = LengthValue::Px(inner);
            tree.insert(Some(cleared), wide);
            let mut job = session(tree);
            let root = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, root, 3);
            assert_eq!(offset.y, px(23));
            assert_eq!(parent.size.height, px(17));
            let inner = parent.children.get(0).unwrap();
            assert_eq!(inner.offset.y, px(top));
            assert_eq!(child(&job, inner.fragment, 0).0.y, px(7 - top));
        }
    }
}

#[test]
fn a_local_float_anchors_the_collapsed_margin_before_the_clearing_child() {
    for (before, parent_top, first, second, origin, y, next) in [
        (7., -7., 0., 0., 12, 20, 24),
        (7., 0., -7., 0., 12, 20, 24),
        (0., 0., 7., -7., 12, 20, 24),
        (0., 0., 7., 0., 19, 0, 0),
        (0., 0., 0., 7., 19, 0, 0),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(31., 32., FloatSide::Left));
            let mut prior = sized(100., 12.);
            prior.margin[2] = LengthValue::Px(before);
            tree.insert(Some(root), prior);
            let mut wrapper = block();
            wrapper.margin[0] = LengthValue::Px(parent_top);
            let parent = tree.insert(Some(root), wrapper);
            let spacer = |top| {
                let mut empty = block();
                empty.margin[0] = LengthValue::Px(top);
                empty
            };
            tree.insert(Some(parent), spacer(first));
            tree.insert(Some(parent), float(24., 11., FloatSide::Right));
            tree.insert(Some(parent), spacer(second));
            let mut item = spacer(1.);
            item.clear = ClearSide::Left;
            item.margin[2] = LengthValue::Px(5.);
            tree.insert(Some(parent), item);
            tree.insert(Some(parent), sized(100., 4.));
            let mut job = session(tree);
            let root = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, root, 2);
            assert_eq!(offset.y, px(origin));
            assert_eq!(parent.children.get(3).unwrap().offset.y, px(y));
            assert_eq!(parent.children.get(4).unwrap().offset.y, px(next));
            assert_eq!(parent.size.height, px(next + 4));
        }
    }
}

#[test]
fn a_local_float_preserves_the_origin_of_an_incoming_margin() {
    for (local, margin, start, end, origin, top, height) in [
        (None, 8., -20., 0., 40, -10, 0),
        (Some(17.), 8., -20., 0., 40, 0, 3),
        (Some(0.), 8., -20., 0., 40, 0, 3),
        (Some(17.), 0., -20., 0., 32, -2, 1),
        (Some(17.), 8., -10., -15., 25, 0, 3),
        (Some(17.), -8., 10., -15., 27, 0, 3),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        tree.insert(Some(root), float(30., 30., FloatSide::Left));
        let mut preceding = sized(100., 32.);
        preceding.margin[2] = LengthValue::Px(margin);
        tree.insert(Some(root), preceding);
        let parent = tree.insert(Some(root), block());
        if let Some(size) = local {
            tree.insert(Some(parent), float(30., size, FloatSide::Right));
        }
        let mut empty = block();
        empty.clear = ClearSide::Left;
        empty.margin[0] = LengthValue::Px(start);
        empty.margin[2] = LengthValue::Px(end);
        tree.insert(Some(parent), empty);
        tree.insert(Some(parent), sized(100., 3.));
        let mut job = session(tree);
        let root = run(&mut job, root, 100, 1).root;
        let (offset, parent) = child(&job, root, 2);
        assert_eq!(offset.y, px(origin));
        assert_eq!(parent.size.height, px(height));
        let cleared = parent.children.get(usize::from(local.is_some())).unwrap();
        assert_eq!(cleared.offset.y, px(top));
    }
}

#[test]
fn clearing_a_zero_height_float_still_separates_the_leading_margin() {
    use ClearSide::{Both, Left, Right};
    for (clear, display, nested, parent_y, y) in [
        (Both, Display::FlowRoot, false, 10, 20),
        (Both, Display::FlowRoot, true, 10, 20),
        (Left, Display::FlowRoot, true, 45, 0),
        (Right, Display::Block, false, 10, 0),
        (Right, Display::Block, true, 10, 0),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(30., 30., FloatSide::Left));
            tree.insert(Some(root), sized(100., 10.));
            let parent = tree.insert(Some(root), block());
            tree.insert(Some(parent), float(30., 0., FloatSide::Right));
            let inside = if nested {
                tree.insert(Some(parent), block())
            } else {
                parent
            };
            let mut item = sized(90., 10.);
            item.clear = clear;
            item.display = display;
            item.margin[0] = LengthValue::Px(35.);
            tree.insert(Some(inside), item);
            let mut job = session(tree);
            let id = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, id, 2);
            assert_eq!(offset.y, px(parent_y), "{clear:?} {display:?} {nested}");
            assert_eq!(parent.size.height, px(y + 10));
            let item = parent.children.get(1).unwrap();
            let top = if nested {
                item.offset.y + child(&job, item.fragment, 0).0.y
            } else {
                item.offset.y
            };
            assert_eq!(top, px(y));
        }
    }
}

#[test]
fn only_empty_blocks_can_collapse_through_a_float_on_the_other_side() {
    for (clear, height, y, next) in [
        (ClearSide::Left, 0., 0, 0),
        (ClearSide::Both, 0., 13, 34),
        (ClearSide::Left, 5., 13, 40),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(31., 32., FloatSide::Left));
            let mut first = sized(100., 12.);
            first.margin[2] = LengthValue::Px(7.);
            tree.insert(Some(root), first);
            let parent = tree.insert(Some(root), block());
            tree.insert(Some(parent), float(24., 11., FloatSide::Right));
            let mut item = sized(100., height);
            item.clear = clear;
            item.margin[0] = LengthValue::Px(1.);
            item.margin[2] = LengthValue::Px(22.);
            tree.insert(Some(parent), item);
            tree.insert(Some(parent), sized(100., 4.));
            let mut job = session(tree);
            let id = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, id, 2);
            assert_eq!(offset.y, px(19));
            assert_eq!(parent.children.get(1).unwrap().offset.y, px(y));
            assert_eq!(parent.children.get(2).unwrap().offset.y, px(next));
        }
    }
}

#[test]
fn a_flow_root_can_clear_an_inherited_float_at_the_collapsed_origin() {
    for (margin, width, right_height, parent_y, child_y) in [
        (10., 90., None, 20, 10),
        (-12., 90., None, -2, 32),
        (10., 90., Some(10.), 20, 10),
        (10., 90., Some(20.), 10, 20),
        (10., 70., Some(20.), 20, 10),
    ] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(30., 30., FloatSide::Left));
            tree.insert(Some(root), sized(100., 10.));
            let parent = tree.insert(Some(root), block());
            if let Some(height) = right_height {
                tree.insert(Some(parent), float(30., height, FloatSide::Right));
            }
            let mut item = sized(width, 10.);
            item.display = Display::FlowRoot;
            item.clear = ClearSide::Left;
            item.margin[0] = LengthValue::Px(margin);
            tree.insert(Some(parent), item);
            let mut job = session(tree);
            let id = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, id, 2);
            assert_eq!(offset.y, px(parent_y), "margin {margin} width {width}");
            assert_eq!(parent.size.height, px(child_y + 10));
            let child = parent
                .children
                .get(usize::from(right_height.is_some()))
                .unwrap();
            assert_eq!(child.offset.y, px(child_y));
        }
    }
}

#[test]
fn a_lost_margin_cannot_pull_a_fitting_flow_root_back_into_the_float() {
    for budget in [1, u32::MAX] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, block());
        tree.insert(Some(root), float(30., 30., FloatSide::Left));
        let mut preceding = sized(100., 0.);
        preceding.margin[2] = LengthValue::Px(-9.);
        tree.insert(Some(root), preceding);
        let parent = tree.insert(Some(root), block());
        let mut wide = block();
        wide.display = Display::FlowRoot;
        wide.size[0] = LengthValue::Px(72.);
        wide.margin[0] = LengthValue::Px(8.);
        let wide = tree.insert(Some(parent), wide);
        let mut leaf = sized(12., 9.);
        leaf.margin[0] = LengthValue::Px(-1.);
        tree.insert(Some(wide), leaf);
        let mut job = session(tree);
        let root = run(&mut job, root, 100, budget).root;
        let (offset, parent) = child(&job, root, 2);
        assert_eq!(offset.y, px(-9));
        assert_eq!(parent.size.height, px(8));
        assert_eq!(parent.children.get(0).unwrap().offset.y, px(0));
    }
}

#[test]
fn clearing_one_side_can_expose_a_taller_float_on_the_other() {
    for (outer, inner) in [(5., 15.), (-10., 20.)] {
        for budget in [1, u32::MAX] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, block());
            tree.insert(Some(root), float(30., 30., FloatSide::Left));
            tree.insert(Some(root), float(30., 20., FloatSide::Right));
            tree.insert(Some(root), sized(100., 10.));
            let parent = tree.insert(Some(root), block());
            let mut cleared = block();
            cleared.clear = ClearSide::Right;
            cleared.margin[0] = LengthValue::Px(outer);
            let cleared = tree.insert(Some(parent), cleared);
            let mut wide = sized(80., 10.);
            wide.display = Display::FlowRoot;
            wide.margin[0] = LengthValue::Px(inner);
            tree.insert(Some(cleared), wide);
            let mut job = session(tree);
            let root = run(&mut job, root, 100, budget).root;
            let (offset, parent) = child(&job, root, 3);
            assert_eq!(offset.y, px(10));
            assert_eq!(parent.size.height, px(30));
            let inner = parent.children.get(0).unwrap();
            assert_eq!(inner.offset.y, px(10));
            let (offset, wide) = child(&job, inner.fragment, 0);
            assert_eq!(offset.y, px(10));
            assert_eq!(wide.size.height, px(10));
        }
    }
}
