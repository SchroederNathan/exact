//! An edit stops at a box of the same size whose baseline moves where no box reads that. The boxes
//! around it then have old baselines, which an edit can make another box read.
use super::baseline_rows::entry;
use super::*;

/// The boxes of [`page`].
const ROW: usize = 2;
const LIST: usize = 3;
const FIRST: usize = 5;
const MIDDLE: usize = 15;
const LAST: usize = 62;
/// A row that aligns its items at their baselines.
const ALIGNED: usize = 65;

fn row(align_items: AlignItems) -> BoxStyle {
    BoxStyle {
        align_items,
        ..flex(FlexDirection::Row)
    }
}

/// A list of 20 boxes in a row, beside a text.
fn page(list: &BoxStyle) -> Node {
    let words = || text(style(Display::Block), -1);
    let entries = (0..20)
        .map(|_| {
            let mut item = style(Display::Block);
            if list.flex_wrap == FlexWrap::Wrap {
                item.size[0] = px(40.);
            }
            node(item, vec![node(entry(5.), vec![words()])])
        })
        .collect();
    let around = block(vec![node(
        row(AlignItems::FlexStart),
        vec![node(list.clone(), entries), words()],
    )]);
    let aligned = node(row(AlignItems::Baseline), vec![words()]);
    node(wide_column(300.), vec![around, aligned])
}

fn lists() -> [BoxStyle; 4] {
    let mut wrapping = flex(FlexDirection::Row);
    wrapping.flex_wrap = FlexWrap::Wrap;
    [
        style(Display::Block),
        flex(FlexDirection::Column),
        wrapping,
        grid(Display::Grid, 2),
    ]
    .map(|mut list| {
        list.size[0] = px(100.);
        list
    })
}

/// The first or last box of the list moves its baseline and later another box reads that of the
/// list, alone or with an edit of a box near the first, for which a list changes its earlier layout. A turn
/// undone before leaves nothing behind.
#[test]
fn an_edit_that_makes_a_box_read_baselines_finds_none_of_before() {
    for list in lists() {
        for (align, own) in [
            (AlignItems::Baseline, AlignSelf::Baseline),
            (AlignItems::LastBaseline, AlignSelf::LastBaseline),
        ] {
            let reads = || Edit::Style(ROW, row(align));
            let of_the_list = BoxStyle {
                align_self: own,
                ..list.clone()
            };
            let begins = [
                vec![reads()],
                vec![Edit::Text(MIDDLE, -3), reads()],
                vec![Edit::Style(LIST, of_the_list)],
                vec![Edit::Move(LIST, ALIGNED, 0)],
                vec![Edit::Text(MIDDLE, -3), Edit::Move(ROW, ALIGNED, 1)],
            ];
            for begins in begins {
                let moves = |at, top| Edit::Style(at, entry(top));
                let edits = [
                    moves(FIRST, 0.),
                    moves(LAST, 10.),
                    Edit::Undone(vec![moves(FIRST, 8.), reads()]),
                    Edit::AtOnce(begins),
                    moves(FIRST, 3.),
                    Edit::Text(MIDDLE, -1),
                    moves(LAST, 1.),
                ];
                assert_fresh(page(&list), &edits);
            }
        }
    }
}

/// Where the row is laid out again, the layout of the list takes the first box's new one but keeps its
/// own old baseline. An edit of another box changes only that one in it.
#[test]
fn a_list_laid_out_around_its_new_boxes_finds_no_baseline_of_before() {
    for list in lists() {
        let mut lower = row(AlignItems::FlexStart);
        lower.padding[0] = px(6.);
        let edits = [
            Edit::Style(FIRST, entry(0.)),
            Edit::Style(ROW, lower),
            Edit::Style(MIDDLE - 1, entry(9.)),
            Edit::Style(ROW, row(AlignItems::Baseline)),
        ];
        assert_fresh(page(&list), &edits);
    }
}

/// The boxes that read baselines no longer do so, one moves, and then they do again.
#[test]
fn boxes_that_read_baselines_again_find_none_of_before() {
    for list in lists() {
        let aligns = |align| Edit::Style(ROW, row(align));
        let edits = [
            aligns(AlignItems::Baseline),
            aligns(AlignItems::Center),
            Edit::Style(FIRST, entry(0.)),
            aligns(AlignItems::Baseline),
            Edit::Together(vec![
                aligns(AlignItems::Center),
                Edit::Style(FIRST, entry(9.)),
                aligns(AlignItems::Baseline),
            ]),
        ];
        assert_fresh(page(&list), &edits);
    }
}

/// Such an edit costs the same however many boxes are around it.
#[test]
fn an_edit_stops_where_only_an_unread_baseline_moves() {
    let work = |depth: usize, align| {
        let words = |n| text(style(Display::Block), n);
        let inside = node(entry(5.), vec![words(-1)]);
        let around = |inside, _| {
            // No box asks for the width of its content.
            let item = BoxStyle {
                flex_shrink: 0.,
                min_size: [px(0.); 2],
                ..sized(px(100.), LengthValue::Auto)
            };
            node(row(align), vec![node(item, vec![inside]), words(-1)])
        };
        let page = node(wide_column(300.), vec![(0..depth).fold(inside, around)]);
        let edits = [0., 10., 5., 0.].map(|top| Edit::Style(1 + 2 * depth, entry(top)));
        assert_fresh(page, &edits).map(|work| work[2..].to_vec())
    };
    let [few, many] = [2, 8].map(|depth| work(depth, AlignItems::FlexStart));
    assert_eq!(few, many);
    let [few, many] = [2, 8].map(|depth| work(depth, AlignItems::Baseline));
    assert!(few[0] < many[0] && few[1] < many[1], "{few:?} {many:?}");
}

/// A card with a hidden box beside one whose baseline moves, in a wrapping row with a card that
/// grows. The turn in which the row grows lays a box in the card out twice, and the layout on record
/// is not the one that is placed. A later edit of the hidden box ends at that box.
#[test]
fn a_box_laid_out_twice_in_a_turn_has_the_baseline_that_its_host_has() {
    let words = |n| text(style(Display::Block), n);
    let row = || flex(FlexDirection::Row);
    let wrapping = BoxStyle {
        flex_wrap: FlexWrap::Wrap,
        ..row()
    };
    let mut at_least = row();
    at_least.min_size[1] = px(1.);
    let hidden = |inside| node(style(Display::None), inside);
    let card = |hidden, shown| block(vec![node(at_least.clone(), vec![hidden, shown])]);
    let moves = |at, top| Edit::Style(at, entry(top));

    let columns = BoxStyle {
        grid: GridStyle {
            columns: vec![GridTrackSize::Length(px(100.)); 3],
            ..Default::default()
        },
        ..style(Display::Grid)
    };
    let grows = block(vec![node(
        columns,
        vec![block(vec![block(vec![words(-1)])])],
    )]);
    let shown = node(row(), vec![block(vec![node(entry(7.), vec![words(-2)])])]);
    let shell = |cards| {
        let column = node(flex(FlexDirection::Column), vec![cards]);
        block(vec![block(vec![node(row(), vec![column])])])
    };
    let empty = || block(vec![]);
    let cards = vec![grows, card(hidden(vec![empty(), words(-5)]), shown)];
    let page = shell(node(wrapping.clone(), cards));
    let edits = [
        moves(17, 5.),
        moves(13, 1.),
        Edit::Undone(vec![moves(13, 5.)]),
        Edit::Text(9, -3),
        Edit::Text(14, -3),
    ];
    let aligns = |at: usize, s: BoxStyle| {
        [AlignItems::Baseline, AlignItems::LastBaseline].map(|align_items| {
            let s = BoxStyle {
                align_items,
                ..s.clone()
            };
            Edit::Style(at, s)
        })
    };
    let readers = [
        aligns(4, wrapping.clone()),
        aligns(11, at_least.clone()),
        aligns(15, row()),
    ];
    for reads in readers.concat() {
        for undone in [false, true] {
            let mut edits = edits.to_vec();
            if undone {
                edits.push(Edit::Undone(vec![reads.clone()]));
            }
            edits.push(reads.clone());
            assert_fresh(page.clone(), &edits);
        }
    }

    // 3 block > 4 block > 5 text, 6 block > 7 row > 8 hidden, 11 row > 12 block > 13 the box
    // that moves.
    let page = |with_text: bool| {
        let inside = if with_text { words(-1) } else { empty() };
        let shown = node(row(), vec![block(vec![node(entry(7.), vec![words(-2)])])]);
        let cards = vec![
            block(vec![block(vec![words(-1)])]),
            card(hidden(vec![empty(), inside]), shown),
        ];
        let cards = node(wrapping.clone(), cards);
        block(vec![node(row(), vec![cards])])
    };
    for (with_text, hides, undone, grown, last) in [
        (true, 2., moves(13, 3.), -9, Edit::Text(10, -1)),
        (
            false,
            3.,
            moves(12, 9.),
            -9,
            Edit::Style(9, style(Display::Block)),
        ),
        (
            false,
            7.,
            moves(12, 6.),
            -20,
            Edit::Style(9, style(Display::Block)),
        ),
    ] {
        let edits = [
            Edit::AtOnce(vec![moves(9, hides), moves(13, 2.)]),
            Edit::Undone(vec![undone]),
            Edit::Text(5, grown),
            last,
        ];
        assert_fresh(page(with_text), &edits);
    }
}

/// A box with an old baseline gets another root, whose first layout takes the layout of the box as it
/// is. The root settles to one with the new baseline. That is no fault, as nobody reads it.
#[test]
fn a_new_root_around_a_box_with_an_old_baseline_settles() {
    let moves = |top| node(entry(top), vec![text(style(Display::Block), -1)]);
    let list = node(flex(FlexDirection::Column), vec![block(vec![moves(5.)])]);
    let page = node(row(AlignItems::Center), vec![list]);
    let edits = [Edit::Style(3, entry(0.))];
    let (mut job, all, ..) = job_after(&in_width(320), &page, &edits, Lay::Edited);
    job.begin_txn();
    let root = job.txn_insert(None, page.0.clone());
    job.txn_reparent(all[1], root, 0);
    job.txn_remove_begin(all[0]);
    while !job.txn_remove_step() {}
    let roots = [(root, in_width(320), Solver::Flex)];
    let slices = LayoutCheckpoints::default();
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
    drop(task);
    done.unwrap();
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
    let baseline = |job: &LayoutSession| {
        let list = job.accepted_fragment(all[1]).unwrap();
        job.arena().get(list).baselines.first
    };
    let first = baseline(&job);
    job.settle();
    assert_ne!(first, baseline(&job));
}
