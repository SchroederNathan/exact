use super::*;
use exact_core::{
    style_ir::{StyleOperand, StylePropId as Prop, StyleSite},
    CoreSession,
};
use MathOp::*;

fn used(ops: &[MathOp], input_px: f64, signed: bool, inset: f32) -> i32 {
    at_width(ops, input_px, signed, inset, 390)
}

fn at_width(ops: &[MathOp], input_px: f64, signed: bool, inset: f32, width: i32) -> i32 {
    let document = LayoutEnv {
        safe_area: [0., 0., 0., inset],
        ..LayoutEnv::default()
    };
    let env = MathEnv {
        input_px,
        ..MathEnv::from(&document)
    };
    let mut table = CalcTable::default();
    let root = u16::try_from(ops.len() - 1).unwrap();
    let value = eval_ops(ops, root, env, signed, &mut |v| table.insert_value(v)).unwrap();
    let basis = LayoutUnit::from_raw(width * 64);
    assert_eq!(resolve_length(value, None, &table), Ok(None));
    let result = resolve_length(value, Some(basis), &table).unwrap().unwrap();
    if let LengthValue::Calc(id) = value {
        assert_eq!(table.resolve(id, basis, Rounding::Trunc), Ok(result));
        if !signed {
            assert!(table.upper_bound(id, f64::from(width)) >= 0.);
        }
    }
    result.raw()
}

#[test]
fn exact_percentages_keep_the_last_layout_unit_when_a_gap_changes() {
    for percent in [PercentF64(29.), Percent(29.)] {
        let ops = [InputPx, percent, Negate(0), Sum(1, 2)];
        for signed in [true, false] {
            for gap in [16, 3] {
                assert_eq!(
                    at_width(&ops, f64::from(gap), signed, 0., 100),
                    (29 - gap) * 64,
                );
            }
        }
    }
    assert_eq!(at_width(&[Calc(29., -16.)], 0., false, 0., 100), 13 * 64);
    let fine = [PercentF64(28.999), InputPx, Sum(0, 2)];
    assert_eq!(at_width(&fine, -16., false, 0., 100), 13 * 64 - 1);
}

#[test]
fn only_authored_comparisons_round_the_percentage_terms() {
    let mut ops = vec![PercentF64(65.), InputPx, Sum(0, 2)];
    for (gap, px) in [(16., 269.5), (3., 256.5)] {
        for signed in [true, false] {
            assert_eq!(used(&ops, gap, signed, 0.), (px * 64.) as i32);
        }
    }
    assert_eq!(used(&ops, -254., false, 0.), 0);
    assert_eq!(used(&ops, -254., true, 0.), -32);
    ops.extend([Px(0.), Max(2, 2)]);
    assert_eq!(used(&ops, 16., false, 0.), 269 * 64 + 31);
}

#[test]
fn indeterminate_pixel_totals_propagate_through_a_percentage_and_comparison() {
    // The dynamic parser can compact the percentage and pixel subtotal.
    assert_eq!(used(&[Calc(10., f32::NAN)], 12., false, 0.), 0);
    assert_eq!(
        used(&[Calc(10., f32::NAN), Px(17.), Max(0, 2)], 12., true, 0.),
        0
    );
    for pixels in [PixelSum(0, 3), Px(f64::NAN)] {
        let mut ops = vec![
            InputPx,
            Px(f64::INFINITY),
            Px(f64::NEG_INFINITY),
            PercentF64(10.),
            pixels,
            Sum(3, 2),
        ];
        for signed in [false, true] {
            assert_eq!(used(&ops, 12., signed, 0.), 0);
        }
        ops.extend([Px(17.), Max(5, 2)]);
        assert_eq!(used(&ops, 12., false, 0.), 0);
    }
}

#[test]
fn a_full_sum_still_has_room_for_the_property_bound() {
    let mut ops = vec![PercentF64(10.), InputPx];
    ops.extend([EnvInset(3); 30]);
    ops.push(Sum(0, 32));
    assert_eq!(used(&ops, 16., false, 0.), 55 * 64);
    assert_eq!(used(&ops, 3., false, 1.), 72 * 64);
}

#[test]
fn subtraction_uses_one_operation_per_signed_term() {
    let mut ops = vec![EnvInset(3); 30];
    ops.extend([PercentF64(10.), InputPx]);
    ops.extend((0..30).map(Negate));
    ops.push(Sum(30, 32));
    assert_eq!(used(&ops, 16., false, 0.), 55 * 64);
    assert_eq!(used(&ops, 3., false, 1.), 12 * 64);
    assert_eq!(used(&ops, 3., false, 2.), 0);
    assert_eq!(used(&ops, 3., true, 2.), -18 * 64);
}

#[test]
fn box_spacing_follows_the_used_percentage_and_its_lower_bound() {
    let mut driver = inspectable_driver();
    let document = LayoutEnv::default();
    let mut ops = vec![PercentF64(65.), InputPx];
    ops.extend([EnvInset(3); 30]);
    ops.push(Sum(0, 32));
    for gap in [-260., 16.] {
        driver.begin();
        for signed in [false, true] {
            let env = MathEnv {
                input_px: gap,
                ..MathEnv::from(&document)
            };
            let raw = eval_ops(&ops, 32, env, signed, &mut |v| {
                driver.job.intern_box_calc(v)
            })
            .unwrap();
            let shifted = driver.add_px(raw, 12.);
            let spaced = driver.add_px(shifted, 2.);
            let table = driver.job.tree().calc_table();
            assert_eq!(resolve_length(shifted, None, table), Ok(None));
            for (width, fraction) in [(390, 253.5), (420, 273.)] {
                let basis = Some(LayoutUnit::from_raw(width * 64));
                let value = fraction + gap;
                let original = if signed { value } else { value.max(0.) };
                let expected = LayoutUnit::from_raw(((original + 12.) * 64.) as i32);
                assert_eq!(resolve_length(shifted, basis, table), Ok(Some(expected)));
                assert_eq!(
                    resolve_length(spaced, basis, table),
                    Ok(Some(expected + LayoutUnit::from_raw(2 * 64)))
                );
                assert_eq!(
                    resolve_length(raw, basis, table).unwrap().unwrap().raw(),
                    (original * 64.) as i32
                );
            }
        }
        while !driver.commit() {}
    }
}

fn calculation_entries(driver: &CoreLayoutDriver) -> usize {
    driver
        .state_text()
        .lines()
        .find(|line| line.starts_with("calculations "))
        .unwrap()
        .matches("CalcExpression")
        .count()
}

#[test]
fn a_caption_releases_previous_width_and_margin_adjustments() {
    let mut driver = inspectable_driver();
    let table = SlotId::initial(1);
    let mut style = ComputedStyle::default();
    style.width = StyleValue::Length(320 * 64);
    style.height = StyleValue::Length(120 * 64);
    let space = Constraints::new(390 * 64, 844 * 64);
    let mut caption = ComputedStyle::default();
    caption.margin[3] = StyleValue::Percent(1000);
    driver.begin();
    while !driver
        .mount(table, None, LayoutKind::Table, &style, "", Some(space))
        .unwrap()
    {}
    while !driver
        .mount(
            SlotId::initial(2),
            Some(table),
            LayoutKind::TableCaption,
            &caption,
            "",
            None,
        )
        .unwrap()
    {}
    driver
        .flush_sync(&TextSource::default(), &mut |_| Ok(()))
        .unwrap();
    while !driver.commit() {}
    let mut warm = 0;
    for turn in 1..=32 {
        driver.begin();
        style.padding[3] = StyleValue::Length(turn * 64);
        driver.set_style(table, &style).unwrap();
        driver
            .flush_sync(&TextSource::default(), &mut |_| Ok(()))
            .unwrap();
        while !driver.commit() {}
        if turn == 2 {
            warm = calculation_entries(&driver);
        }
    }
    assert!(warm > 0);
    assert_eq!(calculation_entries(&driver), warm);
}

#[test]
fn changing_one_live_percentage_keeps_shared_lengths_and_reuses_storage() {
    use exact_core::style_ir::CalcExpr;

    let mut driver = inspectable_driver();
    driver.math = Some(Box::new(BoxMath {
        resolve: |_, env, signed, intern| {
            eval_ops(
                &[InputPx, PercentF64(10.), Sum(0, 2)],
                2,
                env,
                signed,
                intern,
            )
        },
        root: BodyFont::default(),
        before: None,
        nodes: BTreeSet::new(),
    }));
    let first = SlotId::initial(1);
    let second = SlotId::initial(2);
    let mut style = ComputedStyle::default();
    style.width = StyleValue::Calc(CalcExpr {
        length: 256,
        basis_points: 5000,
    });
    style.height = StyleValue::Length(120 * 64);
    let live = |units| StyleValue::MathPx(1, (f64::from(units) / 64.).to_le_bytes());
    style.padding[0] = live(0);
    let space = Constraints::new(390 * 64, 844 * 64);
    let flush = |driver: &mut CoreLayoutDriver| {
        driver
            .flush_sync(&TextSource::default(), &mut |_| Ok(()))
            .unwrap();
    };
    driver.begin();
    for slot in [first, second] {
        while !driver
            .mount(slot, None, LayoutKind::Scroll, &style, "", Some(space))
            .unwrap()
        {}
    }
    flush(&mut driver);
    while !driver.commit() {}
    let shared = calculation_entries(&driver);
    assert!(shared > 0);
    let mut warm = 0;
    for turn in 1..=1000 {
        driver.begin();
        style.padding[0] = live(turn);
        driver.set_style(first, &style).unwrap();
        flush(&mut driver);
        while !driver.commit() {}
        for (slot, delta) in [(first, turn), (second, 0)] {
            assert_eq!(driver.settled_padding(slot).unwrap().0[0], 39 * 64 + delta);
        }
        if turn == 2 {
            warm = calculation_entries(&driver);
        }
    }
    assert_eq!(calculation_entries(&driver), warm);
    let before = driver.state_text();
    driver.begin();
    style.padding[0] = live(-500);
    driver.set_style(first, &style).unwrap();
    while !driver.unmount(second).unwrap() {}
    flush(&mut driver);
    while driver.rollback().is_none() {}
    assert_eq!(driver.state_text(), before);

    for length in [1, 2, 3, 1] {
        driver.begin();
        style.padding[0] = StyleValue::Calc(CalcExpr {
            length,
            basis_points: 1000,
        });
        driver.set_style(first, &style).unwrap();
        flush(&mut driver);
        while !driver.commit() {}
        assert_eq!(
            driver.settled_padding(first).unwrap().0[0],
            39 * 64 + length
        );
        assert_eq!(driver.settled_padding(second).unwrap().0[0], 39 * 64);
    }
}

fn table_driver() -> CoreLayoutDriver {
    const LENGTHS: MathTable = MathTable {
        ops: &[
            InputPx,
            LocalInset(3),
            Container(ViewportAxis::Width, 10.),
            PercentF64(10.),
            InputPx,
            Sum(3, 2),
            Px(9.),
            Max(5, 2),
        ],
        roots: &[0, 1, 2, 5, 7],
    };
    let mut driver = inspectable_driver();
    driver.math = Some(Box::new(BoxMath {
        resolve: |id, env, signed, intern| eval_table(&LENGTHS, id, env, signed, intern),
        root: BodyFont::default(),
        before: None,
        nodes: BTreeSet::new(),
    }));
    driver
}

fn table_frames(driver: &mut CoreLayoutDriver, frames: &mut [Rect]) -> DriverStats {
    driver
        .flush_sync(&TextSource::default(), &mut |delta| {
            assert!(delta.participates);
            frames[delta.id.slot as usize] = delta.rect;
            Ok(())
        })
        .unwrap()
}

fn live(id: u16, px: i32) -> StyleValue {
    StyleValue::MathPx(id, f64::from(px).to_le_bytes())
}

#[test]
fn a_height_change_keeps_table_tracks_and_placed_cells() {
    let mut reference = None;
    let mut work = None;
    for padding in [
        StyleValue::Length(16 * 64),
        live(1, 16),
        StyleValue::Math(2),
        StyleValue::Math(3),
    ] {
        let mut driver = table_driver();
        let [table, row, first, second] = [1, 2, 3, 4].map(SlotId::initial);
        let mut style = ComputedStyle::default();
        style.width = StyleValue::Length(320 * 64);
        style.height = StyleValue::Length(120 * 64);
        style.padding[3] = padding;
        let mut cell = ComputedStyle::default();
        cell.height = if padding == StyleValue::Length(16 * 64) {
            StyleValue::Length(20 * 64)
        } else {
            live(1, 20)
        };
        let mut frames = [Rect::default(); 5];
        driver.begin();
        driver
            .set_env(&LayoutEnv {
                safe_area: [0., 0., 0., 16.],
                ..Default::default()
            })
            .unwrap();
        let space = Constraints::new(390 * 64, 844 * 64);
        for (id, parent, kind, s) in [
            (table, None, LayoutKind::Table, &style),
            (
                row,
                Some(table),
                LayoutKind::TableRow,
                &ComputedStyle::default(),
            ),
            (first, Some(row), LayoutKind::TableCell, &cell),
            (second, Some(row), LayoutKind::TableCell, &cell),
        ] {
            while !driver
                .mount(id, parent, kind, s, "", parent.is_none().then_some(space))
                .unwrap()
            {}
        }
        driver.set_owner(table, None, Some((160 * 64, None)));
        table_frames(&mut driver, &mut frames);
        while !driver.commit() {}
        assert_eq!(frames[2].x, 18 * 64, "{padding:?}");
        assert!(frames[4].x > frames[3].x);
        let expected = reference.get_or_insert(frames);
        assert_eq!(&frames, expected);
        driver.begin();
        driver
            .constrain_root(table, Constraints::new(390 * 64, 800 * 64))
            .unwrap();
        let stats = table_frames(&mut driver, &mut frames);
        while !driver.commit() {}
        let (job, key) = driver.solver_box(table).unwrap();
        assert_eq!(job.tree().style(key).display, Display::Table, "{padding:?}");
        assert_eq!(job.tree().style(key).grid.columns.len(), 2);
        assert_eq!(&frames, expected);
        assert_eq!(driver.settled_padding(table).unwrap().0[3], 16 * 64);
        assert_eq!(stats.solver_work, *work.get_or_insert(stats.solver_work));

        let before = driver.state_text();
        driver.begin();
        driver.set_covered(table, true).unwrap();
        assert_eq!(driver.job.tree().style(key).display, Display::None);
        driver.set_covered(table, false).unwrap();
        assert_eq!(driver.job.tree().style(key).display, Display::Table);
        if padding == StyleValue::Math(3) {
            driver.set_owner(table, None, Some((240 * 64, None)));
            table_frames(&mut driver, &mut frames);
            assert_eq!(frames[2].x, 26 * 64);
        }
        while driver.rollback().is_none() {}
        assert_eq!(driver.state_text(), before);
    }
}

#[test]
fn captions_extend_over_the_used_table_padding() {
    use exact_core::style_ir::CalcExpr;
    let table = SlotId::initial(1);
    let caption = SlotId::initial(2);
    let cases: [(fn(i32) -> StyleValue, i32); 7] = [
        (|px| StyleValue::Length(px * 64), 0),
        (|px| StyleValue::Points((px as f32).to_bits()), 0),
        (|px| live(1, px), 0),
        (
            |px| {
                StyleValue::Calc(CalcExpr {
                    length: px * 64,
                    basis_points: 0,
                })
            },
            0,
        ),
        (
            |px| {
                StyleValue::Calc(CalcExpr {
                    length: px * 64,
                    basis_points: 1000,
                })
            },
            10,
        ),
        (|px| live(4, px), 10),
        (|px| live(5, px), 10),
    ];
    for (padding, percent) in cases {
        let mut driver = table_driver();
        let mut style = ComputedStyle::default();
        style.width = StyleValue::Length(320 * 64);
        style.height = StyleValue::Length(120 * 64);
        let mut child = ComputedStyle::default();
        child.height = StyleValue::Length(20 * 64);
        let mut frames = [Rect::default(); 3];
        for (gap, width, height, roll_back) in [
            (16, 390, 844, false),
            (16, 390, 800, false),
            (3, 390, 800, false),
            (3, 420, 800, false),
            (12, 470, 760, true),
            (3, 420, 800, false),
        ] {
            let pad = padding(gap);
            let space = Constraints::new(width * 64, height * 64);
            let before = roll_back.then(|| driver.state_text());
            let previous = style.padding;
            style.padding = [pad, pad, StyleValue::Length(0), pad];
            driver.begin();
            if driver.solver_box(table).is_none() {
                while !driver
                    .mount(table, None, LayoutKind::Table, &style, "", Some(space))
                    .unwrap()
                {}
                while !driver
                    .mount(
                        caption,
                        Some(table),
                        LayoutKind::TableCaption,
                        &child,
                        "",
                        None,
                    )
                    .unwrap()
                {}
            } else {
                if style.padding != previous {
                    driver.set_style(table, &style).unwrap();
                }
                driver.constrain_root(table, space).unwrap();
            }
            table_frames(&mut driver, &mut frames);
            let padding = gap + width * percent / 100;
            assert_eq!(
                driver.settled_padding(table).unwrap().0[3],
                padding * 64,
                "{pad:?}"
            );
            let (job, key) = driver.solver_box(caption).unwrap();
            assert_eq!(
                job.tree().style(key).margin[3],
                LengthValue::Px(-(padding as f32)),
                "{pad:?}"
            );
            assert_eq!(
                frames[2],
                Rect {
                    x: 0,
                    y: 0,
                    width: 320 * 64,
                    height: 20 * 64
                },
                "{pad:?}"
            );
            if let Some(before) = before {
                while driver.rollback().is_none() {}
                assert_eq!(driver.state_text(), before);
                style.padding = previous;
            } else {
                while !driver.commit() {}
            }
        }
    }
}

fn set(v: StyleValue) -> Option<StyleOperand> {
    Some(StyleOperand::Value(v))
}

fn px(n: i32) -> StyleValue {
    StyleValue::Length(n * 64)
}

fn mounted_caption(margin: StyleValue) -> (CoreSession, [SlotId; 3]) {
    let mut session = CoreSession::new(1);
    session.set_layout_driver(Some(Box::new(table_driver())));
    let (root, table, caption) = session
        .turn(|turn| {
            let root = turn.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(390 * 64, 844 * 64),
                StyleSite::default(),
            )?;
            let mut child = |parent, kind| {
                turn.layout_node(
                    "",
                    Some(parent),
                    kind,
                    Constraints::default(),
                    StyleSite::default(),
                )
            };
            let table = child(root, LayoutKind::Table)?;
            let caption = child(table, LayoutKind::TableCaption)?;
            turn.set_style_value(root, Prop::WIDTH, set(px(350)))?;
            turn.set_style_value(table, Prop::WIDTH, set(px(320)))?;
            turn.set_style_value(table, Prop::PAD_RIGHT, set(px(5)))?;
            turn.set_style_value(table, Prop::PAD_LEFT, set(live(4, 16)))?;
            turn.set_style_value(caption, Prop::HEIGHT, set(px(20)))?;
            turn.set_style_value(caption, Prop::MARGIN_LEFT, set(margin))?;
            Ok((root, table, caption))
        })
        .unwrap();

    (session, [root, table, caption])
}

#[test]
fn a_cyclic_caption_margin_does_not_grow_an_auto_table() {
    for basis_points in [5000, -5000, 10000] {
        let (mut session, [_, table, caption]) = mounted_caption(StyleValue::Percent(basis_points));
        for (gap, auto) in [(16, true), (3, true), (16, false), (3, false)] {
            session
                .turn(|turn| {
                    let size = if auto { StyleValue::Auto } else { px(80) };
                    turn.set_style_value(table, Prop::WIDTH, set(size))?;
                    turn.set_style_value(table, Prop::PAD_LEFT, set(live(1, gap)))?;
                    turn.set_style_value(caption, Prop::WIDTH, set(px(125)))
                })
                .unwrap();
            let rect = |slot| session.reader().get(slot).unwrap().layout.unwrap().rect;
            // The column minimum can exceed the specified width.
            // A caption alone has no columns and therefore no outer cell spacing.
            let width = (125 + gap) * 64;
            assert_eq!(rect(table).width, width);
            assert_eq!(rect(caption).width, 125 * 64);
            assert_eq!(rect(caption).x, width * basis_points / 10000);
        }
    }
}

#[test]
fn authored_caption_margins_use_the_wrapper_width() {
    for margin in [StyleValue::Percent(1000), StyleValue::Math(5)] {
        let (mut session, [root, table, caption]) = mounted_caption(margin);
        let mut warm = 0;
        for i in 0..=32 {
            let gap = 3 + i;
            let parent_width = if i % 2 == 0 { 350 } else { 390 };
            let width = match i {
                2 => 80,
                _ if i % 3 == 1 => 300,
                _ => 320,
            };
            session
                .turn(|turn| {
                    turn.set_style_value(root, Prop::WIDTH, set(px(parent_width)))?;
                    turn.set_style_value(table, Prop::WIDTH, set(px(width)))?;
                    turn.set_style_value(table, Prop::PAD_LEFT, set(live(4, gap)))
                })
                .unwrap();
            let rect = session.reader().get(caption).unwrap().layout.unwrap().rect;
            let start = if margin == StyleValue::Math(5) {
                (width / 10).max(9)
            } else {
                width / 10
            };
            assert_eq!(
                (rect.x, rect.width),
                (start * 64, (width - start) * 64),
                "{margin:?}, {gap}"
            );
            let any = session.layout_driver().unwrap() as &dyn core::any::Any;
            let driver = any.downcast_ref::<CoreLayoutDriver>().unwrap();
            if i == 2 {
                warm = calculation_entries(driver);
                assert!(warm > 0);
            } else if i > 2 {
                assert_eq!(calculation_entries(driver), warm);
            }
        }
    }
}

#[test]
fn changing_only_a_caption_margin_finds_its_grid_width() {
    let (mut session, [_, _, caption]) = mounted_caption(px(0));
    session
        .turn(|turn| turn.set_style_value(caption, Prop::WIDTH, set(px(20))))
        .unwrap();
    for value in [StyleValue::Percent(5000), px(0), StyleValue::Math(5)] {
        session
            .turn(|turn| turn.set_style_value(caption, Prop::MARGIN_LEFT, set(value)))
            .unwrap();
        let rect = session.reader().get(caption).unwrap().layout.unwrap().rect;
        let x = match value {
            StyleValue::Percent(_) => 160,
            StyleValue::Math(_) => 32,
            _ => 0,
        };
        assert_eq!((rect.x, rect.width), (x * 64, 20 * 64));
    }
}

fn fixed_caption(margin: StyleValue, cell_width: i32) -> (CoreSession, SlotId, SlotId) {
    let mut session = CoreSession::new(1);
    session.set_layout_driver(Some(Box::new(table_driver())));
    let (caption, cell) = session
        .turn(|turn| {
            let table = turn.layout_node(
                "",
                None,
                LayoutKind::Table,
                Constraints::new(390 * 64, 844 * 64),
                StyleSite::default(),
            )?;
            let mut child = |parent, kind| {
                turn.layout_node(
                    "",
                    Some(parent),
                    kind,
                    Constraints::default(),
                    StyleSite::default(),
                )
            };
            let caption = child(table, LayoutKind::TableCaption)?;
            let row = child(table, LayoutKind::TableRow)?;
            let cell = child(row, LayoutKind::TableCell)?;
            turn.set_style_value(table, Prop::WIDTH, set(px(80)))?;
            turn.set_style_value(cell, Prop::WIDTH, set(px(cell_width)))?;
            turn.set_style_value(caption, Prop::HEIGHT, set(px(20)))?;
            turn.set_style_value(caption, Prop::WIDTH, set(px(20)))?;
            turn.set_style_value(caption, Prop::MARGIN_LEFT, set(margin))?;
            Ok((caption, cell))
        })
        .unwrap();
    (session, caption, cell)
}

#[test]
fn a_cell_resize_inside_spacing_updates_the_caption_percentage() {
    let at = |s: &CoreSession, id| s.reader().get(id).unwrap().layout.unwrap().rect;
    let margin = StyleValue::Percent(5000);
    let (mut session, caption, cell) = fixed_caption(margin, 76);
    for width in [78, 76] {
        let (fresh, target, _) = fixed_caption(margin, width);
        session
            .turn(|turn| turn.set_style_value(cell, Prop::WIDTH, set(px(width))))
            .unwrap();
        assert_eq!(
            at(&session, caption),
            at(&fresh, target),
            "cell width {width}"
        );
    }
}

#[test]
fn fixed_caption_acquiring_a_percentage_uses_the_overflowing_tracks() {
    let rect = |s: &CoreSession, id| s.reader().get(id).unwrap().layout.unwrap().rect;
    let (mut session, id, _) = fixed_caption(px(0), 150);
    for margin in [StyleValue::Percent(5000), px(0), StyleValue::Math(5)] {
        let (fresh, target, _) = fixed_caption(margin, 150);
        if margin == StyleValue::Percent(5000) {
            assert_eq!(rect(&fresh, target).x, 77 * 64);
        }
        session
            .turn(|turn| turn.set_style_value(id, Prop::MARGIN_LEFT, set(margin)))
            .unwrap();
        assert_eq!(rect(&session, id), rect(&fresh, target));
    }
}

#[test]
fn rollback_yields_between_batches_of_math_readers_and_inline_lines() {
    let shaper = Rc::new(RefCell::new(DeterministicShaper::default()));
    let driver = with_math(driver_all_with_inline(shaper), |_, env, _, _| {
        Some(LengthValue::Px(env.viewport[0]))
    })
    .unwrap();
    let mut driver = (driver as Box<dyn core::any::Any>)
        .downcast::<CoreLayoutDriver>()
        .unwrap();
    let root = SlotId::initial(0);
    let mut style = ComputedStyle::default();
    let space = Constraints::new(300 * 64, 3000 * 64);
    driver.begin();
    driver
        .mount(root, None, LayoutKind::Container, &style, "", Some(space))
        .unwrap();
    style.width = StyleValue::Math(1);
    for i in 1..=96 {
        assert!(driver
            .mount(
                SlotId::initial(i),
                Some(root),
                LayoutKind::Text,
                &style,
                "text",
                None
            )
            .unwrap());
    }
    driver
        .flush_sync(&TextSource::default(), &mut |_| Ok(()))
        .unwrap();
    let records = |d: &CoreLayoutDriver| {
        d.math.as_ref().unwrap().nodes.len() + d.inline.as_ref().unwrap().lines.len()
    };
    let mut remaining = records(&driver);
    assert_eq!(remaining, 192);
    loop {
        let done = driver.rollback_step(&mut Budget::new(1)).is_some();
        let next = records(&driver);
        assert!(
            remaining - next <= 32,
            "restored {} records in one step",
            remaining - next
        );
        remaining = next;
        if done {
            break;
        }
    }
    assert_eq!(remaining, 0);
}

#[test]
fn scalar_eligibility_agrees_with_the_calculation_tree() {
    use MathOp::*;
    let doc = LayoutEnv::default();
    let env = MathEnv::from(&doc);
    let check = |ops: &[MathOp]| {
        let root = (ops.len() - 1) as u16;
        let calc = eval_calc(ops, root, &env);
        assert_eq!(
            scalar_check(ops, root).is_some(),
            calc.as_ref().is_some_and(|c| !c.reads_basis()),
            "{ops:?}"
        );
    };
    for len in [0, 1, 31, 32, 33, 62, 63, 64] {
        for op in [Sum(0, len), Product(0, len), Min(0, len), Max(0, len)] {
            let mut ops = vec![Px(1.); usize::from(len)];
            ops.push(op);
            check(&ops);
        }
    }
    // A 32-term subtraction fits the node bound. The same negated children in
    // a product or comparison each still need a multiplication by -1.
    for op in [Sum(31, 32), Product(31, 32), Max(31, 32)] {
        let mut ops = vec![Px(1.); 32];
        ops.extend((0..31).map(Negate));
        ops.push(op);
        check(&ops);
    }
    for leaf in [Number(2.), Px(2.), Percent(10.)] {
        for op in [
            Sum(0, 2),
            Product(0, 2),
            Max(0, 2),
            Clamp(0, 1, 0),
            Clamp(u16::MAX, 0, 1),
        ] {
            check(&[Px(1.), leaf, op]);
        }
    }
    check(&[
        Px(1.),
        Px(2.),
        Invert(0),
        Product(1, 2),
        Number(1.),
        Sum(3, 2),
    ]);
}

#[test]
fn reusing_fixed_padding_drops_the_scroll_ports_safe_area_credit() {
    let mut driver = with_math(driver_all_without_inline(), |_, env, signed, intern| {
        eval_ops(&[MathOp::EnvInset(0)], 0, env, signed, intern)
    })
    .unwrap();
    let slot = SlotId::initial;
    let port = slot(1);
    let mut fixed = ComputedStyle::default();
    fixed.padding[0] = StyleValue::Length(640);
    let mut inset = fixed.clone();
    inset.padding[0] = StyleValue::Math(1);
    let space = Constraints::new(6400, 6400);
    let source = TextSource::default();
    driver.begin();
    driver.set_insets([640, 0, 0, 0]).unwrap();
    driver
        .mount(port, None, LayoutKind::Scroll, &inset, "", Some(space))
        .unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    while !driver.commit() {}
    let before = driver.scroll_padding(port);
    assert_eq!(before.1[0], Some(640));

    driver.begin();
    driver
        .mount(slot(2), None, LayoutKind::Scroll, &fixed, "", Some(space))
        .unwrap();
    for i in 3..=20 {
        let mut row = ComputedStyle::default();
        row.height = StyleValue::Length(i as i32 * 64);
        driver
            .mount(
                slot(i),
                Some(slot(2)),
                LayoutKind::Container,
                &row,
                "",
                None,
            )
            .unwrap();
    }
    driver.set_style(port, &fixed).unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    assert_eq!(driver.scroll_padding(port), (before.0, [None; 4]));
    while driver.rollback().is_none() {}
    assert_eq!(driver.scroll_padding(port), before);

    driver.begin();
    driver.set_insets([320, 0, 0, 0]).unwrap();
    driver.flush_sync(&source, &mut |_| Ok(())).unwrap();
    assert_eq!(driver.scroll_padding(port).1[0], Some(320));
    while !driver.commit() {}
}

#[test]
fn undefined_clamp_tracks_the_same_sources_as_the_calculation_tree() {
    use MathOp::*;
    let ops = [EnvInset(0), Px(1.), Segment(0, 1, 0), Clamp(0, 1, 2)];
    let doc = LayoutEnv::default();
    let reads = Cell::new(InsetReads::default());
    let env = MathEnv {
        read: Some(&reads),
        ..MathEnv::from(&doc)
    };
    assert!(eval_calc(&ops, 3, &env).is_none());
    let expected = reads.take().window;
    assert_eq!(expected, 1);
    assert!(eval_ops(&ops, 3, env, false, &mut |_| unreachable!()).is_none());
    assert_eq!(reads.get().window, expected);
}
