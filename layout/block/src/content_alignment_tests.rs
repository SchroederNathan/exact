use super::*;

/// Runs the real translation of every record a second time.
struct Twice {
    frame: BlockFrame,
    saved: Option<Alignment>,
    repeated: bool,
}

impl SolverFrame for Twice {
    fn step(&mut self, ctx: &mut StepContext<'_>, budget: &mut Budget) -> FrameStep {
        let held = budget.remaining.saturating_sub(1);
        budget.remaining -= held;
        let aligning = matches!(self.frame.flow.phase, Phase::AlignContent);
        if aligning && self.saved.is_none() {
            self.saved = Some(self.frame.flow.extras().alignment.clone());
        }
        let step = self.frame.step(ctx, budget);
        if aligning && !matches!(self.frame.flow.phase, Phase::AlignContent) && !self.repeated {
            self.repeated = true;
            self.frame.flow.extras().alignment = self.saved.take().unwrap();
            self.frame.flow.phase = Phase::AlignContent;
        }
        budget.remaining += held;
        step
    }
}

fn visits(n: usize, seeded: bool) -> u32 {
    let (tree, root) = work_tests::stack(
        n,
        BoxStyle {
            display: Display::Block,
            align_content: AlignContent::End,
            size: [LengthValue::Px(200.), LengthValue::Px(n as f32 + 20.)],
            ..Default::default()
        },
    );
    let registry = SolverRegistry::new(block_factory).with_configured_factory(move |q| {
        let frame = BlockFrame::new(&q.kind);
        let twice = Twice {
            frame,
            saved: None,
            repeated: !seeded,
        };
        (q.solver == Solver::Block).then(|| Ok(Box::new(twice) as Box<dyn SolverFrame>))
    });
    work_tests::measure(tree, root, 200, registry, |w| w.aligned_block_records).0
}

/// The development count refuses a second translation of the records,
/// at two sizes eightfold apart.
#[test]
fn a_repeated_translation_exceeds_one_visit_per_record() {
    for n in [8, 64] {
        assert_eq!(visits(n, false), n as u32);
        let seeded = visits(n, true);
        assert_eq!(seeded, 2 * n as u32);
        assert!(seeded > n as u32);
    }
}
