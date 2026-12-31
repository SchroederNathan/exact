use super::*;

/// One label switches its guard to a source `n` other labels already read.
fn guard_switch(n: usize, copy_seed: bool) -> (usize, Vec<Vec<usize>>) {
    let mut graph = Bindings::<u32, (), ()>::new(2);
    for _ in 0..n {
        graph.subscribe(Binding {
            body: (),
            target: (),
            reads: BTreeSet::from([1]),
        });
    }
    let switching = graph.bindings.len();
    graph.subscribe(Binding {
        body: (),
        target: (),
        reads: BTreeSet::from([0]),
    });
    let mut candidate = Candidate::<u32>::default();
    candidate.copy_seed = copy_seed;
    candidate.subscribe(&graph, switching, BTreeSet::from([1]));
    let staged = candidate.staged();
    candidate.install(&mut graph);
    (
        staged,
        graph.readers.iter().map(|r| r.iter().collect()).collect(),
    )
}

#[test]
fn a_guard_switch_stages_its_own_edges_only() {
    for n in [8, 64] {
        let (staged, readers) = guard_switch(n, false);
        assert_eq!(staged, 2, "one edge leaves source 0 and one joins source 1");
        assert!(readers[0].is_empty());
        assert_eq!(readers[1].len(), n + 1);
        let (seeded, seeded_readers) = guard_switch(n, true);
        assert_eq!(
            seeded_readers, readers,
            "the seed's subscriptions are the same"
        );
        assert_eq!(seeded, 2 + 1 + n, "copying the reader sets is refused");
        assert_ne!(seeded, staged);
    }
}

#[test]
fn unchanged_subscribe_stages_nothing_and_double_subscribe_reverts_cleanly() {
    let mut graph = Bindings::<u32, (), ()>::new(3);
    graph.subscribe(Binding {
        body: (),
        target: (),
        reads: BTreeSet::from([0, 2]),
    });
    let mut candidate = Candidate::<u32>::default();
    // Unchanged reads take the fast no-op path.
    candidate.subscribe(&graph, 0, BTreeSet::from([0, 2]));
    assert_eq!(candidate.staged(), 0);
    assert!(candidate.dependencies.is_empty());

    // Changing reads and then changing back within the same candidate must update the staged entry.
    candidate.subscribe(&graph, 0, BTreeSet::from([1]));
    assert_eq!(candidate.staged(), 3);
    candidate.subscribe(&graph, 0, BTreeSet::from([0, 2]));
    candidate.install(&mut graph);
    let readers: Vec<Vec<usize>> = graph.readers.iter().map(|r| r.iter().collect()).collect();
    assert_eq!(readers, vec![vec![0], vec![], vec![0], vec![]]);
    assert_eq!(graph.bindings[0].reads, BTreeSet::from([0, 2]));
}

#[test]
fn readers_enter_the_queue_in_declaration_order_after_their_last_dependency() {
    let mut order = DependencyOrder::new(8);
    for (body, source) in [(5, 0), (3, 1), (2, 0), (4, 1), (5, 0), (7, 6), (6, 6)] {
        order.reads(body, source);
    }
    assert_eq!(order.resolvable(), [0, 1, 2, 5, 3, 4]);
}

#[test]
fn a_first_change_compares_its_source_once_and_an_undo_leaves_no_change() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    let compared = Rc::new(Cell::new(0));
    let mut core = CoreSession::new(1);
    let mut graph = Bindings::<(u32, Rc<Cell<usize>>), (), ()>::new(1);
    graph.source(&mut core, (0, compared.clone())).unwrap();
    let mut candidate = Candidate::default();
    core.turn(|turn| {
        // A repeat stops at the staged value. Only a later change can restore the committed one.
        for (value, comparisons) in [(0, 1), (1, 1), (1, 1), (2, 2), (0, 2)] {
            compared.set(0);
            let mut affected = BTreeSet::new();
            let staged = (value, compared.clone());
            candidate.stage(&graph, turn, 0, staged, &mut affected, |a, b| {
                a.1.set(a.1.get() + 1);
                a.0 == b.0
            })?;
            assert_eq!(compared.get(), comparisons, "staging {value}");
            let change = candidate.changes.get(&0).map(|change| change.0);
            assert_eq!(change, (value != 0).then_some(value));
        }
        Ok(())
    })
    .unwrap();
}
