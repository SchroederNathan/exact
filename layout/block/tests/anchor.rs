use crate::common::*;
use exact_layout::*;
use exact_layout_block::anchor::{AnchorAxis, AnchorSizes};

fn absolute() -> BoxStyle {
    BoxStyle {
        position: Position::Absolute,
        ..block()
    }
}

#[test]
fn the_last_available_anchor_follows_tree_order_across_positioned_subtrees() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let early = tree.insert(Some(root), absolute());
    let first = tree.insert(Some(root), sized(12., 25.));
    let inner = tree.insert(Some(first), absolute());
    let relative = tree.insert(
        Some(root),
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let nested = tree.insert(
        Some(relative),
        BoxStyle {
            position: Position::Absolute,
            ..sized(19., 16.)
        },
    );
    let late = tree.insert(Some(root), absolute());
    let last = tree.insert(Some(late), sized(36., 24.));
    let end = tree.insert(Some(root), absolute());
    let mut job = session(tree);
    let root = run(&mut job, root, 300, 3).root;
    let scope = AnchorSizes::from_layout(&job, root).unwrap();
    let width = |target| {
        scope
            .resolve(target, &[last, first, nested], AnchorAxis::Width)
            .unwrap()
    };
    assert_eq!(width(early), Some(px(19)));
    assert_eq!(width(inner), Some(px(19)));
    assert_eq!(width(late), Some(px(19)));
    assert_eq!(width(end), Some(px(36)));
    assert_eq!(scope.resolve(inner, &[late], AnchorAxis::Width), Ok(None));
}

#[test]
fn logical_anchor_sizes_follow_the_target_and_its_container() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            position: Position::Relative,
            ..block()
        },
    );
    let anchor = tree.insert(
        Some(root),
        BoxStyle {
            padding: [LengthValue::Px(2.); 4],
            ..sized(31., 17.)
        },
    );
    let mut target = absolute();
    target.writing.mode = WritingMode::VerticalRl;
    let child = tree.insert(Some(root), target);
    let mut job = session(tree);
    let root = run(&mut job, root, 250, 5).root;
    let scope = AnchorSizes::from_layout(&job, root).unwrap();
    use AnchorAxis::*;
    for (axis, expected) in [
        (Width, 35),
        (Height, 21),
        (Inline, 35),
        (Block, 21),
        (SelfInline, 21),
        (SelfBlock, 35),
    ] {
        assert_eq!(
            scope.resolve(child, &[anchor], axis),
            Ok(Some(px(expected)))
        );
    }
}
