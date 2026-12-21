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
    for (top, parent_y, empty_y, next_y) in [
        (-5, 10, 20, 70),
        (5, 10, 20, 65),
        (19, 10, 20, 51),
        (20, 60, 0, 0),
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
            empty.margin[2] = LengthValue::Px(50.);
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
