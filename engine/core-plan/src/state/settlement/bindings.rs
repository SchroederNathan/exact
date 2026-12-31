//! Evaluate one mounted binding, publish its style, and report what it or its region refuses.
use super::*;

pub(in crate::state) fn mode_pin(field: Field) -> bool {
    matches!(
        field,
        Field::Style(exact_core::style_ir::StylePropId::MODE, _)
    )
}

impl StyleTarget {
    pub(in crate::state) fn publish(
        &self,
        plan: &Plan,
        paint: Option<&crate::paint::PaintRows>,
        turn: &mut Turn<'_>,
        value: Option<&Value>,
        journal: &mut Vec<String>,
        refused: &crate::field::RefusedStyle,
    ) -> Result<(), CoreFault> {
        let Self(site, field, forms, view, binding) = self;
        // A refused pin inherits the enclosing mode, even when every
        // authored alternative pins an axis.
        if value.is_none() && mode_pin(*field) {
            return turn.set_style_value(*site, exact_core::style_ir::StylePropId::MODE, None);
        }
        let value = value.ok_or(CoreFault::TypeMismatch)?;
        let result = forms.publish(
            value,
            crate::StyleWrite {
                plan,
                paint,
                turn,
                site: *site,
                field: *field,
                journal,
                view: *view,
            },
        );
        if result == Err(CoreFault::MalformedStyle) || crate::field::unreadable(*field, result) {
            refused.set(Some(*binding));
        }
        let source = || Some((*binding, *view));
        refused.leave_unset(plan, paint, turn, (*site, *field), source, result)
    }
}

impl MountedRegion {
    pub(in crate::state) fn reads_any(&self, changed: &BTreeSet<usize>) -> bool {
        (self.rows.as_ref()).is_some_and(|(k, rows)| (k.fns.reads_any)(rows.as_ref(), changed))
            || self.has_sites() && self.reads.reads_any(changed)
    }

    /// Whether the region renders through its root's sites, whose reads it holds: all of
    /// it, or the content around the lists it keeps.
    pub(in crate::state) fn has_sites(&self) -> bool {
        self.rows.as_ref().is_none_or(|(k, _)| k.fns.around)
    }
}

impl State {
    pub(in crate::state) fn eval_binding<const DATA: bool>(
        &self,
        plan: &Plan,
        index: usize,
        target: &Destination,
        scope: &mut Image<'_, DATA>,
        scratch: &mut exact_core_eval::Scratch,
    ) -> Result<(Value, usize), Trap> {
        let run = self.run.ok_or(Trap::Malformed { pc: 0 })?;
        let standard = core::ptr::fn_addr_eq(run, exact_core_eval::run as crate::RunLink);
        let steps = if let Some(patched) = self.patched_bodies.get(&index) {
            patched.clone()
        } else {
            let code = match target {
                Destination::Derive(_, _, id) => plan.derive(*id).body,
                Destination::Property(_, _, id) => plan.binding(*id).expr,
                Destination::Style(style) => plan.binding(style.4).expr,
                Destination::Resource(_) => return Err(Trap::Malformed { pc: 0 }),
            };
            const RET: u8 = Opcode::Return as u8;
            if standard && code.len == 6 {
                if let [op, a, b, c, d, RET] = *plan.code_at(code) {
                    let id = u32::from_le_bytes([a, b, c, d]);
                    if op == Opcode::LoadDerive as u8
                        && (id as usize) < plan.derives.len()
                        && plan.unsettled_body(id).is_none()
                    {
                        return Ok((scope.derive(id, 0)?, 5));
                    }
                    if op == Opcode::LoadSlot as u8 && (id as usize) < plan.slots.len() {
                        return Ok((scope.slot(SlotsId(id), 0)?, 5));
                    }
                }
            }
            self.bodies
                .resolve(plan, code)
                .map_err(|_| Trap::Malformed { pc: 0 })?
        };
        let value = if standard {
            scratch.run(&steps, plan, scope)
        } else {
            run(&steps, plan, scope)
        }?;
        Ok((value, steps.last().map_or(0, |s| s.pc)))
    }
}

pub(super) fn check_derive(
    plan: &Plan,
    ty: exact_plan::TypesId,
    id: DerivesId,
    held: &Value,
    v: &Value,
    pc: usize,
) -> Result<(), ActionError> {
    if reuses_check(plan, ty, held, v) || v.conforms(plan, ty) {
        return Ok(());
    }
    if v.typed(plan, ty) {
        Err(ActionError::NonFiniteDerive {
            name: plan.str(plan.derive(id).name).into(),
        })
    } else {
        let invalid = Trap::TypeMismatch {
            pc,
            op: Opcode::Return,
        };
        Err(ActionError::Trap(invalid.at(ReadSite::Derive(id))))
    }
}

pub(super) fn region_fault(
    plan: &Plan,
    failure: rows::Failure,
    refuse: &mut impl FnMut(ActionError, CoreFault) -> CoreFault,
) -> CoreFault {
    match failure {
        rows::Failure::Trap(trap) => refuse(region_refusal(plan, trap), CoreFault::InvalidPlan),
        rows::Failure::Fault(fault) => fault,
    }
}

/// A region's refusal as its turn reports it. A row slot's refused value is the refusal
/// a root slot's write has, naming the slot: a number that is not finite, or a value of
/// another kind (LLP 1190 C10).
pub(in crate::state) fn region_refusal(plan: &Plan, e: Trap) -> ActionError {
    match e {
        Trap::SlotValue { slot, typed } => {
            let cause = if typed {
                exact_core_eval::ValueError::NonFinite
            } else {
                exact_core_eval::ValueError::Type
            };
            ActionError::write(cause, plan.str(plan.slots[slot].name))
        }
        e => ActionError::Trap(e),
    }
}
