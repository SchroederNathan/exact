//! A row item whose flex base size is its max-content contribution asks for its
//! automatic minimum only when its line shrinks (LLP 1186, "Few questions").
use exact_layout::*;
use std::cell::Cell;
use std::rc::Rc;

fn px(v: i32) -> LayoutUnit {
    LayoutUnit::from_raw(v * 64)
}

/// Words of `word` px laid on lines 16 px tall. Counts the min-content questions.
struct Text {
    natural: i32,
    word: i32,
    unwrapped: bool,
    minimums: Rc<Cell<usize>>,
}

impl MeasureLeaf for Text {
    fn natural_block_is_final(&self) -> bool {
        true
    }
    fn unwrapped_text(&self) -> Result<Option<[LayoutUnit; 3]>, LeafFailure> {
        Ok(self.unwrapped.then(|| [px(self.natural), px(16), px(12)]))
    }
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let Some(w) = known[0] else {
            self.minimums.set(self.minimums.get() + 1);
            let mut m = LeafMetrics::fixed([px(self.natural), px(16)]);
            m.contributions[0].min_content = px(self.word);
            m.baseline = Some(px(12));
            return Ok(m);
        };
        let fit = self.word.max(w.raw() / 64 / self.word * self.word);
        let lines = (self.natural + fit - 1) / fit;
        let mut m = LeafMetrics::fixed([w, px(16 * lines.max(1))]);
        m.size[1] = known[1].unwrap_or(m.size[1]);
        m.baseline = Some(px(12));
        Ok(m)
    }
}

fn registry() -> SolverRegistry {
    let mut r = SolverRegistry::new(exact_layout_block::block_factory);
    exact_layout_block::register_block(&mut r);
    exact_layout_flex::register_flex(&mut r);
    r.register_measured_leaves();
    r
}

fn row(width: Option<i32>) -> BoxStyle {
    BoxStyle {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        size: [
            width.map_or(LengthValue::Auto, |w| LengthValue::Px(w as f32)),
            LengthValue::Auto,
        ],
        ..Default::default()
    }
}

/// A row of `width` px holding three texts, the first two in a nested row when
/// `nested`, laid out once. Returns each box's offset and size in its parent, and
/// the minimums asked.
fn lay_out(width: i32, nested: bool, unwrapped: bool) -> (Vec<[LayoutUnit; 4]>, usize) {
    let minimums = Rc::new(Cell::new(0));
    let mut tree = SimpleTree::default();
    let root = tree.insert(None, row(Some(width)));
    let inner = if nested {
        tree.insert(Some(root), row(None))
    } else {
        root
    };
    let text = BoxStyle {
        display: Display::Block,
        leaf_sizing: LeafSizing::BlockText,
        ..Default::default()
    };
    for (parent, natural) in [(inner, 120), (inner, 90), (root, 150)] {
        let node = tree.insert(Some(parent), text.clone());
        let source = Rc::new(Text {
            natural,
            word: 30,
            unwrapped,
            minimums: minimums.clone(),
        });
        tree.set_measured_leaf(node, tree.epoch(node), Some(source))
            .unwrap();
    }
    let releases = LayoutReleases::default();
    let mut job = releases.job(1, 1, tree, registry());
    let space = ConstraintSpace::root(
        [Available::Definite(px(width)), Available::MaxContent],
        EnvRevision(0),
    );
    job.start(root, space, Solver::Flex).unwrap();
    let Poll::Done(answer) = job.step(&mut Budget::new(u32::MAX)) else {
        panic!("expected a layout")
    };
    let mut boxes = vec![];
    let mut stack = vec![answer.root];
    while let Some(id) = stack.pop() {
        job.arena().with(id, |f| {
            for c in f.children.iter() {
                job.arena().with(c.fragment, |child| {
                    boxes.push([c.offset.x, c.offset.y, child.size.width, child.size.height]);
                });
                stack.push(c.fragment);
            }
        });
    }
    (boxes, minimums.get())
}

#[test]
fn a_row_that_fits_asks_no_minimum_and_one_that_shrinks_honours_it() {
    // The items' max-content widths sum to 360 px. Their minimums are 30 px each.
    for (width, nested) in [400, 360, 200, 60]
        .into_iter()
        .flat_map(|w| [(w, false), (w, true)])
    {
        let (deferred, asked) = lay_out(width, nested, true);
        let (eager, _) = lay_out(width, nested, false);
        let tree = if nested { "nested" } else { "flat" };
        assert_eq!(
            deferred, eager,
            "a deferred minimum moved a box in the {tree} row at {width} px"
        );
        if width >= 360 {
            assert_eq!(
                asked, 0,
                "the {tree} row asked for a minimum at {width} px, where it fits"
            );
        } else {
            assert!(
                asked > 0,
                "the {tree} row read no minimum at {width} px, where it shrinks"
            );
        }
    }
}
