//! Grids without a column template: their items share one column, which
//! `grid-auto-columns` sizes. The boxes are Chromium's.
use super::*;

/// A grid or a flex container that only its cold path may answer, unless `.1` allows more.
struct Cold(Box<dyn SolverFrame>, fn() -> bool);
impl SolverFrame for Cold {
    fn prepare_for_pool(&mut self) -> bool {
        self.0.prepare_for_pool()
    }
    fn recycle(&mut self, node: NodeKey, kind: &QuestionKind) -> bool {
        self.0.recycle(node, kind)
    }
    fn try_answer_cold_inline(
        &self,
        kind: &QuestionKind,
        ctx: &StepContext<'_>,
        cold: &mut ColdContext<'_>,
        budget: &mut Budget,
    ) -> Option<Result<FrameAnswer, LayoutRefusal>> {
        self.0.try_answer_cold_inline(kind, ctx, cold, budget)
    }
    fn allows_cold_inline_dispatch(&self) -> bool {
        self.0.allows_cold_inline_dispatch()
    }
    fn step(&mut self, ctx: &mut StepContext<'_>, budget: &mut Budget) -> FrameStep {
        assert!((self.1)(), "the general solver laid out a container");
        self.0.step(ctx, budget)
    }
}

pub(super) fn assert_cold(root: &Node) {
    assert_cold_in(root, registry());
}

/// Also every flex container.
pub(super) fn assert_cold_with_flex(root: &Node) {
    assert_cold_in(root, registry_with_cold_flex());
}

fn registry_with_cold_flex() -> SolverRegistry {
    let mut registry = registry();
    registry.flex = |solver, kind| {
        let frame = exact_layout_flex::flex_factory(solver, kind)?;
        Ok(Box::new(Cold(frame, || false)))
    };
    registry
}

fn cold_grid(_: NodeKey, kind: &QuestionKind) -> Result<Box<dyn SolverFrame>, LayoutRefusal> {
    let frame = Box::new(exact_layout_grid::GridFrame::new(kind));
    Ok(Box::new(Cold(frame, || false)))
}

/// Also every flex container and every block.
pub(super) fn assert_cold_with_blocks(root: &Node) {
    let mut registry = registry();
    registry.flex = |solver, kind| {
        let frame = exact_layout_flex::flex_factory(solver, kind)?;
        Ok(Box::new(Cold(frame, || false)))
    };
    registry.block = |solver, kind| {
        let frame = exact_layout_block::block_factory_with_measured_leaves(solver, kind)?;
        Ok(Box::new(Cold(frame, || false)))
    };
    assert_cold_in(root, registry);
}

fn assert_cold_in(root: &Node, mut registry: SolverRegistry) {
    let mut tree = SimpleTree::default();
    let key = insert(&mut tree, None, root);
    let solver = tree.style(key).display.child_solver();
    registry.grid = cold_grid;
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    job.start(key, viewport(), solver).unwrap();
    assert!(matches!(
        job.step(&mut Budget::new(u32::MAX)),
        Poll::Done(_)
    ));
}

fn spaced(auto_columns: Vec<GridTrackSize>) -> BoxStyle {
    let mut grid = style(Display::Grid);
    grid.grid_container.auto_tracks[0] = auto_columns;
    grid.gap = [px(7.), px(4.)];
    grid
}

pub(super) fn box_of(width: f32, height: f32) -> Node {
    let mut item = style(Display::Block);
    item.size = [px(width), px(height)];
    node(item, vec![])
}

#[test]
fn a_grid_without_a_template_has_one_column() {
    let fixed = |width| GridTrackSize::Length(px(width));
    let flexible = GridTrackSize::MinMax(Box::new((fixed(0.), GridTrackSize::Fr(1.))));
    for (auto_columns, column, height) in [
        (vec![], 320., 16.),
        (vec![GridTrackSize::Auto, fixed(9.)], 320., 16.),
        (vec![fixed(90.), fixed(9.)], 90., 48.),
        (vec![flexible], 320., 16.),
    ] {
        let grid = || {
            let items = vec![text(style(Display::Block)), box_of(30., 10.)];
            node(spaced(auto_columns.clone()), items)
        };
        assert_cold(&grid());
        let boxes = [
            [0., 0., 320., height + 14.],
            [0., 0., column, height],
            [0., height + 4., 30., 10.],
        ];
        assert_boxes(grid(), &boxes);
    }
}

#[test]
fn a_grid_without_a_template_is_as_wide_as_its_widest_item() {
    let row = || {
        let items = vec![box_of(30., 10.), text(style(Display::Block))];
        let grid = node(spaced(vec![]), items);
        node(style(Display::Flex), vec![grid, box_of(20., 5.)])
    };
    assert_cold(&row());
    let boxes = [
        [0., 0., 320., 30.],
        [0., 0., 200., 30.],
        [0., 0., 30., 10.],
        [0., 14., 200., 16.],
        [200., 0., 20., 5.],
    ];
    assert_boxes(row(), &boxes);
}

/// An item past the first column makes more of them (CSS Grid 2 §7.5).
#[test]
fn an_item_over_two_columns_adds_one_to_a_grid_without_a_template() {
    let mut wide = style(Display::Block);
    wide.size[1] = px(10.);
    wide.grid_item.placement[0][0] = GridLine::Span(2);
    let small = |height| {
        let mut item = style(Display::Block);
        item.size[1] = px(height);
        node(item, vec![])
    };
    let items = vec![small(6.), node(wide, vec![]), small(8.)];
    assert_boxes(
        node(spaced(vec![]), items),
        &[
            [0., 0., 320., 32.],
            [0., 0., 156.5, 6.],
            [0., 10., 320., 10.],
            [0., 24., 156.5, 8.],
        ],
    );
}

/// The pass that records a first layout, and an edit in the grid.
#[test]
fn a_grid_of_few_items_without_a_template_settles_on_the_cold_path() {
    for items in 1..=4 {
        let mut tree = SimpleTree::default();
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let root = insert(&mut tree, None, &node(column, vec![]));
        let grid = tree.insert(Some(root), spaced(vec![]));
        let children: Vec<_> = (0..items)
            .map(|_| insert(&mut tree, Some(grid), &box_of(30., 10.)))
            .collect();
        let mut registry = registry_with_cold_flex();
        registry.grid = cold_grid;
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        turn(&mut job, root, |_| ());
        job.settle();
        let height = |job: &LayoutJob| {
            let grid = job.accepted_fragment(grid).unwrap();
            job.arena().get(grid).size.height
        };
        assert_eq!(height(&job), units(14 * items - 4));
        let mut higher = job.tree().style(children[0]).clone();
        higher.size[1] = px(25.);
        turn(&mut job, root, |job| {
            job.txn_set_style(children[0], higher.clone())
        });
        assert_eq!(height(&job), units(14 * items + 11));
    }
}

/// A grid of many items is left to the general solver when a first layout is recorded, but not the
/// boxes around it. A resize records less, so its fast path takes the grid.
#[test]
fn a_root_settles_around_a_grid_that_the_next_resize_takes_on_the_cold_path() {
    thread_local! {
        static GENERAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let mut tree = SimpleTree::default();
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    let root = insert(&mut tree, None, &node(column, vec![]));
    let grid = tree.insert(Some(root), spaced(vec![]));
    for _ in 0..5 {
        insert(&mut tree, Some(grid), &box_of(30., 10.));
    }
    let mut registry = registry_with_cold_flex();
    registry.grid = |_, kind| {
        let frame = Box::new(exact_layout_grid::GridFrame::new(kind));
        Ok(Box::new(Cold(frame, || GENERAL.get())))
    };
    let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
    turn(&mut job, root, |_| ());
    GENERAL.set(true);
    job.settle();
    GENERAL.set(false);
    for width in [300, 280] {
        turn_at(&mut job, root, width, |_| ());
        let grid = job.accepted_fragment(grid).unwrap();
        assert_eq!(job.arena().get(grid).size.width, units(width));
    }
}

fn turn(job: &mut LayoutJob, root: NodeKey, edit: impl FnOnce(&mut LayoutJob)) {
    turn_at(job, root, 320, edit);
}

fn turn_at(job: &mut LayoutJob, root: NodeKey, width: i32, edit: impl FnOnce(&mut LayoutJob)) {
    let mut space = viewport();
    let width = units(width);
    space.available[0] = Available::Definite(width);
    space.percent_basis[0] = Some(width);
    job.begin_txn();
    edit(job);
    let slices = LayoutCheckpoints::default();
    let roots = [(root, space, Solver::Flex)];
    let mut task = job.txn_revalidate_roots(&roots, &slices);
    let mut budget = Budget::new(u32::MAX);
    let result = slices.run_to_completion(task.as_mut(), &mut budget);
    result.unwrap();
    drop(task);
    while !job.commit_txn(&mut Budget::new(u32::MAX)) {}
}
