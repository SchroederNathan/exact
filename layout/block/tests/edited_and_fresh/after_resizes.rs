//! What resizes leave in the records, and what an edit after them costs.
use super::*;

/// Each width has the column inside measured, and the children keep no question asked for the
/// widths before. The edited text is one of many boxes in it.
#[test]
fn an_edit_after_many_widths_costs_what_it_does_after_one() {
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        ..flex(FlexDirection::Column)
    };
    let page = BoxStyle {
        min_size: [LengthValue::Auto, px(844.)],
        ..flex(FlexDirection::Column)
    };
    let words = |n| text(style(Display::Block), n);
    let mut inside = vec![node(sized(px(50.), px(300.)), vec![words(1)]), words(30)];
    inside.extend((0..40).map(|_| block(vec![words(1)])));
    let page = node(growing, vec![node(page, inside), words(2)]);
    let tree = node(
        wide_column(300.),
        vec![node(style(Display::Grid), vec![page])],
    );
    let after = |widths: i32| {
        let mut edits: Vec<_> = (0..widths)
            .map(|n| Edit::Style(0, wide_column(500. - 7. * (widths - n) as f32)))
            .collect();
        edits.extend([Edit::Text(5, 2), Edit::Text(5, 3), Edit::Text(5, 2)]);
        let work = assert_fresh(tree.clone(), &edits);
        work.map(|charges| [charges[0], *charges.last().unwrap()])
    };
    let once = after(1);
    for [first, edit] in once {
        assert!(edit * 4 < first, "{once:?}");
    }
    assert_eq!(once, after(40));
}

/// A width asks the boxes in the growing one for their sizes. Their records take these questions
/// from a few widths and then start again, so an edit never costs a first layout. The next one
/// never costs twice that after one width.
#[test]
fn a_resize_leaves_few_questions_in_the_records() {
    let words = |n| text(style(Display::Block), n);
    let port = || node(sized(px(50.), px(30.)), vec![words(1)]);
    let list = block((0..10).map(|_| block(vec![port()])).collect());
    let growing = BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let page = BoxStyle {
        min_size: [LengthValue::Auto, px(844.)],
        ..flex(FlexDirection::Column)
    };
    let inner = node(page, vec![port(), words(30), list]);
    let growing = node(growing, vec![inner, words(2)]);
    let tree = node(
        wide_column(300.),
        vec![node(flex(FlexDirection::Column), vec![growing])],
    );
    let width = |n: usize| wide_column(157. + 7. * n as f32);
    let edited = [1, 2, 3, 4, 5, 6].map(|widths| {
        let mut edits: Vec<_> = (0..widths).map(|n| Edit::Style(0, width(n))).collect();
        edits.extend([Edit::Text(5, 29), Edit::Text(5, 30)]);
        let [work, _] = assert_fresh(tree.clone(), &edits);
        [work[0], work[widths + 1], work[widths + 2]]
    });
    let [first, _, again] = edited[0];
    assert!(again * 4 < first, "{edited:?}");
    for [_, edit, next] in edited {
        assert!(edit < first && next < 2 * again, "{edited:?}");
    }
    // The caches hold the layouts at a few widths.
    let [one, many] = [1, 40].map(|n| layouts_after(&tree, (0..n).map(width)));
    assert!(many < 4 * one, "{one} layouts held, then {many}");
}

/// Each width asks the growing column of a row two questions. The records of two widths have
/// room for them, so an edit after a resize stops at the wrapping row of the text.
#[test]
fn an_edit_after_a_resize_stops_where_it_did_before() {
    let words = |n| text(style(Display::Block), n);
    let growing = || BoxStyle {
        flex_grow: 1.,
        flex_basis: LengthValue::Percent(0.),
        min_size: [px(0.), LengthValue::Auto],
        ..flex(FlexDirection::Column)
    };
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..flex(FlexDirection::Row)
    };
    let line = || node(wrapping.clone(), vec![words(3), words(2)]);
    let message = || {
        let beside = node(growing(), vec![line(), words(20)]);
        row(vec![node(sized(px(32.), px(32.)), vec![]), beside])
    };
    let list = (0..12).map(|_| message()).collect();
    let list = node(flex(FlexDirection::Column), list);
    let content = BoxStyle {
        flex_shrink: 0.,
        min_size: [LengthValue::Auto, LengthValue::Percent(1.)],
        ..flex(FlexDirection::Column)
    };
    let page = |width| BoxStyle {
        size: [px(width), px(400.)],
        ..flex(FlexDirection::Column)
    };
    let content = node(content, vec![list]);
    let tree = node(page(500.), vec![node(growing(), vec![content])]);
    let edits = [Edit::Style(0, page(490.)), Edit::Text(8, 4)];
    let [cold, general] = assert_fresh(tree, &edits);
    for work in [cold, general] {
        assert!(work[2] * 8 < work[0], "{work:?}");
    }
}

/// A resize lays out a row whose items grow, and reads only that their automatic minimums fit. An
/// edit in one stops there while its minimum fits, and goes on to the row once it does not.
#[test]
fn an_edit_after_a_resize_stops_at_a_growing_item_of_a_row() {
    let words = |n| text(style(Display::Block), n);
    let growing = |grow| BoxStyle {
        flex_grow: grow,
        flex_basis: px(0.),
        ..flex(FlexDirection::Column)
    };
    for beside in [growing(1.), growing(2.), sized(px(90.), px(20.))] {
        let content = node(
            growing(1.),
            vec![words(3), node(sized(px(10.), px(10.)), vec![])],
        );
        let items = row(vec![content, node(beside, vec![words(2)])]);
        let below = (0..40).map(|_| words(3));
        let tree = Node(
            style(Display::Block),
            0,
            [items].into_iter().chain(below).collect(),
        );
        let edits = [
            Edit::Style(0, wide_column(500.)),
            Edit::Style(0, wide_column(470.)),
            Edit::Text(3, 2),
            Edit::Style(4, sized(px(260.), px(10.))),
            Edit::Style(0, wide_column(450.)),
            Edit::Style(4, sized(px(400.), px(10.))),
            Edit::Text(3, 1),
        ];
        let [work, _] = assert_fresh(tree, &edits);
        assert!(work[3] * 4 < work[0], "{work:?}");
    }
    // The item is itself a text or an image.
    let image = |width| images::loaded(width, 2);
    let images = [image(6), image(8), image(30), image(6)];
    for (contents, most) in [([3, 2, 4, 1], 5), (images, u32::MAX)] {
        let items = row(vec![
            text(growing(1.), contents[0]),
            node(growing(1.), vec![words(2)]),
        ]);
        let below = (0..40).map(|_| words(3));
        let tree = Node(
            style(Display::Block),
            0,
            [items].into_iter().chain(below).collect(),
        );
        let edits = [
            Edit::Style(0, wide_column(500.)),
            Edit::Style(0, wide_column(470.)),
            Edit::Text(2, contents[1]),
            Edit::Text(2, contents[2]),
            Edit::Text(2, contents[3]),
        ];
        let [work, _] = assert_fresh(tree, &edits);
        assert!(work[3] <= most, "{work:?}");
    }
}

/// The layouts held after `root` has had each of `widths`.
fn layouts_after(root: &Node, widths: impl Iterator<Item = BoxStyle>) -> usize {
    let mut registry = SolverRegistry::new(exact_layout_block::block_factory_with_measured_leaves);
    registry.flex = exact_layout_flex::flex_factory;
    registry.register_measured_leaves();
    let (mut tree, mut all) = (SimpleTree::default(), vec![]);
    insert(&mut tree, None, root, &mut all);
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    let whole = || Budget::new(u32::MAX);
    for width in widths {
        job.begin_txn();
        job.txn_set_style(all[0], width);
        let slices = LayoutCheckpoints::default();
        let roots = [(all[0], ConstraintSpace::default(), Solver::Flex)];
        let mut task = job.txn_revalidate_roots(&roots, &slices);
        slices
            .run_to_completion(task.as_mut(), &mut whole())
            .unwrap();
        drop(task);
        while !job.commit_txn(&mut whole()) {}
    }
    job.arena().fragment_count()
}

/// The second width finds a layout again that the first one made. The box around it asks for it
/// on the fast path and then by the general solver, which records at once.
#[test]
fn a_layout_found_by_both_solvers_is_recorded_after_two_widths() {
    let width = |n| Edit::Style(0, sized(px(n), LengthValue::Auto));
    let words = |n| text(style(Display::Block), n);
    let mut full = flex(FlexDirection::Row);
    full.size[1] = LengthValue::Percent(1.);
    let mut low = style(Display::Block);
    low.max_size[1] = px(50.);
    let half = node(
        sized(LengthValue::Percent(0.5), LengthValue::Auto),
        vec![words(1)],
    );
    let item = node(
        style(Display::Block),
        vec![half, node(full, vec![text(low, 7)])],
    );
    let page = node(
        sized(px(60.), LengthValue::Auto),
        vec![node(grid(Display::Grid, 2), vec![item])],
    );
    let row = Edit::Style(2, flex(FlexDirection::Row));
    let edits = [
        row,
        width(260.),
        width(165.),
        Edit::Text(4, 3),
        Edit::Text(6, 5),
    ];
    assert_fresh(page, &edits);
}
