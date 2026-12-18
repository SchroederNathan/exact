use exact_plan::Value;

/// Recheck the mounted branch at action delivery. A queued release can outlive an id or style change.
pub(super) fn height_release_allowed<const DATA: bool, const SELECT: u32>(
    session: &exact_core_plan::Session<DATA, SELECT>,
    handle: exact_core::SlotId,
) -> bool {
    use exact_core::scene_delta::columns::Value;

    let reader = session.reader();
    let Some(row) = reader.get(handle) else {
        return false;
    };
    let columns = row.properties.carried();
    match columns
        .as_ref()
        .and_then(|c| c.get(exact_schema::PropId::HeightDragFor as u16))
    {
        None => true,
        Some(Value::Str(_)) => session.height_owner(handle).is_some(),
        _ => false,
    }
}

fn numbers<const N: usize>(value: &str) -> Option<[f64; N]> {
    if value.len() > 256 {
        return None;
    }
    let mut fields = value.split(',');
    let mut out = [0_f64; N];
    for number in &mut out {
        *number = fields.next()?.parse().ok()?;
        if !number.is_finite() {
            return None;
        }
    }
    fields.next().is_none().then_some(out)
}

fn pixel(value: f64) -> bool {
    (value as f32).is_finite()
}

fn modifiers(flags: f64) -> Option<u8> {
    ((0.0..=15.0).contains(&flags) && flags.fract() == 0.0).then_some(flags as u8)
}

pub(super) fn mouse(value: &str) -> Option<Value> {
    let [x, y, flags, detail] = numbers::<4>(value)?;
    let flags = modifiers(flags)?;
    (pixel(x) && pixel(y) && detail >= 1.0 && detail == detail as u32 as f64)
        .then(|| exact_core_plan::mouse_record(flags, x, y, detail))
}

pub(super) fn parse_core_gesture_commit(
    kind: exact_scene::NativeEvent,
    value: &str,
) -> Option<(exact_plan::EventKind, Vec<Value>)> {
    use exact_plan::EventKind as Event;
    use exact_scene::NativeEvent as Native;
    let empty = |event| value.is_empty().then(|| (event, Vec::new()));
    match kind {
        Native::SwipeRight => empty(Event::Swiperight),
        Native::SwipeLeft => empty(Event::Swipeleft),
        Native::DoubleTap => empty(Event::Dblclick),
        Native::LongPress => empty(Event::Longpress),
        Native::PanCancel => empty(Event::Pancancel),
        #[cfg(exact_host_appkit)]
        Native::PointerDown | Native::PointerMove | Native::PointerUp => {
            let [x, y, client_x, client_y, pressure, buttons, flags] = numbers::<7>(value)?;
            let flags = modifiers(flags)?;
            if ![x, y, client_x, client_y].into_iter().all(pixel)
                || !(0.0..=1.0).contains(&pressure)
                || (buttons != 0.0 && buttons != 1.0)
            {
                return None;
            }
            let (event, button) = match kind {
                Native::PointerDown if buttons == 1.0 => (Event::Pointerdown, 0.0),
                Native::PointerMove => (Event::Pointermove, -1.0),
                Native::PointerUp if buttons == 0.0 => (Event::Pointerup, 0.0),
                _ => return None,
            };
            let modifier = |mask: u8| Value::Bool(flags & mask != 0);
            let record = Value::record(vec![
                Value::Number(x),
                Value::Number(y),
                Value::Number(button),
                Value::Number(buttons),
                Value::Number(pressure),
                Value::str("mouse"),
                Value::Number(1.0),
                Value::Number(client_x),
                Value::Number(client_y),
                modifier(1),
                modifier(2),
                modifier(4),
                modifier(8),
            ]);
            Some((event, vec![record]))
        }
        Native::Pan | Native::PanRelease | Native::DetentRelease | Native::HeightRelease => {
            let [a, b] = numbers::<2>(value)?;
            // Release velocities only need to be finite. Positions also need to fit the host.
            let event = match kind {
                Native::Pan if pixel(a) && pixel(b) => Event::Pan,
                Native::PanRelease => Event::Panrelease,
                Native::DetentRelease if pixel(a) => Event::Detentrelease,
                Native::HeightRelease if (0.0..=f32::MAX as f64).contains(&a) => {
                    Event::Heightrelease
                }
                _ => return None,
            };
            Some((event, vec![Value::Number(a), Value::Number(b)]))
        }
        Native::TransformGeometry => {
            let bounds = numbers::<4>(value)?;
            if !bounds.iter().all(|&n| pixel(n) && n >= 0.0) {
                return None;
            }
            Some((Event::Transformgeometry, bounds.map(Value::Number).into()))
        }
        Native::TransformRelease => {
            let values = numbers::<6>(value)?;
            if !values[..3].iter().copied().all(pixel) || values[2] as f32 <= 0.0 {
                return None;
            }
            Some((Event::Transformrelease, values.map(Value::Number).into()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_scene::NativeEvent;

    #[test]
    fn press_records_require_four_modifier_bits_and_a_positive_click_count() {
        for value in ["", "1,2", "1,2,3", "1,2,3,4,5", "1,2,16,1", "1,2,0,0"] {
            assert!(mouse(value).is_none(), "{value}");
        }
        for invalid in ["-1", "1.5", "NaN", "1e80"] {
            assert!(mouse(&format!("1,2,{invalid},1")).is_none());
            assert!(mouse(&format!("1,2,0,{invalid}")).is_none());
        }
        assert!(mouse("1,NaN,0,1").is_none());
        assert!(mouse("1e80,2,1,1").is_none());
        assert_eq!(
            mouse("-17,2.5,6,2"),
            Some(exact_core_plan::mouse_record(6, -17., 2.5, 2.))
        );
    }

    #[test]
    #[cfg(exact_host_appkit)]
    fn pointer_records_refuse_invalid_edges_and_coordinates() {
        use NativeEvent::{PointerDown, PointerMove, PointerUp};
        for (kind, payload) in [
            (PointerDown, "3,4,5,6,0,0,0"),
            (PointerUp, "3,4,5,6,0,1,0"),
            (PointerMove, "NaN,4,5,6,0,1,0"),
            (PointerMove, "3,4,5,6,1.5,1,0"),
            (PointerMove, "3,4,5,6,0,1,16"),
        ] {
            assert!(parse_core_gesture_commit(kind, payload).is_none());
        }
        assert!(parse_core_gesture_commit(PointerMove, "-120,4,5,6,0.5,1,3").is_some());
    }

    #[test]
    fn gesture_commit_core_parser_validates_domains_and_bounds() {
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::TransformGeometry, "320,480,600,800"),
            Some((
                exact_plan::EventKind::Transformgeometry,
                [320., 480., 600., 800.].map(Value::Number).to_vec()
            ))
        );
        for invalid in ["0,-1,2,3", "1,2,3", "1,2,3,NaN", "1,2,3,4,5"] {
            assert_eq!(
                parse_core_gesture_commit(NativeEvent::TransformGeometry, invalid),
                None
            );
        }
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::SwipeRight, ""),
            Some((exact_plan::EventKind::Swiperight, vec![]))
        );
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::SwipeLeft, "extra"),
            None
        );
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::DetentRelease, "-220,-12.5"),
            Some((
                exact_plan::EventKind::Detentrelease,
                vec![Value::Number(-220.0), Value::Number(-12.5)]
            ))
        );
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::HeightRelease, "-1,0"),
            None
        );
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::TransformRelease, "10,20,1.5,1,2,0.1"),
            Some((
                exact_plan::EventKind::Transformrelease,
                vec![
                    Value::Number(10.0),
                    Value::Number(20.0),
                    Value::Number(1.5),
                    Value::Number(1.0),
                    Value::Number(2.0),
                    Value::Number(0.1),
                ]
            ))
        );
        assert_eq!(
            parse_core_gesture_commit(NativeEvent::TransformRelease, "10,20,0,1,2,0.1"),
            None
        );
    }
}
