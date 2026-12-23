use super::*;
use exact_layout_flex::balanced_flex_factory as flex_factory;
use LengthValue::Px;

fn lines(widths: &[f32], limit: f32, gap: f32, expected: &[usize]) {
    let parent = BoxStyle {
        flex_wrap: FlexWrap::Balance,
        size: [Px(limit), LengthValue::Auto],
        gap: [Px(gap), Px(0.)],
        ..container()
    };
    let items: Vec<_> = widths.iter().copied().map(item).collect();
    for slice in [1, u32::MAX] {
        let (tree, root) = flat(parent.clone(), &items);
        let (laid, _) = run(tree, root, ConstraintSpace::default(), flex_factory, slice);
        let mut counts = Vec::new();
        let mut last = None;
        for (offset, _) in children(&laid) {
            if last != Some(offset.y) {
                last = Some(offset.y);
                counts.push(0);
            }
            *counts.last_mut().unwrap() += 1;
        }
        assert_eq!(counts, expected, "{widths:?} at {slice}");
    }
}

#[test]
fn balance_minimizes_squared_slack_at_the_greedy_line_count() {
    lines(&[25.; 4], 100., 10., &[2, 2]);
    lines(
        &[20., 20., 20., 20., 100., 20., 20., 20., 10., 70.],
        100.,
        10.,
        &[2, 2, 1, 3, 2],
    );
    lines(
        &[
            100., 20., 40., 70., 20., 10., 250., 20., 50., 65., 50., 55., 50., 50., 90., 50., 20.,
            20., 50., 50., 65., 65., 50., 150., 50., 50.,
        ],
        250.,
        10.,
        &[2, 4, 1, 3, 3, 3, 4, 3, 1, 2],
    );
}

#[test]
fn balance_breaks_ties_at_the_earliest_line_that_can_take_more_items() {
    lines(&[25.; 7], 100., 10., &[3, 2, 2]);
    lines(&[25.; 8], 100., 10., &[3, 3, 2]);
    lines(&[100., 0., 80.], 100., 0., &[2, 1]);
    lines(&[90., 0., 80.], 100., 10., &[1, 2]);
    lines(&[50., 300., 20., 20.], 100., 10., &[1, 1, 2]);
    lines(&[150., 0.], 100., 0., &[1, 1]);
}

#[test]
fn zero_main_space_gives_each_balanced_item_a_line() {
    lines(&[0.; 3], 0., 0., &[1, 1, 1]);
    lines(&[0.; 3], 1. / 64., 0., &[3]);
    lines(&[0.; 3], 1., 1., &[2, 1]);
}

#[test]
fn a_percentage_gap_uses_the_fitted_width_when_breaking_lines() {
    let card = BoxStyle {
        size: [Px(30.), Px(14.)],
        flex_shrink: 0.,
        ..item(30.)
    };
    let cards = [card.clone(), card];
    for (display, fitted) in [
        (Display::InlineFlex, None),
        (Display::Flex, Some((px(60.), Definite(false)))),
    ] {
        let space = ConstraintSpace {
            fixed: [fitted, None],
            ..Default::default()
        };
        for (wrap, height, x, y) in [
            (FlexWrap::Balance, 28., 0., 14.),
            (FlexWrap::Wrap, 28., 0., 14.),
            (FlexWrap::Nowrap, 14., 36., 0.),
        ] {
            let style = BoxStyle {
                display,
                size: [LengthValue::Auto; 2],
                flex_wrap: wrap,
                gap: [LengthValue::Percent(0.1); 2],
                ..container()
            };
            for slice in [1, u32::MAX] {
                let (tree, root) = flat(style.clone(), &cards);
                let (laid, _) = run(tree, root, space, flex_factory, slice);
                let size = laid.fragments[laid.root.0 as usize].size;
                assert_eq!(
                    [size.width, size.height],
                    [60., height].map(px),
                    "{wrap:?} {display:?} {slice}"
                );
                assert_eq!(children(&laid)[1].0, LayoutPoint { x: px(x), y: px(y) });
            }
        }
    }
}

#[test]
fn a_fitted_width_supplies_the_ratio_height_for_items_and_line_gaps() {
    let card = BoxStyle {
        flex_basis: LengthValue::Auto,
        size: [Px(40.), LengthValue::Percent(0.25)],
        flex_shrink: 0.,
        ..item(0.)
    };
    let cards = vec![card; 3];
    for fitted in [None, Some((px(120.), Definite(false)))] {
        let space = ConstraintSpace {
            fixed: [fitted, None],
            ..Default::default()
        };
        for wrap in [FlexWrap::Nowrap, FlexWrap::Wrap, FlexWrap::Balance] {
            let style = BoxStyle {
                display: Display::InlineFlex,
                size: [LengthValue::Auto; 2],
                aspect_ratio: Some(AspectRatio::new(2., 1.)),
                flex_wrap: wrap,
                gap: [LengthValue::Percent(0.1); 2],
                ..container()
            };
            for slice in [1, u32::MAX] {
                let (tree, root) = flat(style.clone(), &cards);
                let (laid, _) = run(tree, root, space, flex_factory, slice);
                let (at, size) = children(&laid)[2];
                let y = if wrap == FlexWrap::Nowrap { 0. } else { 33. };
                assert_eq!(
                    [size.height, at.y],
                    [15., y].map(px),
                    "{wrap:?} {fitted:?} at {slice}"
                );
            }
        }
    }
}

#[test]
fn balance_preserves_signed_margins_for_the_freeze_loop() {
    let parent = BoxStyle {
        flex_wrap: FlexWrap::Balance,
        gap: [Px(10.); 2],
        ..container()
    };
    let mut items = [150., 0., 0., 0.].map(|basis| BoxStyle {
        flex_grow: 1.,
        ..item(basis)
    });
    items[1].margin = [Px(0.), Px(-50.), Px(0.), Px(-50.)];
    items[1].max_size[0] = Px(10.);
    items[3].max_size[0] = Px(50.);
    for slice in [1, u32::MAX] {
        let (tree, root) = flat(parent.clone(), &items);
        let (laid, _) = run(tree, root, ConstraintSpace::default(), flex_factory, slice);
        let actual = children(&laid);
        assert_eq!(actual[1].0.y, px(20.));
        assert_eq!(actual[1].0.x, px(-50.));
        assert_eq!(
            actual.iter().map(|c| c.1.width).collect::<Vec<_>>(),
            [100., 10., 120., 50.].map(px)
        );
    }
}

#[test]
fn balanced_columns_reverse_the_cross_axis_after_line_selection() {
    for (wrap, xs) in [
        (FlexWrap::Balance, [0., 0., 30., 30.]),
        (FlexWrap::BalanceReverse, [30., 30., 0., 0.]),
    ] {
        let parent = BoxStyle {
            flex_wrap: wrap,
            flex_direction: FlexDirection::Column,
            gap: [Px(10.); 2],
            size: [Px(50.), Px(100.)],
            ..container()
        };
        let cards = vec![
            BoxStyle {
                size: [Px(20.), Px(25.)],
                ..item(25.)
            };
            4
        ];
        for slice in [1, u32::MAX] {
            let (tree, root) = flat(parent.clone(), &cards);
            let (laid, _) = run(tree, root, ConstraintSpace::default(), flex_factory, slice);
            let actual = children(&laid);
            assert_eq!(actual.iter().map(|c| c.0.x).collect::<Vec<_>>(), xs.map(px));
            assert_eq!(
                actual.iter().map(|c| c.0.y).collect::<Vec<_>>(),
                [0., 35., 0., 35.].map(px)
            );
        }
    }
}

#[test]
fn changing_wrap_and_resizing_repartition_a_kept_row() {
    for slice in [1, u32::MAX] {
        let (tree, root) = flat(container(), &vec![item(25.); 4]);
        let mut registry = SolverRegistry::new(exact_layout_block::block_factory);
        registry.flex = flex_factory;
        let mut job = LayoutReleases::default().into_job(1, 1, tree, registry);
        for (wrap, width, x, y) in [
            (FlexWrap::Wrap, 75., 50., 0.),
            (FlexWrap::Balance, 75., 0., 10.),
            (FlexWrap::Balance, 100., 50., 0.),
            (FlexWrap::BalanceReverse, 75., 0., 0.),
            (FlexWrap::Wrap, 75., 50., 0.),
        ] {
            let row = BoxStyle {
                flex_wrap: wrap,
                size: [Px(width), LengthValue::Auto],
                ..container()
            };
            assert_eq!(
                job.write(move |tree| tree.set_style(root, row)),
                WriteDisposition::Applied
            );
            job.start(root, ConstraintSpace::default(), Solver::Flex)
                .unwrap();
            let layout = loop {
                match job.step(&mut Budget::new(slice)) {
                    Poll::Done(result) => {
                        break canonicalize_fragment_tree(job.arena(), result.root)
                    }
                    Poll::Yielded => (),
                    other => panic!("unexpected layout {other:?}"),
                }
            };
            assert_eq!(
                children(&layout)[2].0,
                LayoutPoint { x: px(x), y: px(y) },
                "{wrap:?} {width} at {slice}"
            );
        }
    }
}

#[test]
fn only_a_factory_with_the_search_lays_out_balanced_lines() {
    use exact_layout_flex::{
        measured_flex_factory, quirks_flex_factory, register_flex, row_factory,
    };
    let refused = |link: fn(&mut SolverRegistry), wrap| {
        let mut registry = SolverRegistry::new(|_, _| Err(LayoutRefusal::UnlinkedSolver("block")));
        link(&mut registry);
        let parent = BoxStyle {
            flex_wrap: wrap,
            ..container()
        };
        let (tree, root) = flat(parent, &[item(60.), item(60.)]);
        let releases = LayoutReleases::default();
        let mut job = releases.job(1, 1, tree, registry);
        job.start(root, ConstraintSpace::default(), Solver::Flex)
            .unwrap();
        match job.step(&mut Budget::new(u32::MAX)) {
            Poll::Refused(refusal) => Some(refusal),
            _ => None,
        }
    };
    let unlinked: [fn(&mut SolverRegistry); 4] = [
        register_flex,
        |r| r.flex = row_factory,
        |r| r.flex = quirks_flex_factory,
        |r| r.flex = measured_flex_factory,
    ];
    let named = Some(LayoutRefusal::UnlinkedSolver("balanced flex lines"));
    for wrap in [FlexWrap::Balance, FlexWrap::BalanceReverse] {
        for link in unlinked {
            assert_eq!(refused(link, wrap), named);
        }
        assert_eq!(refused(|r| r.flex = flex_factory, wrap), None);
    }
    for link in unlinked {
        assert_eq!(refused(link, FlexWrap::Wrap), None);
    }

    // Without items there are no lines to balance, at any budget.
    let empty = BoxStyle {
        flex_wrap: FlexWrap::Balance,
        size: [Px(20.), Px(10.)],
        ..container()
    };
    for slice in [1, u32::MAX] {
        let (tree, root) = flat(container(), &[empty.clone()]);
        let space = ConstraintSpace::default();
        let (laid, _) = run(tree, root, space, exact_layout_flex::flex_factory, slice);
        let size = LayoutSize {
            width: px(20.),
            height: px(10.),
        };
        assert_eq!(children(&laid)[0].1, size);
    }
}
