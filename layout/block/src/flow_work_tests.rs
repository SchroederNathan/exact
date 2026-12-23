use super::*;
use alloc::rc::Rc;

/// Restarts a linear scan of every exclusion at each band probe, as a
/// scan without the interval index would.
struct Rescan {
    frame: BlockFrame,
    seeded: bool,
}

impl SolverFrame for Rescan {
    fn step(&mut self, ctx: &mut StepContext<'_>, budget: &mut Budget) -> FrameStep {
        let held = budget.remaining.saturating_sub(1);
        budget.remaining -= held;
        let probing = matches!(self.frame.flow.phase, Phase::Flow)
            && self
                .frame
                .flow
                .child
                .as_ref()
                .is_some_and(|c| c.bfc && matches!(c.stage, Stage::Band));
        if self.seeded && probing {
            let mut visits = 0u32;
            for e in self.frame.flow.rects() {
                core::hint::black_box(e.rect);
                visits += 1;
            }
            self.frame.flow.exclusion_visits += visits;
        }
        let step = self.frame.step(ctx, budget);
        budget.remaining += held;
        step
    }
}

fn leaf() -> LeafMetrics {
    let px = |v: i32| U::from_raw(v * 64);
    let mut leaf = LeafMetrics::fixed([px(80), px(10)]);
    leaf.contributions[0].min_content = px(20);
    leaf
}

/// Exclusion probes of `n` stacked floats followed by `n` measured blocks
/// too wide to sit beside them.
fn probes(n: usize, seeded: bool) -> (u32, U) {
    let px = |v: f32| LengthValue::Px(v);
    let mut tree = SimpleTree::default();
    let root = tree.insert(
        None,
        BoxStyle {
            display: Display::Block,
            size: [px(100.), LengthValue::Auto],
            ..Default::default()
        },
    );
    for _ in 0..n {
        let float = BoxStyle {
            display: Display::Block,
            float: FloatSide::Left,
            size: [px(60.), px(10.)],
            ..Default::default()
        };
        tree.insert(Some(root), float);
    }
    for _ in 0..n {
        let node = tree.insert(
            Some(root),
            BoxStyle {
                display: Display::Block,
                ..Default::default()
            },
        );
        tree.set_measured_leaf(node, tree.epoch(node), Some(Rc::new(leaf())))
            .unwrap();
    }
    let mut registry = SolverRegistry::new(block_factory);
    registry.register_measured_leaves();
    let registry = registry.with_configured_factory(move |q| {
        let frame = BlockFrame::new(&q.kind);
        let rescan = Rescan { frame, seeded };
        (q.solver == Solver::Block).then(|| Ok(Box::new(rescan) as Box<dyn SolverFrame>))
    });
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry);
    let available = [
        Available::Definite(U::from_raw(100 * 64)),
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
        visits += budget.layout_work.exclusion_visits;
        match poll {
            Poll::Done(accepted) => {
                return (visits, job.arena().get(accepted.root).size.height);
            }
            Poll::Yielded => (),
            other => panic!("{other:?}"),
        }
    }
}

/// Each float and each measured block probes the index at most twice,
/// and the first block once more for each float bottom it passes:
/// at most 5n probes for n floats and n blocks, at two sizes eightfold
/// apart. Rescanning every rectangle at each probe is refused.
#[test]
fn band_probes_are_linear_in_floats_and_measured_blocks() {
    for n in [8, 64] {
        let start = std::time::Instant::now();
        let (visits, height) = probes(n, false);
        println!(
            "{n} floats and blocks: {visits} probes, {:?}",
            start.elapsed()
        );
        // The blocks stack below the floats.
        assert_eq!(height, U::from_raw((10 * n + 10 * n) as i32 * 64));
        let bound = 5 * n as u32;
        assert!(visits <= bound, "{n}: {visits} > {bound}");
        let (seeded, _) = probes(n, true);
        println!("{n} floats and blocks, rescanned: {seeded} probes");
        assert!(seeded > bound, "{n}: seed {seeded} within {bound}");
    }
}
