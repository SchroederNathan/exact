use super::*;
use crate::keyed::{instances::LocalWrites, tree::Subscriptions};
use alloc::{format, string::String};

#[test]
fn repeated_sibling_rows_share_read_sets_and_preserve_merged_parent_reads() {
    let paths: Vec<String> = (0..16).map(|i| format!("/0:4:r{i:02}")).collect();
    let items: Vec<u32> = (0..16).collect();
    let writes = LocalWrites::<u32>::default();
    let mut subs = Subscriptions::<u32>::new(BTreeSet::new(), None);
    let mut sib = subs.candidate(&BTreeSet::new(), &writes);
    sib.occurrences(&paths, &items, |a, b| a == b, |_, _| false);

    let mut reads = BTreeSet::new();
    for (i, path) in paths.iter().enumerate() {
        assert!(sib
            .begin(i, path, &mut reads, (i, i * 8, 0), 10_000, false, |_| true)
            .is_none());
        reads.insert(2);
        reads.insert(7);
        if i == 8 {
            reads.insert(99);
        }
        sib.finish(i, &mut reads, (i + 1, (i + 1) * 8, 0), false);
    }
    assert_eq!(reads, BTreeSet::from([2, 7, 99]));
    // Identical consecutive siblings share the same Rc<BTreeSet<usize>> allocation.
    let first = sib.parts[0].reads.as_ref().expect("row 0 reads");
    for i in 1..8 {
        let cur = sib.parts[i].reads.as_ref().expect("row reads");
        assert!(Rc::ptr_eq(first, cur), "row {i} should share Rc with row 0");
    }
    assert!(!Rc::ptr_eq(first, sib.parts[8].reads.as_ref().unwrap()));

    // Reuse turn must still reconstruct the exact union of all rows' reads.
    subs = Subscriptions::new(reads, Some(sib));
    let mut sib2 = subs.candidate(&BTreeSet::from([123]), &writes);
    sib2.occurrences(&paths, &items, |a, b| a == b, |_, _| false);
    let mut reused_reads = BTreeSet::new();
    for (i, path) in paths.iter().enumerate() {
        if i == 1 {
            // A caller can collect the next group of reads separately.
            reused_reads = BTreeSet::from([17]);
        }
        assert!(sib2
            .begin(
                i,
                path,
                &mut reused_reads,
                (i, i * 8, 0),
                10_000,
                false,
                |_| true,
            )
            .is_some());
        if i == 1 {
            assert_eq!(reused_reads, BTreeSet::from([2, 7, 17]));
        }
    }
    assert_eq!(reused_reads, BTreeSet::from([2, 7, 17, 99]));
}

#[test]
fn plain_subscription_storage() {
    let reads = Subscriptions::<usize>::new(BTreeSet::new(), None);
    assert_eq!(
        core::mem::size_of_val(&*reads.cells),
        core::mem::size_of::<BTreeSet<usize>>()
    );
}

#[test]
fn corresponding_descendants_share_only_equal_reads() {
    let mut parts = Siblings::<usize>::default();
    let mut reads = BTreeSet::new();
    for (i, cell) in [7, 7, 8].into_iter().enumerate() {
        let start = (i, 0, 0);
        let end = (i + 1, 1, 0);
        for (level, index) in [i, 0, 0].into_iter().enumerate() {
            let path = format!("/{i}{}", "/0".repeat(level));
            assert!(parts
                .begin(index, &path, &mut reads, start, 100, false, |_| true)
                .is_none());
            // The first two rows use cache slot 5 at all three levels.
            if level == 0 {
                reads.insert(1);
            } else if level == 1 {
                reads.insert(6);
            }
        }
        reads.extend([cell, 9]);
        for index in [0, 0, i] {
            parts.finish(index, &mut reads, end, false);
        }
    }
    assert_eq!(reads, BTreeSet::from([1, 6, 7, 8, 9]));
    assert!(Rc::ptr_eq(
        parts.parts[0].reads.as_ref().unwrap(),
        parts.parts[1].reads.as_ref().unwrap()
    ));
    let leaf = |i: usize| {
        parts.parts[i].child_slice()[0].child_slice()[0]
            .reads
            .as_ref()
            .unwrap()
    };
    assert!(Rc::ptr_eq(leaf(0), leaf(1)));
    assert_eq!(**leaf(2), BTreeSet::from([8, 9]));
}

#[test]
fn repeated_reads_share_across_siblings_but_not_after_a_cell_changes() {
    let mut parts = Siblings::<u32>::default();
    let mut reads = BTreeSet::new();
    for (i, pair) in [[2, 7], [3, 9], [2, 7], [2, 9]].into_iter().enumerate() {
        let path = format!("/{i}");
        assert!(parts
            .begin(i, &path, &mut reads, (i, i, 0), 8, false, |_| true)
            .is_none());
        reads.extend(pair);
        parts.finish(i, &mut reads, (i + 1, i + 1, 0), true);
    }
    let set = |i: usize| parts.parts[i].reads.as_ref().unwrap();
    assert!(Rc::ptr_eq(set(0), set(2)));
    assert_eq!(**set(3), BTreeSet::from([2, 9]));
    assert_eq!(reads, BTreeSet::from([2, 3, 7, 9]));
}
