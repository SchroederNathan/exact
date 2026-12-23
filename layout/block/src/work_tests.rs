use super::*;

pub(super) fn stack(n: usize, parent: BoxStyle) -> (SimpleTree, NodeKey) {
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, parent);
    for _ in 0..n {
        let child = BoxStyle {
            display: Display::Block,
            size: [LengthValue::Px(2.), LengthValue::Px(1.)],
            ..Default::default()
        };
        tree.insert(Some(root), child);
    }
    (tree, root)
}

pub(super) fn measure(
    tree: SimpleTree,
    root: NodeKey,
    width: i32,
    registry: SolverRegistry,
    count: fn(LayoutWork) -> u32,
) -> (u32, U) {
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry);
    let available = [
        Available::Definite(U::from_raw(width * 64)),
        Available::MaxContent,
    ];
    job.start(
        root,
        ConstraintSpace::root(available, EnvRevision(1)),
        Solver::Block,
    )
    .unwrap();
    let mut visits = 0;
    loop {
        let mut budget = Budget::new(8);
        let poll = job.step(&mut budget);
        visits += count(budget.layout_work);
        match poll {
            Poll::Done(accepted) => {
                return (visits, job.arena().get(accepted.root).size.height);
            }
            Poll::Yielded => (),
            other => panic!("{other:?}"),
        }
    }
}
