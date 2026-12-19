use super::*;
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
