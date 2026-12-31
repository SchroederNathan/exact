//! An edit in a box that keeps its size marks the boxes above it. A turn that is rolled back takes
//! its marks back, whatever else it did to those boxes before or after.
use super::unread_texts::{job, lay, FLEX_SOLVERS};
use super::*;

const PAGE: usize = 0;
const LIST: usize = 1;
const FIRST: usize = 2;
const IN_FIRST: usize = 3;
const SECOND: usize = 4;
const IN_SECOND: usize = 5;
const FREE: usize = 6;
const BESIDE: usize = 8;

/// Two boxes of a given size with a text in each, and a text that decides how high the list is.
fn page(list: BoxStyle) -> Node {
    let given = || {
        let mut s = sized(px(200.), px(100.));
        s.flex_shrink = 0.;
        node(s, vec![text(style(Display::Block), 3)])
    };
    let free = text(style(Display::Block), 3);
    let list = node(list, vec![given(), given(), free]);
    let beside = node(style(Display::Block), vec![text(style(Display::Block), 2)]);
    node(style(Display::Block), vec![list, beside])
}

/// A part of a turn, laid out before the next one.
#[derive(Clone, Copy, Debug)]
enum Part {
    Text(usize, i32),
    Width(i32),
    Padding(usize),
    Remove(usize),
    /// A box of the first one's kind at the end of the list, and then another text in it.
    Insert,
    Move(usize),
}
use Part::{Insert, Move, Padding, Remove, Text, Width};

fn revalidate(job: &mut LayoutSession, root: NodeKey, width: i32) {
    let solver = job.tree().style(root).display.child_solver();
    let slices = LayoutCheckpoints::default();
    let roots = [(root, in_width(width), solver)];
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let done = slices.run_to_completion(task.as_mut(), &mut Budget::new(u32::MAX));
    drop(task);
    done.unwrap();
}

fn words(job: &mut LayoutSession, text: NodeKey, words: i32) {
    job.txn_set_leaf(text, images::source(words));
}

/// Applies the parts, each laid out, and returns the marks after each.
fn apply(job: &mut LayoutSession, all: &[NodeKey], parts: &[Part]) -> Vec<usize> {
    let mut width = 320;
    let mut marks = vec![];
    for &part in parts {
        match part {
            Text(at, n) => words(job, all[at], n),
            Width(to) => width = to,
            Padding(at) => {
                let mut s = job.tree().style(all[at]).clone();
                s.padding[0] = px(7.);
                job.txn_set_style(all[at], s);
            }
            Remove(at) => {
                job.txn_remove_begin(all[at]);
                while !job.txn_remove_step() {}
            }
            Insert => {
                let new = job.txn_insert(Some(all[LIST]), sized(px(200.), px(100.)));
                let mut s = style(Display::Block);
                s.leaf_sizing = LeafSizing::BlockText;
                let text = job.txn_insert(Some(new), s);
                words(job, text, 3);
                revalidate(job, all[PAGE], width);
                words(job, text, 30);
            }
            Move(at) => job.txn_reparent(all[at], all[PAGE], 0),
        }
        revalidate(job, all[PAGE], width);
        marks.push(job.state_text().matches("held Below").count());
    }
    marks
}

fn commit(job: &mut LayoutSession, all: &[NodeKey], part: Part) {
    job.begin_txn();
    apply(job, all, &[part]);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
}

/// The turns `before` are committed. The one of `parts` is rolled back, a record at a time or at
/// once, and leaves what was there. Returns the marks that `before` left, and those of the turn.
#[track_caller]
fn assert_undone(list: &BoxStyle, before: &[Part], parts: &[Part]) -> (usize, Vec<usize>) {
    let mut found = None;
    for flex in FLEX_SOLVERS {
        for budget in [1, u32::MAX] {
            let (mut job, all) = job(&page(list.clone()), flex);
            lay(&mut job, all[PAGE], |_| ()).unwrap();
            job.settle();
            for &part in before {
                commit(&mut job, &all, part);
            }
            let state = job.state_text();
            job.begin_txn();
            let marks = apply(&mut job, &all, parts);
            while job.rollback_txn(&mut Budget::new(budget)).is_none() {}
            let undone = job.state_text();
            for (was, is) in core::iter::zip(state.lines(), undone.lines()) {
                assert_eq!(was, is, "after {before:?} and an undone {parts:?}");
            }
            assert_eq!(state.lines().count(), undone.lines().count());
            // An answer that the turn left in a cache would show in one of these.
            let (mut fresh, _) = super::unread_texts::job(&page(list.clone()), flex);
            lay(&mut fresh, all[PAGE], |_| ()).unwrap();
            for &part in before {
                commit(&mut fresh, &all, part);
            }
            for next in [Width(320), Width(200), Text(FREE, 5), Text(IN_FIRST, 9)] {
                let [seen, expected] = [&mut job, &mut fresh].map(|job| {
                    commit(job, &all, next);
                    let mut found = (vec![], vec![]);
                    let id = job.accepted_fragment(all[PAGE]).unwrap();
                    boxes(job, id, LayoutPoint::default(), &mut found.0, &mut found.1);
                    found.0
                });
                assert_eq!(
                    seen, expected,
                    "{next:?} after {before:?} and an undone {parts:?}"
                );
            }
            let marked = state.matches("held Below").count();
            found = Some((marked, marks));
        }
    }
    found.unwrap()
}

/// `turns` with the marks after each part, in lists of three kinds. `left` marks are there before.
#[track_caller]
fn assert_all_undone(before: &[Part], left: usize, turns: &[(&[Part], &[usize])]) {
    for list in [style(Display::Block), column(), grid(Display::Grid, 1)] {
        for &(parts, marks) in turns {
            let expected = (left, marks.to_vec());
            assert_eq!(assert_undone(&list, before, parts), expected, "{parts:?}");
        }
    }
}

const EDIT: Part = Text(IN_FIRST, 30);
const OTHER: Part = Text(IN_SECOND, 30);

#[test]
fn a_rollback_takes_back_marks_and_what_changed_after_them() {
    let turns: &[(&[Part], &[usize])] = &[
        (&[EDIT], &[2]),
        (&[EDIT, Text(FREE, 30)], &[2, 0]),
        (&[EDIT, Padding(LIST)], &[2, 0]),
        (&[EDIT, Width(200)], &[2, 0]),
        (&[EDIT, Width(200), Width(320)], &[2, 0, 0]),
    ];
    assert_all_undone(&[], 0, turns);
}

#[test]
fn a_rollback_takes_back_marks_after_another_change_and_repeated_ones() {
    let turns: &[(&[Part], &[usize])] = &[
        (&[Text(FREE, 30), EDIT], &[0, 2]),
        (&[EDIT, OTHER], &[2, 2]),
        (&[EDIT, Text(IN_FIRST, 9)], &[2, 2]),
        (&[EDIT, Text(FREE, 30), Text(IN_FIRST, 9)], &[2, 0, 2]),
    ];
    assert_all_undone(&[], 0, turns);
}

/// The first turn's marks stay, or a later turn has laid the list out again, or only the page, which
/// renews the list.
#[test]
fn a_rollback_leaves_the_marks_of_earlier_turns() {
    let turns: &[(&[Part], &[usize])] = &[(&[EDIT], &[2]), (&[Text(FREE, 30)], &[0])];
    assert_all_undone(&[OTHER], 2, turns);
    let turns: &[(&[Part], &[usize])] = &[(&[EDIT], &[2]), (&[EDIT, Text(FREE, 3)], &[2, 0])];
    assert_all_undone(&[OTHER, Text(FREE, 30)], 0, turns);
    let turns: &[(&[Part], &[usize])] = &[(&[EDIT], &[2]), (&[EDIT, Text(BESIDE, 3)], &[2, 0])];
    assert_all_undone(&[OTHER, Text(BESIDE, 30)], 0, turns);
}

#[test]
fn a_rollback_takes_back_marks_on_boxes_that_came_went_or_moved() {
    let turns: &[(&[Part], &[usize])] = &[
        (&[EDIT, Remove(LIST)], &[2, 0]),
        (&[EDIT, Remove(FIRST)], &[2, 0]),
        (&[EDIT, Move(FIRST)], &[2, 0]),
        (&[EDIT, Move(SECOND), OTHER], &[2, 0, 1]),
        (&[Insert], &[2]),
        (&[EDIT, Insert], &[2, 2]),
    ];
    assert_all_undone(&[], 0, turns);
}
