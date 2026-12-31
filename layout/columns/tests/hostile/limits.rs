use super::*;

#[test]
fn a_float_follows_the_remainder_of_a_capped_block() {
    for (limit, padding, margin, gap, end, y, remaining) in [
        (21., 10., 0., 0., 0., 11, 11),
        (21., 10., -2., 3., 2., 12, 16),
        (21., 10., 3., -2., 2., 12, 11),
        (15., 2., 0., 3., 2., 0, 2),
        (20., 0., 3., 3., 2., 3, 2),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(2, Some(25.), ColumnFill::Auto));
        tree.insert(Some(root), contained(5.));
        let parent = tree.insert(Some(root), relative_block(None, end));
        let mut inner = block(None);
        inner.max_size[1] = LengthValue::Px(limit);
        inner.padding[2] = LengthValue::Px(padding);
        inner.margin[2] = LengthValue::Px(gap);
        let inner = tree.insert(Some(parent), inner);
        tree.insert(Some(inner), block(Some(15.)));
        let whole = tree.insert(Some(inner), contained(30.));
        let mut float = block(Some(4.));
        float.float = FloatSide::Left;
        float.size[0] = LengthValue::Px(22.);
        float.margin[0] = LengthValue::Px(margin);
        let float = tree.insert(Some(parent), float);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 300 * 64;
        let first = (0, 0, 5 * 64, w, 20 * 64);
        assert_eq!(geometry(&job, id, whole), [(0, w, 0, w, 30 * 64)]);
        let cap = (limit + padding) as i32;
        assert_eq!(
            geometry(&job, id, inner),
            [
                (0, 0, 5 * 64, w, cap.min(20) * 64),
                (1, w, 0, w, (cap - 20).max(0) * 64)
            ]
        );
        assert_eq!(geometry(&job, id, float), [(0, w, y * 64, 22 * 64, 4 * 64)]);
        assert_eq!(
            geometry(&job, id, parent),
            [first, (1, w, 0, w, remaining * 64)]
        );
    }
}

#[test]
fn a_lifted_float_cannot_hide_a_whole_child_below_an_uncut_maximum() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(2, Some(25.), ColumnFill::Auto));
    tree.insert(Some(root), contained(5.));
    let outer = tree.insert(Some(root), relative_block(None, 2.));
    let mut inner = block(None);
    inner.max_size[1] = LengthValue::Px(21.);
    inner.margin[2] = LengthValue::Px(-3.);
    let inner = tree.insert(Some(outer), inner);
    tree.insert(Some(inner), block(Some(10.)));
    tree.insert(Some(inner), contained(30.));
    let mut float = block(Some(4.));
    float.float = FloatSide::Left;
    float.size[0] = LengthValue::Px(22.);
    float.margin[0] = LengthValue::Px(-2.);
    tree.insert(Some(outer), float);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "in-flow overflow across an uncut maximum height"
        ))
    );
}

#[test]
fn a_static_position_cannot_pull_a_following_sibling_above_its_column() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
    tree.insert(Some(root), contained(35.));
    let outer = tree.insert(Some(root), relative_block(None, 3.));
    let mut inner = block(None);
    inner.max_size[1] = LengthValue::Px(1000.);
    let inner = tree.insert(Some(outer), inner);
    tree.insert(Some(inner), block(Some(5.)));
    let mut whole = contained(30.);
    whole.margin[2] = LengthValue::Px(-5.);
    whole.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(inner), whole);
    tree.insert(Some(inner), at_static_position(5., 0.));
    tree.insert(Some(root), contained(5.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "uncut block containing an indivisible box across the column end"
        ))
    );
}

#[test]
fn a_static_position_shares_the_break_with_the_next_in_flow_sibling() {
    for (limit, leading, nested, height, margin, before, remaining) in [
        (LengthValue::Auto, true, false, 30., -5., 25, 3),
        (LengthValue::Px(1000.), false, false, 30., -5., 25, 3),
        (LengthValue::Px(1000.), true, true, 30., -5., 25, 8),
        (LengthValue::Auto, false, true, 30., -5., 25, 8),
        (LengthValue::Auto, true, true, 21., -5., 16, 8),
        (LengthValue::Auto, true, true, 5., -8., 12, 8),
        (LengthValue::Auto, false, true, 21., 5., 21, 8),
        (LengthValue::Auto, false, false, 21., -8., 16, 0),
        (LengthValue::Auto, true, false, 21., -5., 19, 0),
        (LengthValue::Px(21.), false, false, 21., -5., 19, 0),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(35.));
        let outer = tree.insert(Some(root), relative_block(None, 3.));
        let mut inner = block(None);
        inner.max_size[1] = limit;
        let inner = tree.insert(Some(outer), inner);
        if leading {
            tree.insert(Some(inner), block(Some(5.)));
        }
        let mut whole = contained(height);
        whole.margin[2] = LengthValue::Px(margin);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let sibling = tree.insert(Some(if nested { outer } else { root }), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        let last = remaining * 64;
        let parts = geometry(&job, id, outer);
        let x = if leading && height > 20. {
            assert_eq!(
                parts,
                [
                    (0, w, 0, w, 20 * 64),
                    (1, 2 * w, 0, w, before * 64),
                    (2, 3 * w, 0, w, last)
                ]
            );
            3 * w
        } else {
            assert_eq!(parts, [(0, w, 0, w, before * 64), (1, 2 * w, 0, w, last)]);
            2 * w
        };
        assert_eq!(geometry(&job, id, position), [(0, x, 0, 20 * 64, 5 * 64)]);
        let y = if nested { 0 } else { last };
        assert_eq!(geometry(&job, id, sibling), [(0, x, y, w, 5 * 64)]);
    }
}

#[test]
fn a_static_break_discards_a_positive_margin_before_enclosing_padding() {
    for (limit, height, edge, followed) in [
        (LengthValue::Auto, 30, 3, false),
        (LengthValue::Auto, 21, 3, true),
        (LengthValue::Px(1000.), 21, 0, false),
        (LengthValue::Px(1000.), 21, 3, false),
        (LengthValue::Px(21.), 21, 3, false),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(8.));
        let outer = tree.insert(Some(root), relative_block(None, edge as f32));
        let mut inner = block(None);
        inner.max_size[1] = limit;
        let inner = tree.insert(Some(outer), inner);
        let mut whole = contained(height as f32);
        whole.margin[2] = LengthValue::Px(5.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let sibling = followed.then(|| tree.insert(Some(root), contained(5.)));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        for (node, rest) in [(inner, 0), (outer, edge)] {
            assert_eq!(
                geometry(&job, id, node),
                [(0, w, 0, w, height * 64), (1, 2 * w, 0, w, rest * 64)],
                "{limit:?}, {edge}, {followed}"
            );
        }
        assert_eq!(
            geometry(&job, id, position),
            [(0, 2 * w, 0, 20 * 64, 5 * 64)]
        );
        if let Some(sibling) = sibling {
            assert_eq!(
                geometry(&job, id, sibling),
                [(0, 2 * w, edge * 64, w, 5 * 64)]
            );
        }
    }
}

#[test]
fn opposing_end_margins_do_not_split_an_oversized_child_at_a_static_break() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
    tree.insert(Some(root), contained(20.));
    let mut outer = relative_block(None, 10.);
    outer.max_size[1] = LengthValue::Px(1000.);
    let outer = tree.insert(Some(root), outer);
    let mut inner = block(None);
    inner.margin[2] = LengthValue::Px(-3.);
    let inner = tree.insert(Some(outer), inner);
    tree.insert(Some(inner), block(Some(10.)));
    let mut whole = contained(30.);
    whole.margin[2] = LengthValue::Px(8.);
    whole.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(inner), whole);
    let position = tree.insert(Some(inner), at_static_position(5., 0.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 200 * 64;
    for (node, rest) in [(inner, 0), (outer, 10)] {
        assert_eq!(
            geometry(&job, id, node),
            [
                (0, w, 0, w, 20 * 64),
                (1, 2 * w, 0, w, 30 * 64),
                (2, 3 * w, 0, w, rest * 64)
            ]
        );
    }
    assert_eq!(
        geometry(&job, id, position),
        [(0, 3 * w, 0, 20 * 64, 5 * 64)]
    );
}

#[test]
fn the_last_piece_under_a_maximum_sets_the_following_siblings_origin() {
    let at_top = |x, y| Some((from_top(1., 0., 0.), x, y));
    let at_break = |x| Some((at_static_position(1., 0.), x, 0));
    for (leading, layers, first, rest, edge, tail) in [
        (true, 0, 20, 4, 3, None),
        (true, 1, 20, 4, 3, None),
        (true, 3, 14, 0, 12, None),
        (false, 1, 24, 0, 3, None),
        (false, 0, 24, 0, 3, None),
        (true, 1, 20, 4, 3, at_top(200, 0)),
        (true, 0, 20, 4, 3, at_top(200, 0)),
        (true, 1, 20, 4, 3, at_break(600)),
        (false, 0, 24, 0, 3, at_top(0, 16)),
        (false, 0, 14, 0, 3, at_break(400)),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(35.));
        let outer = tree.insert(Some(root), relative_block(None, edge as f32));
        let mut parent = outer;
        let mut blocks = Vec::new();
        for _ in 0..layers {
            parent = tree.insert(Some(parent), block(None));
            blocks.push(parent);
        }
        let mut capped = block(None);
        capped.max_size[1] = LengthValue::Px((first + rest) as f32);
        let inner = tree.insert(Some(parent), capped);
        blocks.push(inner);
        if leading {
            tree.insert(Some(inner), block(Some(5.)));
        }
        let mut whole = contained(30.);
        whole.margin[2] = LengthValue::Px(-1.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let trailing = tail.map(|(style, x, y)| (tree.insert(Some(outer), style), x, y));
        let mut sibling = contained(5.);
        sibling.margin[0] = LengthValue::Px(-3.);
        let sibling = tree.insert(Some(root), sibling);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        let x = if leading { 3 * w } else { 2 * w };
        assert_eq!(geometry(&job, id, position), [(0, x, 0, 20 * 64, 5 * 64)]);
        if let Some((child, x, y)) = trailing {
            assert_eq!(
                geometry(&job, id, child),
                [(0, x * 64, y * 64, 20 * 64, 64)]
            );
        }
        let keeps_padding = leading || first + edge <= 20;
        assert_eq!(
            geometry(&job, id, sibling),
            [(0, x, if keeps_padding { -3 * 64 } else { 0 }, w, 5 * 64)]
        );
        for node in blocks {
            let parts = geometry(&job, id, node);
            if leading {
                assert_eq!(
                    parts,
                    [
                        (0, w, 0, w, first * 64),
                        (1, 2 * w, 0, w, rest * 64),
                        (2, x, 0, w, 0)
                    ]
                );
            } else {
                assert_eq!(parts, [(0, w, 0, w, first * 64), (1, x, 0, w, 0)]);
            }
        }
        let parts = geometry(&job, id, outer);
        if leading {
            assert_eq!(
                parts,
                [
                    (0, w, 0, w, first * 64),
                    (1, 2 * w, 0, w, (rest + edge) * 64),
                    (2, x, 0, w, 0)
                ]
            );
        } else {
            let (before, after) = if keeps_padding {
                (first + edge, 0)
            } else {
                (first, edge)
            };
            assert_eq!(parts, [(0, w, 0, w, before * 64), (1, x, 0, w, after * 64)]);
        }
    }
}

#[test]
fn a_whole_child_filling_the_column_keeps_only_the_remaining_maximum() {
    for (maximum, margin, before, after) in [(21., -8., 13, 0), (21., 5., 13, 0), (40., 5., 20, 12)]
    {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(35.));
        let outer = tree.insert(Some(root), relative_block(None, 12.));
        let mut inner = block(None);
        inner.max_size[1] = LengthValue::Px(maximum);
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(5.)));
        let mut whole = contained(20.);
        whole.margin[2] = LengthValue::Px(margin);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let next = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        assert_eq!(
            geometry(&job, id, outer),
            [
                (0, w, 0, w, 20 * 64),
                (1, 2 * w, 0, w, before * 64),
                (2, 3 * w, 0, w, after * 64)
            ]
        );
        assert_eq!(
            geometry(&job, id, position),
            [(0, 3 * w, 0, 20 * 64, 5 * 64)]
        );
        assert_eq!(
            geometry(&job, id, next),
            [(0, 3 * w, after * 64, w, 5 * 64)]
        );
    }
}

#[test]
fn a_second_break_after_deferred_padding_can_discard_the_margin() {
    for (padding, forced, limit, column, y) in [
        (19, false, LengthValue::Px(24.), 3, 0),
        (18, false, LengthValue::Auto, 2, 15),
        (19, false, LengthValue::Auto, 3, 0),
        (19, true, LengthValue::Auto, 3, -3),
        (21, false, LengthValue::Auto, 3, 0),
        (21, true, LengthValue::Auto, 3, -3),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(35.));
        let outer = tree.insert(Some(root), relative_block(None, padding as f32));
        let mut inner = block(None);
        inner.max_size[1] = limit;
        let inner = tree.insert(Some(outer), inner);
        let mut child = contained(30.);
        child.margin[2] = LengthValue::Px(-1.);
        child.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), child);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut sibling = contained(5.);
        sibling.margin[0] = LengthValue::Px(-3.);
        if forced {
            sibling.column_style_mut().breaks[0] = ColumnBreak::Force;
        }
        let sibling = tree.insert(Some(root), sibling);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        let first = if limit.is_auto() { 29 } else { 24 };
        assert_eq!(
            geometry(&job, id, outer),
            [(0, w, 0, w, first * 64), (1, 2 * w, 0, w, padding * 64)]
        );
        assert_eq!(
            geometry(&job, id, position),
            [(0, 2 * w, 0, 20 * 64, 5 * 64)]
        );
        assert_eq!(
            geometry(&job, id, sibling),
            [(0, column * w, y * 64, w, 5 * 64)]
        );
    }
}

#[test]
fn only_the_following_margin_survives_a_shared_static_break() {
    for (margin, before) in [(-1., 29), (-5., 25)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        tree.insert(Some(root), contained(35.));
        let outer = tree.insert(Some(root), relative_block(None, 3.));
        let inner = tree.insert(Some(outer), block(None));
        let mut whole = contained(30.);
        whole.margin[2] = LengthValue::Px(margin);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut sibling = contained(5.);
        sibling.margin[0] = LengthValue::Px(-3.);
        let sibling = tree.insert(Some(outer), sibling);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        assert_eq!(
            geometry(&job, id, outer),
            [(0, w, 0, w, before * 64), (1, 2 * w, 0, w, 5 * 64)]
        );
        assert_eq!(
            geometry(&job, id, position),
            [(0, 2 * w, 0, 20 * 64, 5 * 64)]
        );
        assert_eq!(
            geometry(&job, id, sibling),
            [(0, 2 * w, -3 * 64, w, 5 * 64)]
        );
    }
}

#[test]
fn padding_after_a_wrapped_static_break_follows_the_childs_full_height() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
    tree.insert(Some(root), contained(8.));
    let outer = tree.insert(Some(root), relative_block(None, 3.));
    let middle = tree.insert(Some(outer), block(None));
    let inner = tree.insert(Some(middle), block(None));
    tree.insert(Some(inner), block(Some(5.)));
    let mut whole = contained(30.);
    whole.margin[2] = LengthValue::Px(-5.);
    whole.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(inner), whole);
    let position = tree.insert(Some(inner), at_static_position(5., 0.));
    let mut sibling = contained(5.);
    sibling.margin[0] = LengthValue::Px(-3.);
    let sibling = tree.insert(Some(root), sibling);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 200 * 64;
    assert_eq!(
        geometry(&job, id, outer),
        [
            (0, 0, 8 * 64, w, 12 * 64),
            (1, w, 0, w, 25 * 64),
            (2, 2 * w, 0, w, 3 * 64),
        ]
    );
    for node in [middle, inner] {
        assert_eq!(
            geometry(&job, id, node),
            [
                (0, 0, 8 * 64, w, 12 * 64),
                (1, w, 0, w, 30 * 64),
                (2, 2 * w, 0, w, 0),
            ]
        );
    }
    assert_eq!(
        geometry(&job, id, position),
        [(0, 2 * w, 0, 20 * 64, 5 * 64)]
    );
    assert_eq!(geometry(&job, id, sibling), [(0, 2 * w, 0, w, 5 * 64)]);
}

#[test]
fn an_unused_maximum_keeps_a_resumed_oversized_piece_whole() {
    for maximum in [
        LengthValue::Auto,
        LengthValue::Px(45.),
        LengthValue::Px(1000.),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        tree.insert(Some(root), contained(12.));
        let outer = tree.insert(Some(root), relative_block(None, 0.));
        let mut inner = block(None);
        inner.max_size[1] = maximum;
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(15.)));
        let mut whole = contained(20.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let child = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 150 * 64;
        for node in [outer, inner] {
            assert_eq!(
                geometry(&job, id, node),
                [
                    (0, 0, 12 * 64, w, 3 * 64),
                    (1, w, 0, w, 15 * 64),
                    (2, 2 * w, 0, w, 20 * 64),
                    (3, 3 * w, 0, w, 0)
                ]
            );
        }
        assert_eq!(geometry(&job, id, child), [(0, 3 * w, 0, 20 * 64, 5 * 64)]);
    }
}

#[test]
fn an_unused_maximum_preserves_the_margin_before_deferred_padding() {
    for maximum in [LengthValue::Auto, LengthValue::Px(1000.)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(2, Some(25.), ColumnFill::Auto));
        tree.insert(Some(root), contained(12.));
        let mut outer = relative_block(None, 3.);
        outer.max_size[1] = maximum;
        let outer = tree.insert(Some(root), outer);
        let mut inner = block(None);
        inner.padding[2] = LengthValue::Px(10.);
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(5.)));
        let mut whole = contained(30.);
        whole.margin[2] = LengthValue::Px(-5.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let child = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 300 * 64;
        for (node, padding) in [(inner, 10), (outer, 13)] {
            assert_eq!(
                geometry(&job, id, node),
                [
                    (0, 0, 12 * 64, w, 13 * 64),
                    (1, w, 0, w, 25 * 64),
                    (2, 2 * w, 0, w, padding * 64)
                ]
            );
        }
        assert_eq!(geometry(&job, id, child), [(0, 2 * w, 0, 20 * 64, 5 * 64)]);
    }
}

#[test]
fn an_unused_maximum_keeps_the_break_before_a_static_position() {
    for maximum in [LengthValue::Auto, LengthValue::Px(1000.)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, None, ColumnFill::Balance));
        let mut outer = relative_block(None, 0.);
        outer.max_size[1] = maximum;
        let outer = tree.insert(Some(root), outer);
        let mut inner = block(None);
        inner.padding[2] = LengthValue::Px(10.);
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(15.)));
        let mut whole = contained(20.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let child = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 150 * 64;
        assert_eq!(job.arena().get(id).size.height.raw(), 20 * 64);
        for node in [outer, inner] {
            assert_eq!(
                geometry(&job, id, node),
                [
                    (0, 0, 0, w, 20 * 64),
                    (1, w, 0, w, 20 * 64),
                    (2, 2 * w, 0, w, 10 * 64)
                ]
            );
        }
        assert_eq!(geometry(&job, id, child), [(0, 2 * w, 0, 20 * 64, 5 * 64)]);
    }
}

#[test]
fn an_unused_maximum_keeps_the_static_position_after_an_oversized_box() {
    for maximum in [LengthValue::Auto, LengthValue::Px(1000.)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, Some(20.), ColumnFill::Auto));
        let mut outer = relative_block(None, 0.);
        outer.max_size[1] = maximum;
        let outer = tree.insert(Some(root), outer);
        let inner = tree.insert(Some(outer), block(None));
        tree.insert(Some(inner), block(Some(10.)));
        let mut whole = contained(30.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let child = tree.insert(Some(inner), at_static_position(5., 0.));
        let next = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        for node in [outer, inner] {
            assert_eq!(
                geometry(&job, id, node),
                [
                    (0, 0, 0, w, 20 * 64),
                    (1, w, 0, w, 30 * 64),
                    (2, 2 * w, 0, w, 0)
                ]
            );
        }
        assert_eq!(geometry(&job, id, child), [(0, 2 * w, 0, 20 * 64, 5 * 64)]);
        assert_eq!(geometry(&job, id, next), [(0, 2 * w, 0, w, 5 * 64)]);
    }
}

#[test]
fn an_unused_maximum_allows_a_negative_margin_before_the_static_position() {
    for maximum in [
        LengthValue::Auto,
        LengthValue::Px(30.),
        LengthValue::Px(1000.),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(2, None, ColumnFill::Balance));
        tree.insert(Some(root), contained(20.));
        let outer = tree.insert(Some(root), relative_block(None, 0.));
        let mut inner = block(None);
        inner.padding[2] = LengthValue::Px(4.);
        inner.max_size[1] = maximum;
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(10.)));
        let mut whole = contained(16.);
        whole.margin[2] = LengthValue::Px(-5.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let child = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 300 * 64;
        assert_eq!(job.arena().get(id).size.height.raw(), 46 * 64);
        for node in [outer, inner] {
            assert_eq!(
                geometry(&job, id, node),
                [(0, 0, 20 * 64, w, 25 * 64), (1, w, 0, w, 0)]
            );
        }
        assert_eq!(geometry(&job, id, child), [(0, w, 0, 20 * 64, 5 * 64)]);
    }
}

#[test]
fn an_unused_maximum_leaves_no_margin_on_the_final_empty_piece() {
    for maximum in [
        LengthValue::Auto,
        LengthValue::Px(45.),
        LengthValue::Px(1000.),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(3, None, ColumnFill::Balance));
        let mut outer = relative_block(None, 0.);
        outer.max_size[1] = maximum;
        let outer = tree.insert(Some(root), outer);
        let mut inner = block(None);
        inner.padding[2] = LengthValue::Px(1.);
        inner.margin[2] = LengthValue::Px(-3.);
        let inner = tree.insert(Some(outer), inner);
        tree.insert(Some(inner), block(Some(15.)));
        let mut last = block(Some(16.));
        last.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), last);
        let empty = tree.insert(Some(outer), block(Some(0.)));
        let mut hidden = block(Some(20.));
        hidden.display = Display::None;
        tree.insert(Some(outer), hidden);
        let next = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 200 * 64;
        assert_eq!(job.arena().get(id).size.height.raw(), 16 * 64);
        assert_eq!(
            geometry(&job, id, outer),
            [
                (0, 0, 0, w, 16 * 64),
                (1, w, 0, w, 16 * 64),
                (2, 2 * w, 0, w, 0)
            ]
        );
        assert_eq!(geometry(&job, id, empty), [(0, 2 * w, 0, w, 0)]);
        assert_eq!(geometry(&job, id, next), [(0, 2 * w, 0, w, 5 * 64)]);
    }
}

#[test]
fn an_end_edge_limits_the_margin_before_a_forced_sibling_break() {
    for (padding, margin, height, limit, first, last) in [
        (2., -30., 5., 30., 2, 3),
        (20., -2., 16., 13., 15, 18),
        (2., -16., 30., 30., 14, 3),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let outer = tree.insert(Some(root), block(None));
        let mut inner = block(None);
        inner.padding[2] = LengthValue::Px(padding);
        inner.max_size[1] = LengthValue::Px(limit);
        let inner = tree.insert(Some(outer), inner);
        let mut whole = contained(height);
        whole.margin[2] = LengthValue::Px(margin);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), whole);
        let sibling = tree.insert(Some(inner), block(Some(1.)));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 150 * 64;
        for node in [outer, inner] {
            assert_eq!(
                geometry(&job, id, node),
                [(0, 0, 0, w, first * 64), (1, w, 0, w, last * 64)]
            );
        }
        assert_eq!(geometry(&job, id, sibling), [(0, w, 0, w, 64)]);
    }
}

#[test]
fn an_end_edge_keeps_the_negative_margin_before_a_forced_sibling_break() {
    for (height, edge, next, first) in [(25., 0, 17, 25), (25., 4, 17, 20), (15., 4, 1, 11)] {
        for nested in [false, true] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, container(4, Some(height), ColumnFill::Auto));
            let mut parent = block(None);
            parent.padding[2] = LengthValue::Px(edge as f32);
            let parent = tree.insert(Some(root), parent);
            let owner = if nested {
                tree.insert(Some(parent), block(None))
            } else {
                parent
            };
            let mut whole = contained(16.);
            whole.margin[2] = LengthValue::Px(-5.);
            whole.column_style_mut().breaks[1] = ColumnBreak::Force;
            let whole = tree.insert(Some(owner), whole);
            let sibling = tree.insert(Some(parent), block(Some(next as f32)));
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
            let id = run(&mut job, root).0.unwrap();
            let w = 150 * 64;
            assert_eq!(
                geometry(&job, id, parent),
                [(0, 0, 0, w, first * 64), (1, w, 0, w, (next + edge) * 64)]
            );
            assert_eq!(geometry(&job, id, whole), [(0, 0, 0, w, 16 * 64)]);
            assert_eq!(geometry(&job, id, sibling), [(0, w, 0, w, next * 64)]);
        }
    }
}

#[test]
fn an_end_edge_shortens_enclosing_pieces_after_a_forced_sibling_break() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(2, Some(15.), ColumnFill::Auto));
    tree.insert(Some(root), contained(35.));
    let outer = tree.insert(Some(root), relative_block(None, 0.));
    let mut inner = block(None);
    inner.padding[2] = LengthValue::Px(4.);
    inner.margin[2] = LengthValue::Px(-3.);
    let inner = tree.insert(Some(outer), inner);
    tree.insert(Some(inner), block(Some(10.)));
    let mut whole = contained(16.);
    whole.margin[2] = LengthValue::Px(-5.);
    whole.column_style_mut().breaks[1] = ColumnBreak::Force;
    let whole = tree.insert(Some(inner), whole);
    let sibling = tree.insert(Some(inner), block(Some(1.)));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 300 * 64;
    for node in [outer, inner] {
        assert_eq!(
            geometry(&job, id, node),
            [
                (0, w, 0, w, 15 * 64),
                (1, 2 * w, 0, w, 11 * 64),
                (2, 3 * w, 0, w, 5 * 64)
            ]
        );
    }
    assert_eq!(geometry(&job, id, whole), [(0, 2 * w, 0, w, 16 * 64)]);
    assert_eq!(geometry(&job, id, sibling), [(0, 3 * w, 0, w, 64)]);
}

#[test]
fn an_oversized_child_can_use_the_space_before_a_sibling_after_a_soft_cut() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(2, Some(15.), ColumnFill::Auto));
    tree.insert(Some(root), contained(35.));
    let mut outer = block(None);
    outer.padding[2] = LengthValue::Px(3.);
    outer.max_size[1] = LengthValue::Px(21.);
    let outer = tree.insert(Some(root), outer);
    let mut inner = block(None);
    inner.padding[2] = LengthValue::Px(1.);
    let inner = tree.insert(Some(outer), inner);
    let mut whole = contained(20.);
    whole.margin[2] = LengthValue::Px(8.);
    tree.insert(Some(inner), whole);
    let sibling = tree.insert(Some(outer), block(Some(1.)));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 300 * 64;
    assert_eq!(
        geometry(&job, id, outer),
        [(0, w, 0, w, 20 * 64), (1, 2 * w, 0, w, 4 * 64)]
    );
    assert_eq!(
        geometry(&job, id, inner),
        [(0, w, 0, w, 20 * 64), (1, 2 * w, 0, w, 64)]
    );
    assert_eq!(geometry(&job, id, sibling), [(0, 2 * w, 64, w, 64)]);
}

#[test]
fn an_oversized_child_can_leave_only_a_float_for_the_next_column() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
    let outer = tree.insert(Some(root), block(None));
    let mut inner = block(None);
    inner.margin[2] = LengthValue::Px(-3.);
    let inner = tree.insert(Some(outer), inner);
    let mut child = contained(16.);
    child.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(inner), child);
    let float = trailing_float(&mut tree, outer);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 150 * 64;
    assert_eq!(
        geometry(&job, id, outer),
        [(0, 0, 0, w, 16 * 64), (1, w, 0, w, 0)]
    );
    assert_eq!(geometry(&job, id, float), [(0, w, 0, 22 * 64, 4 * 64)]);
}

#[test]
fn an_oversized_child_cannot_hide_an_uncut_edge_under_a_maximum() {
    for (padding, limit, layers, relative) in [
        (3., 13., 0, false),
        (0., 13., 0, false),
        (3., 21., 0, false),
        (3., 13., 2, false),
        (3., 13., 0, true),
        (3., 21., 1, false),
        (3., 21., 2, true),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let mut outer = block(None);
        if relative {
            outer.position = Position::Relative;
        }
        outer.padding[2] = LengthValue::Px(padding);
        let outer = tree.insert(Some(root), outer);
        let mut parent = outer;
        for _ in 0..layers {
            parent = tree.insert(Some(parent), block(None));
        }
        let mut inner = block(None);
        inner.max_size[1] = LengthValue::Px(limit);
        if padding == 0. {
            inner.padding[2] = LengthValue::Px(4.);
        }
        let inner = tree.insert(Some(parent), inner);
        tree.insert(Some(inner), contained(16.));
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let result = run(&mut job, root).0;
        if limit == 21. {
            let id = result.unwrap();
            let w = 150 * 64;
            assert_eq!(
                geometry(&job, id, outer),
                [(0, 0, 0, w, 16 * 64), (1, w, 0, w, 3 * 64)]
            );
            let (x, y) = if relative { (w, 64) } else { (0, 16 * 64) };
            assert_eq!(geometry(&job, id, position), [(0, x, y, 20 * 64, 5 * 64)]);
        } else {
            assert_eq!(
                result,
                Err(LayoutRefusal::UnsupportedFragmentation(
                    "uncut end decoration around a whole child"
                ))
            );
        }
    }
}

#[test]
fn an_oversized_edge_can_stand_alone_at_the_column_start() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
    let outer = tree.insert(Some(root), relative_block(None, 17.));
    let inner = tree.insert(Some(outer), block(None));
    let mut child = contained(16.);
    child.margin[2] = LengthValue::Px(-20.);
    let child = tree.insert(Some(inner), child);
    let position = tree.insert(Some(inner), at_static_position(5., 0.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    let id = run(&mut job, root).0.unwrap();
    let w = 150 * 64;
    assert_eq!(geometry(&job, id, outer), [(0, 0, 0, w, 17 * 64)]);
    for node in [inner, child] {
        assert_eq!(geometry(&job, id, node), [(0, 0, 0, w, 16 * 64)]);
    }
    assert_eq!(
        geometry(&job, id, position),
        [(0, 0, -4 * 64, 20 * 64, 5 * 64)]
    );
}

#[test]
fn a_maximum_cannot_hide_a_break_in_lifted_padding() {
    for (limit, margin, edge) in [(15., -14., 3.), (16., -5., 16.)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let outer = tree.insert(Some(root), block(None));
        let mut inner = block(None);
        inner.max_size[1] = LengthValue::Px(limit);
        inner.padding[2] = LengthValue::Px(edge);
        let inner = tree.insert(Some(outer), inner);
        let mut child = contained(30.);
        child.margin[2] = LengthValue::Px(margin);
        tree.insert(Some(inner), child);
        tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        assert_eq!(
            run(&mut job, root).0,
            Err(LayoutRefusal::UnsupportedFragmentation(
                "uncut end decoration around a whole child"
            ))
        );
    }
}

#[test]
fn two_deferred_edges_cannot_overflow_together_after_a_soft_break() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
    let mut outer = block(None);
    outer.padding[2] = LengthValue::Px(4.);
    let outer = tree.insert(Some(root), outer);
    let mut inner = block(None);
    inner.padding[2] = LengthValue::Px(16.);
    let inner = tree.insert(Some(outer), inner);
    let mut child = contained(30.);
    child.margin[2] = LengthValue::Px(-14.);
    tree.insert(Some(inner), child);
    tree.insert(Some(inner), at_static_position(5., 0.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "uncut overflow inside a resumed column block"
        ))
    );
}

#[test]
fn a_negative_margin_can_pull_deferred_padding_inside_a_whole_child() {
    let w = 150 * 64;
    for (outer_edge, inner_edge) in [(3, 0), (0, 4), (3, 4)] {
        for (height, limit) in [
            (30, LengthValue::Auto),
            (30, LengthValue::Px(1000.)),
            (20, LengthValue::Auto),
        ] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
            let mut outer = block(None);
            outer.padding[2] = LengthValue::Px(outer_edge as f32);
            let outer = tree.insert(Some(root), outer);
            let mut inner = block(None);
            inner.max_size[1] = limit;
            inner.padding[2] = LengthValue::Px(inner_edge as f32);
            let inner = tree.insert(Some(outer), inner);
            let mut child = contained(height as f32);
            child.margin[2] = LengthValue::Px(-5.);
            let child = tree.insert(Some(inner), child);
            let position = tree.insert(Some(inner), at_static_position(5., 0.));
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
            let id = run(&mut job, root).0.unwrap();
            assert_eq!(
                geometry(&job, id, outer),
                [
                    (0, 0, 0, w, (height - 5) * 64),
                    (1, w, 0, w, (outer_edge + inner_edge) * 64)
                ]
            );
            if inner_edge == 0 {
                assert_eq!(geometry(&job, id, inner), [(0, 0, 0, w, height * 64)]);
            } else {
                assert_eq!(
                    geometry(&job, id, inner),
                    [
                        (0, 0, 0, w, (height - 5) * 64),
                        (1, w, 0, w, inner_edge * 64)
                    ]
                );
            }
            assert_eq!(geometry(&job, id, child), [(0, 0, 0, w, height * 64)]);
            assert_eq!(
                geometry(&job, id, position),
                [(0, 0, (height - 5) * 64, 20 * 64, 5 * 64)]
            );
        }
    }
}

#[test]
fn an_oversized_child_can_leave_its_margin_before_the_next_column() {
    let w = 150 * 64;
    for limit in [
        LengthValue::Px(21.),
        LengthValue::Auto,
        LengthValue::Px(1000.),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let outer = tree.insert(Some(root), block(None));
        let mut inner = block(None);
        inner.max_size[1] = limit;
        inner.padding[2] = LengthValue::Px(4.);
        let inner = tree.insert(Some(outer), inner);
        let mut child = contained(30.);
        child.margin[2] = LengthValue::Px(8.);
        let child = tree.insert(Some(inner), child);
        let position = tree.insert(Some(inner), at_static_position(5., 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        for node in [outer, inner] {
            let parts = geometry(&job, id, node);
            if limit == LengthValue::Px(21.) {
                assert_eq!(parts, [(0, 0, 0, w, 25 * 64)]);
            } else {
                assert_eq!(parts, [(0, 0, 0, w, 30 * 64), (1, w, 0, w, 4 * 64)]);
            }
        }
        assert_eq!(geometry(&job, id, child), [(0, 0, 0, w, 30 * 64)]);
        assert_eq!(
            geometry(&job, id, position),
            [(0, 0, 38 * 64, 20 * 64, 5 * 64)]
        );
    }
}

#[test]
fn an_oversized_child_keeps_its_negative_margin_before_a_float() {
    let w = 300 * 64;
    for (limit, first, last) in [
        (LengthValue::Px(15.), 22, 0),
        (LengthValue::Auto, 27, 10),
        (LengthValue::Px(1000.), 27, 10),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(2, Some(25.), ColumnFill::Auto));
        tree.insert(Some(root), contained(20.));
        let mut outer = block(None);
        outer.padding[2] = LengthValue::Px(10.);
        let outer = tree.insert(Some(root), outer);
        let mut inner = block(None);
        inner.max_size[1] = limit;
        inner.margin[2] = LengthValue::Px(-3.);
        let inner = tree.insert(Some(outer), inner);
        let mut child = contained(30.);
        child.column_style_mut().breaks[1] = ColumnBreak::Force;
        let child = tree.insert(Some(inner), child);
        let float = trailing_float(&mut tree, outer);
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        assert_eq!(
            geometry(&job, id, outer),
            [(0, w, 0, w, first * 64), (1, 2 * w, 0, w, last * 64)]
        );
        assert_eq!(geometry(&job, id, child), [(0, w, 0, w, 30 * 64)]);
        assert_eq!(geometry(&job, id, float), [(0, 2 * w, 0, 22 * 64, 4 * 64)]);
    }
}

#[test]
fn an_exhausted_maximum_cannot_shift_a_sibling_below_continuing_overflow() {
    let mut float = block(Some(1.));
    float.float = FloatSide::Left;
    float.size[0] = LengthValue::Px(1.);
    let cases = [
        (17., 0),
        (22., 0),
        (30., 0),
        (32., 0),
        (33., 0),
        (22., 1),
        (30., 2),
        (32., 1),
        (33., 2),
    ];
    for (limit, layers, trailing) in cases
        .into_iter()
        .map(|(maximum, depth)| (maximum, depth, None))
        .chain([
            (22., 1, Some(from_top(1., 0., 0.))),
            (22., 1, Some(float)),
            (33., 1, Some(from_top(1., 0., 0.))),
        ])
    {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let mut outer = root;
        for _ in 0..layers {
            let style = if trailing.is_some() {
                relative_block(None, 0.)
            } else {
                block(None)
            };
            outer = tree.insert(Some(outer), style);
        }
        let mut parent = relative_block(None, 0.);
        parent.max_size[1] = LengthValue::Px(limit);
        let parent = tree.insert(Some(outer), parent);
        let inner = tree.insert(Some(parent), block(None));
        let mut first = contained(16.);
        first.margin[2] = LengthValue::Px(-5.);
        first.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(inner), first);
        let last = tree.insert(Some(inner), block(Some(17.)));
        let tail = trailing.map(|style| tree.insert(Some(outer), style));
        let sibling = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let result = run(&mut job, root).0;
        if limit == 33. {
            let id = result.unwrap();
            let w = 150 * 64;
            assert_eq!(
                geometry(&job, id, last),
                [(0, w, 0, w, 15 * 64), (1, 2 * w, 0, w, 2 * 64)]
            );
            assert_eq!(geometry(&job, id, sibling), [(0, 2 * w, 2 * 64, w, 5 * 64)]);
            if let Some(child) = tail {
                assert_eq!(geometry(&job, id, child), [(0, 0, -64, 20 * 64, 64)]);
            }
        } else {
            let reason = if limit == 17. {
                "uncut overflow inside a resumed column block"
            } else {
                "overflow across a following column sibling"
            };
            assert_eq!(
                result,
                Err(LayoutRefusal::UnsupportedFragmentation(reason)),
                "limit {limit}, layers {layers}"
            );
        }
    }
}

#[test]
fn a_forced_break_after_spending_the_maximum_needs_two_column_origins() {
    for (columns, height) in [(4, None), (2, Some(20.))] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(columns, height, ColumnFill::Balance));
        let mut capped = block(None);
        capped.max_size[1] = LengthValue::Px(16.);
        let parent = tree.insert(Some(root), capped);
        tree.insert(Some(parent), block(Some(5.)));
        let mut whole = contained(16.);
        whole.margin[2] = LengthValue::Px(-5.);
        whole.column_style_mut().breaks[1] = ColumnBreak::Force;
        tree.insert(Some(parent), whole);
        tree.insert(Some(parent), block(Some(2.)));
        tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        // The root sibling starts in column two beside the whole box.
        // Only the overflowing 2 px child moves to column three.
        assert_eq!(
            run(&mut job, root).0,
            Err(LayoutRefusal::UnsupportedFragmentation(
                "overflow across a following column sibling"
            ))
        );
    }
}

#[test]
fn a_sibling_lifted_beside_a_whole_box_can_use_the_rest_of_the_column() {
    for nested in [false, true] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let mut parent = relative_block(None, 0.);
        parent.max_size[1] = LengthValue::Px(16.);
        let parent = tree.insert(Some(root), parent);
        let inner = if nested {
            tree.insert(Some(parent), block(None))
        } else {
            parent
        };
        let mut whole = contained(16.);
        whole.margin[2] = LengthValue::Px(-5.);
        let whole = tree.insert(Some(inner), whole);
        let lifted = tree.insert(Some(inner), block(Some(8.)));
        let following = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 150 * 64;
        assert_eq!(geometry(&job, id, whole), [(0, 0, 0, w, 16 * 64)]);
        assert_eq!(
            geometry(&job, id, lifted),
            [(0, 0, 11 * 64, w, 4 * 64), (1, w, 0, w, 4 * 64)]
        );
        assert_eq!(
            geometry(&job, id, parent),
            [(0, 0, 0, w, 15 * 64), (1, w, 0, w, 64)]
        );
        if nested {
            assert_eq!(
                geometry(&job, id, inner),
                [(0, 0, 0, w, 15 * 64), (1, w, 0, w, 4 * 64)]
            );
        }
        assert_eq!(geometry(&job, id, following), [(0, w, 64, w, 5 * 64)]);
    }
}

#[test]
fn a_sibling_break_spends_the_height_available_under_a_maximum() {
    for (forced, limit, remaining) in [
        (false, 16., None),
        (false, 21., None),
        (false, 23., Some(8)),
        (true, 16., None),
        (true, 17., None),
        (true, 18., Some(2)),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
        let mut parent = relative_block(None, 0.);
        parent.max_size[1] = LengthValue::Px(limit);
        let parent = tree.insert(Some(root), parent);
        if forced {
            let mut child = contained(16.);
            child.margin[2] = LengthValue::Px(-5.);
            child.column_style_mut().breaks[1] = ColumnBreak::Force;
            tree.insert(Some(parent), child);
            tree.insert(Some(parent), block(Some(2.)));
        } else {
            tree.insert(Some(parent), block(Some(10.)));
            tree.insert(Some(parent), contained(8.));
        }
        let sibling = tree.insert(Some(root), contained(5.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let result = run(&mut job, root).0;
        if let Some(height) = remaining {
            let id = result.unwrap();
            let w = 150 * 64;
            assert_eq!(
                geometry(&job, id, sibling),
                [(0, w, height * 64, w, 5 * 64)]
            );
        } else {
            assert_eq!(
                result,
                Err(LayoutRefusal::UnsupportedFragmentation(
                    "overflow across a following column sibling"
                )),
                "limit {limit}, forced {forced}"
            );
        }
    }
}

#[test]
fn a_fractional_balanced_row_and_its_column_have_different_heights() {
    for (count, used) in [(2, 32), (3, 22), (4, 16)] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(count, None, ColumnFill::Auto));
        let first = tree.insert(Some(root), block(Some(1.)));
        let mut span = block(Some(5.));
        span.column_style_mut().spans_all = true;
        let span = tree.insert(Some(root), span);
        let parent = tree.insert(Some(root), relative_block(None, 0.));
        let empty = tree.insert(Some(parent), at_static_position(0., 0.));
        tree.insert(Some(parent), contained(100.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let w = 600 * 64 / i32::from(count);
        assert_eq!(geometry(&job, id, first), [(0, 0, 0, w, 64)]);
        assert_eq!(geometry(&job, id, span), [(0, 0, used, 600 * 64, 5 * 64)]);
        assert_eq!(geometry(&job, id, empty), [(0, 0, 64, 20 * 64, 0)]);
        assert_eq!(
            geometry(&job, id, parent),
            [(0, 0, used + 5 * 64, w, 100 * 64)]
        );
    }
}

#[test]
fn the_last_positioned_piece_can_raise_a_fractional_row() {
    for (height, top, used) in [
        (1., 0., 64),
        (1., -1., 16),
        (2., -1., 64),
        (0.75, 0., 48),
        (0.75, 0.75, 32),
        (0.25, 1., 20),
        (2., 0., 64),
    ] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(4, None, ColumnFill::Balance));
        let parent = tree.insert(Some(root), relative_block(None, 0.));
        tree.insert(Some(parent), block(Some(1.)));
        tree.insert(Some(parent), from_top(height, top, 0.));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        assert_eq!(
            job.arena().get(id).size.height.raw(),
            used,
            "{height} at {top}"
        );
    }
}

#[test]
fn an_empty_row_can_place_a_child_in_the_last_column_before_a_spanner() {
    for (fill, height) in [
        (ColumnFill::Auto, None),
        (ColumnFill::Balance, None),
        (ColumnFill::Auto, Some(60.)),
    ] {
        for (prefix, spans, top, child_height, x, y) in [
            (None, 1, 0., 0., 0, 1),
            (Some(0.), 1, 0., 0., 0, 1),
            (Some(10.), 1, 0., 0., 300, 10),
            (Some(10.), 1, -10., 5., 300, 0),
            (Some(10.), 2, -10., 0., 0, 10),
            (Some(10.), 2, -5., 1., 300, 5),
        ] {
            let mut tree = SimpleTree::default();
            let root = tree.insert(None, container(2, height, fill));
            if let Some(prefix) = prefix {
                tree.insert(Some(root), contained(prefix));
                if prefix > 0. {
                    tree.insert(Some(root), contained(5.));
                }
            }
            for _ in 0..spans {
                let mut span = block(Some(5.));
                span.column_style_mut().spans_all = true;
                tree.insert(Some(root), span);
            }
            let parent = tree.insert(Some(root), relative_block(None, 0.));
            let child = tree.insert(Some(parent), from_top(child_height, top, 0.));
            let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
            let id = run(&mut job, root).0.unwrap();
            assert_eq!(
                geometry(&job, id, child),
                [(0, x * 64, y * 64, 20 * 64, child_height as i32 * 64)],
                "{fill:?}, {height:?}, {prefix:?}, {spans}, {top}"
            );
        }
    }
}

#[test]
fn an_empty_position_cannot_cross_two_column_rows() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(2, Some(60.), ColumnFill::Auto));
    let mut span = block(Some(5.));
    span.column_style_mut().spans_all = true;
    tree.insert(Some(root), span.clone());
    tree.insert(Some(root), contained(2.));
    tree.insert(Some(root), span);
    let parent = tree.insert(Some(root), relative_block(None, 0.));
    tree.insert(Some(parent), from_top(0., -2., 0.));
    tree.insert(Some(parent), contained(100.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "a positioned box starting before its row of columns"
        ))
    );
}

#[test]
fn a_negative_inset_can_require_a_cut_before_the_spanner() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(2, Some(60.), ColumnFill::Auto));
    tree.insert(Some(root), contained(10.));
    tree.insert(Some(root), contained(5.));
    let mut span = block(Some(5.));
    span.column_style_mut().spans_all = true;
    tree.insert(Some(root), span);
    let parent = tree.insert(Some(root), relative_block(None, 0.));
    tree.insert(Some(parent), from_top(2., -1., 0.));
    tree.insert(Some(parent), contained(100.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "a positioned box starting before its row of columns"
        ))
    );
}

#[test]
fn a_maximum_cannot_hide_a_forced_break_inside_a_fitting_row() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(4, Some(15.), ColumnFill::Auto));
    let mut parent = relative_block(None, 0.);
    parent.max_size[1] = LengthValue::Px(10.);
    let parent = tree.insert(Some(root), parent);
    let mut child = contained(16.);
    child.margin[2] = LengthValue::Px(-5.);
    child.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(parent), child);
    tree.insert(Some(parent), block(Some(2.)));
    tree.insert(Some(root), contained(5.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "uncut forced break inside a fitting row"
        ))
    );
}

#[test]
fn a_static_block_cannot_hold_its_sibling_back_for_a_float() {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, container(3, None, ColumnFill::Balance));
    tree.insert(Some(root), contained(12.));
    let mut outer = block(None);
    outer.max_size[1] = LengthValue::Px(4.);
    let outer = tree.insert(Some(root), outer);
    let mut inner = block(None);
    inner.padding[2] = LengthValue::Px(4.);
    inner.margin[2] = LengthValue::Px(-3.);
    let inner = tree.insert(Some(outer), inner);
    tree.insert(Some(inner), block(Some(15.)));
    let mut child = block(Some(5.));
    child.margin[2] = LengthValue::Px(-5.);
    child.column_style_mut().breaks[1] = ColumnBreak::Force;
    tree.insert(Some(inner), child);
    trailing_float(&mut tree, outer);
    tree.insert(Some(root), contained(5.));
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
    assert_eq!(
        run(&mut job, root).0,
        Err(LayoutRefusal::UnsupportedFragmentation(
            "overflow across a following column sibling"
        ))
    );
}

#[test]
fn a_negative_margin_cannot_hide_a_forced_break_after_an_oversized_box() {
    for margin in [-30., -31.] {
        let mut tree = SimpleTree::default();
        let root = tree.insert(None, container(2, Some(20.), ColumnFill::Balance));
        let first = tree.insert(Some(root), force_after(contained(30.), margin));
        let last = tree.insert(Some(root), block(Some(5.)));
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry());
        let id = run(&mut job, root).0.unwrap();
        let width = 300 * 64;
        assert_eq!(geometry(&job, id, first), [(0, 0, 0, width, 30 * 64)]);
        assert_eq!(geometry(&job, id, last), [(0, width, 0, width, 5 * 64)]);
    }
}
