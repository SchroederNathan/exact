use exact_plan::Value;

#[cfg(exact_canvas_pans)]
use super::{CoreEngine, DataPath, Target};

#[cfg(exact_canvas_pans)]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// A release can follow a movement which covered or disabled its own target
    /// before the canvas received the resulting scene.
    pub(crate) fn finishing_pan(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
    ) -> Option<exact_core::SlotId> {
        use exact_scene::NativeEvent as E;
        let (start, slot) = self.receiver.pan?;
        if !matches!(kind, E::PanCancel | E::PanRelease)
            || (start.node, start.generation) != (target.node, target.generation)
            || target.revision < start.revision
        {
            return None;
        }
        self.displayed(target, |scene, t| Self::mounted_item(scene, t).is_some())
            .filter(|id| *id == slot)
    }

    /// Before resolving deferred dialog commands, reject malformed or stale pan input.
    /// Only the original captured lift can become a cancellation when the stack changes.
    #[cfg(exact_dialogs)]
    pub fn pan_before_dialog(
        &self,
        target: Target,
        kind: exact_scene::NativeEvent,
        value: &str,
    ) -> Option<bool> {
        use exact_plan::EventKind;
        use exact_scene::NativeEvent::{Pan, PanRelease};
        let event = super::native_kind(kind)?;
        parse_core_gesture_commit(kind, value)?;
        if kind == PanRelease && self.finishing_pan(target, kind).is_some() {
            return Some(true);
        }
        let session = self.session.as_ref()?;
        let id = self.live_native_slot(target, true)?;
        if !matches!(kind, Pan | PanRelease)
            || self.navigable(target, kind, false) != Some(id)
            || session
                .reader()
                .extended(id)
                .and_then(|ext| ext.interactive)
                == Some(false)
            || (kind == PanRelease && session.handler(id, EventKind::Pan).is_some())
        {
            return None;
        }
        session.handler(id, event).map(|_| false)
    }
}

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
) -> Option<Vec<Value>> {
    use exact_scene::NativeEvent::*;
    let args = match kind {
        SwipeRight | SwipeLeft | DoubleTap | LongPress | PanCancel if value.is_empty() => {
            Vec::new()
        }
        #[cfg(exact_host_appkit)]
        PointerDown | PointerMove | PointerUp => {
            let [x, y, client_x, client_y, pressure, buttons, flags] = numbers::<7>(value)?;
            let flags = modifiers(flags)?;
            if ![x, y, client_x, client_y].into_iter().all(pixel)
                || !(0.0..=1.0).contains(&pressure)
                || (buttons != 0.0 && buttons != 1.0)
            {
                return None;
            }
            let button = match kind {
                PointerDown if buttons == 1.0 => 0.0,
                PointerMove => -1.0,
                PointerUp if buttons == 0.0 => 0.0,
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
            vec![record]
        }
        Pan | PanRelease | DetentRelease | HeightRelease => {
            let [a, b] = numbers::<2>(value)?;
            // Release velocities must be finite. Pan distances must also fit in an f32.
            let valid = match kind {
                Pan => pixel(a) && pixel(b),
                PanRelease => true,
                DetentRelease => pixel(a),
                HeightRelease => (0.0..=f32::MAX as f64).contains(&a),
                _ => unreachable!(),
            };
            if !valid {
                return None;
            }
            vec![Value::Number(a), Value::Number(b)]
        }
        TransformGeometry => {
            let bounds = numbers::<4>(value)?;
            if !bounds.iter().all(|&n| pixel(n) && n >= 0.0) {
                return None;
            }
            bounds.map(Value::Number).into()
        }
        TransformRelease => {
            let values = numbers::<6>(value)?;
            if !values[..3].iter().copied().all(pixel) || values[2] as f32 <= 0.0 {
                return None;
            }
            values.map(Value::Number).into()
        }
        _ => return None,
    };
    Some(args)
}

#[cfg(test)]
#[path = "gesture_commit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/gestures/payloads.rs"]
mod pan_tests;
