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
