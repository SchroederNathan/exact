use super::*;

#[test]
fn a_table_fits_the_offer_between_intrinsic_limits() {
    for width in [
        LengthValue::Auto,
        LengthValue::Keyword(SizeKeyword::FitContent),
    ] {
        for register in [register_grid, register_measured_grid] {
            for budget in [1, u32::MAX] {
                let mut solvers = registry();
                register(&mut solvers);
                solvers.table = solvers.grid;
                let mut style = source(vec![GridTrackSize::Auto], vec![]);
                style.display = Display::Table;
                style.size[0] = width;
                let (mut tree, root, cells) = fixture(style, 1);
                tree.set_text(cells[0], "four six".into());
                let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
                for (offer, expected) in [(24, 40), (60, 60), (120, 80), (24, 40)] {
                    let space = ConstraintSpace {
                        available: [Available::Definite(px(offer)), Available::MaxContent],
                        ..Default::default()
                    };
                    job.start(root, space, Solver::Table).unwrap();
                    let (id, _, spent) = finish(&mut job, budget);
                    assert!(spent <= budget);
                    assert_eq!(job.arena().get(id).size.width, px(expected), "{offer}");
                }
            }
        }
    }
}

#[test]
fn table_columns_can_require_more_than_the_specified_width_and_maximum() {
    for (display, solver, expected) in [
        (Display::Table, Solver::Table, 40),
        (Display::Grid, Solver::Grid, 24),
    ] {
        for budget in [1, u32::MAX] {
            let mut style = source(vec![GridTrackSize::Auto], vec![]);
            style.display = display;
            style.size[0] = LengthValue::Px(32.);
            style.max_size[0] = LengthValue::Px(24.);
            let (mut tree, root, children) = fixture(style, 1);
            tree.set_text(children[0], "four six".into());
            let mut solvers = registry();
            solvers.table = solvers.grid;
            let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
            job.start(root, ConstraintSpace::default(), solver).unwrap();
            let (id, _, _) = finish(&mut job, budget);
            assert_eq!(job.arena().get(id).size.width, px(expected));
            assert_eq!(geometry(&job, id)[0].1.width, px(40));
        }
    }
}

#[test]
fn a_table_can_report_its_content_range_before_or_after_width_constraints() {
    let mut style = source(vec![GridTrackSize::Auto], vec![]);
    style.display = Display::Table;
    style.size[0] = LengthValue::Px(65.);
    style.max_size[0] = LengthValue::Px(50.);
    let (mut tree, root, cells) = fixture(style, 1);
    tree.set_text(cells[0], "four six".into());
    for (ignore_preferred_inline_size, ignore_inline_bounds, expected) in [
        (false, false, [50, 50]),
        (false, true, [65, 65]),
        (true, false, [40, 50]),
        (true, true, [40, 80]),
    ] {
        let intrinsic = QuestionKind::Intrinsic(IntrinsicInput {
            ignore_preferred_inline_size,
            ignore_inline_bounds,
            ..Default::default()
        });
        let FrameAnswer::Intrinsic(sizes) =
            run_frame(&tree, root, intrinsic, &FragmentArena::default())
        else {
            panic!("expected a table width range");
        };
        assert_eq!([sizes.min_content, sizes.max_content], expected.map(px));
    }
}

#[test]
fn a_table_transfers_its_block_minimum_to_both_intrinsic_widths() {
    let mut style = source(vec![GridTrackSize::Auto], vec![]);
    style.display = Display::Table;
    style.aspect_ratio = Some(AspectRatio::new(2., 1.));
    style.min_size[1] = LengthValue::Px(40.);
    for budget in [1, u32::MAX] {
        let (mut tree, root, cells) = fixture(style.clone(), 1);
        tree.set_text(cells[0], "a bc".into());
        let intrinsic = QuestionKind::Intrinsic(IntrinsicInput::default());
        let sizes = run_frame(&tree, root, intrinsic, &FragmentArena::default());
        let FrameAnswer::Intrinsic(sizes) = sizes else {
            panic!("expected a table width range");
        };
        assert_eq!([sizes.min_content, sizes.max_content], [px(80); 2]);
        let mut solvers = registry();
        solvers.table = solvers.grid;
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        for (fixed, expected) in [(None, 80), (Some(50), 50)] {
            let space = ConstraintSpace {
                available: [Available::Definite(px(60)), Available::MaxContent],
                fixed: [fixed.map(|width| (px(width), Definite(true))), None],
                ..Default::default()
            };
            job.start(root, space, Solver::Table).unwrap();
            let (id, _, _) = finish(&mut job, budget);
            let size = job.arena().get(id).size;
            assert_eq!([size.width, size.height], [px(expected), px(40)]);
            assert_eq!(geometry(&job, id)[0].1, size);
        }
    }
}

#[test]
fn a_table_sizes_the_rows_from_its_used_width_and_keeps_their_minimums() {
    let auto = LengthValue::Auto;
    let forty = LengthValue::Px(40.);
    for (height, min, max, content, expected) in [
        (auto, forty, auto, 10, 55),
        (forty, auto, auto, 10, 40),
        (forty, auto, auto, 90, 90),
        (auto, auto, LengthValue::Px(4.), 10, 10),
    ] {
        for budget in [1, u32::MAX] {
            let mut style = source(vec![GridTrackSize::Auto], vec![]);
            style.display = Display::Table;
            style.aspect_ratio = Some(AspectRatio::new(2., 1.));
            style.size = [LengthValue::Px(60.), height];
            style.min_size[1] = min;
            style.max_size[1] = max;
            let (mut tree, root, cells) = fixture(style, 1);
            tree.set_text(cells[0], "abcdefghijk".into());
            tree.set_style(
                cells[0],
                BoxStyle {
                    size: [auto, LengthValue::Px(content as f32)],
                    ..Default::default()
                },
            );
            let mut solvers = registry();
            solvers.table = solvers.grid;
            let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
            job.start(root, ConstraintSpace::default(), Solver::Table)
                .unwrap();
            let (id, _, _) = finish(&mut job, budget);
            let size = job.arena().get(id).size;
            assert_eq!([size.width, size.height], [px(110), px(expected)]);
        }
    }
}

#[test]
fn outer_border_spacing_uses_room_inside_the_table_content_box() {
    for budget in [1, u32::MAX] {
        let mut style = source(vec![GridTrackSize::Auto], vec![]);
        style.display = Display::Table;
        style.box_sizing = BoxSizing::ContentBox;
        style.gap = [LengthValue::Px(1.), LengthValue::Px(3.)];
        style.padding = [LengthValue::Px(4.); 4];
        style.size = [LengthValue::Px(80.), LengthValue::Px(40.)];
        let (tree, root, _) = fixture(style, 1);
        let mut solvers = registry();
        solvers.table = solvers.grid;
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        job.start(root, ConstraintSpace::default(), Solver::Table)
            .unwrap();
        let (id, _, _) = finish(&mut job, budget);
        let table = job.arena().get(id);
        assert_eq!([table.size.width, table.size.height], [px(88), px(48)]);
        assert_eq!(table.padding.top, px(4));
        let (origin, size) = geometry(&job, id)[0];
        assert_eq!(origin, point(5, 7));
        assert_eq!([size.width, size.height], [px(78), px(34)]);
    }
}

#[test]
fn automatic_table_columns_interpolate_then_share_excess_by_max_content() {
    for (width, expected) in [
        (55, [1280, 640, 1920]),
        (85, [2240, 1280, 1920]),
        (101, [2854, 1689, 1921]),
        (130, [3781, 2269, 2270]),
    ] {
        for budget in [1, u32::MAX] {
            let mut style = source(vec![GridTrackSize::Auto; 3], vec![]);
            style.display = Display::Table;
            style.size[0] = LengthValue::Px(width as f32);
            let (mut tree, root, cells) = fixture(style, 3);
            for (cell, text) in cells.into_iter().zip(["XX XX", "X X", "XXX"]) {
                tree.set_text(cell, text.into());
            }
            let mut solvers = registry();
            solvers.table = solvers.grid;
            let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
            job.start(root, ConstraintSpace::default(), Solver::Table)
                .unwrap();
            let (id, _, _) = finish(&mut job, budget);
            let columns: Vec<_> = geometry(&job, id)
                .into_iter()
                .map(|(_, size)| size.width.raw())
                .collect();
            assert_eq!(columns, expected, "table width {width}");
        }
    }
}

#[test]
fn extra_table_height_follows_the_row_minimums() {
    for budget in [1, u32::MAX] {
        let mut style = source(vec![GridTrackSize::Auto], vec![]);
        style.display = Display::Table;
        style.gap = [LengthValue::Px(2.); 2];
        style.size[1] = LengthValue::Px(80.);
        let (mut tree, root, cells) = fixture(style, 2);
        for (cell, height) in cells.into_iter().zip([14., 32.]) {
            tree.set_style(
                cell,
                BoxStyle {
                    min_size: [LengthValue::Auto, LengthValue::Px(height)],
                    ..Default::default()
                },
            );
        }
        let mut solvers = registry();
        solvers.table = solvers.grid;
        let mut job = LayoutReleases::default().into_job(1, 1, tree, solvers);
        job.start(root, ConstraintSpace::default(), Solver::Table)
            .unwrap();
        let (id, _, _) = finish(&mut job, budget);
        let rows = geometry(&job, id);
        assert_eq!(
            [rows[0].1.height.raw(), rows[1].1.height.raw()],
            [1441, 3295]
        );
        assert_eq!(rows[1].0.y, px(4) + rows[0].1.height);
    }
}
