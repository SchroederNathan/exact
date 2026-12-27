//! `scroll.visibleKeys` of `exactGeometry("words", threshold=0.5)` (LLP 1172.002).
use super::*;
use core::cell::Cell;
use exact_plan::Opcode;

pub(super) const FIELD: &str = "visibleKeys";

/// A resource that reads the rows that show in one list.
pub(super) struct Watch {
    pub(super) threshold: f64,
    /// The offsets of the list between which the last answer stands.
    pub(super) quiet: Cell<Option<(f64, f64)>>,
}

impl Watch {
    pub(super) fn new(plan: &Plan, row: &ResourcesRow) -> Option<Self> {
        Some(Self {
            threshold: threshold(plan, row)?,
            quiet: Cell::new(None),
        })
    }
}

pub(crate) fn reads(plan: &Plan, row: &ResourcesRow) -> bool {
    wants(plan, row, "scroll", FIELD)
}

/// The share of a row that has to show, zero for any part of it. There is none for a resource that
/// does not read the rows.
pub(super) fn threshold(plan: &Plan, row: &ResourcesRow) -> Option<f64> {
    if !reads(plan, row) {
        return None;
    }
    match row.args.len {
        1 => Some(0.),
        2 => {
            let code = plan.code_at(plan.arg(row.args.iter().nth(1)?).expr);
            let (&op, rest) = code.split_first()?;
            let (&end, number) = rest.split_last()?;
            let share = f64::from_le_bytes(number.try_into().ok()?);
            (op == Opcode::Number as u8
                && end == Opcode::Return as u8
                && (0. ..=1.).contains(&share))
            .then_some(share)
        }
        _ => None,
    }
}

/// The list whose visible rows `row` reads, and its threshold.
pub fn visible_rows<'a>(plan: &'a Plan, row: &ResourcesRow) -> Option<(&'a str, f64)> {
    Some((target(plan, row)?, threshold(plan, row)?))
}

pub(super) fn keys(plan: &Plan, ty: TypesId, keys: Option<&[Value]>) -> Option<Value> {
    let list = plan.type_(ty);
    let kind = plan
        .type_(list.elem.filter(|_| list.kind == TypeKind::List)?)
        .kind;
    let of_kind = |key: &&Value| match kind {
        TypeKind::String => key.as_str().is_some(),
        _ => key.as_number().is_some(),
    };
    matches!(kind, TypeKind::String | TypeKind::Number).then(|| {
        let keys = keys.unwrap_or_default().iter().filter(of_kind);
        Value::list(keys.cloned().collect())
    })
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    fn watches(&self) -> impl Iterator<Item = (SlotId, &Watch)> {
        let entries = self.geometry_samples().filter(|_| DATA);
        entries
            .into_iter()
            .flat_map(|samples| &samples.entries)
            .filter_map(|(_, entry)| Some((entry.target?, entry.rows.as_ref()?)))
    }

    /// Whether the plan reads the rows that show in a list.
    pub fn reads_visible_rows(&self) -> bool {
        SELECT & crate::WINDOWS != 0 && self.watches().next().is_some()
    }

    /// Whether the scroll of `id` moves a list inside it whose visible rows are read.
    pub fn moves_visible_rows(&self, id: SlotId) -> bool {
        SELECT & crate::WINDOWS != 0 && self.watches().any(|(list, _)| self.holds(id, list))
    }

    /// The list moved. Every report counts until the rows that show are read again, which can wait
    /// for the host to draw a scene.
    pub fn forget_quiet_rows(&self, id: SlotId) {
        for (_, watch) in self.watches().filter(|(list, _)| *list == id) {
            watch.quiet.set(None);
        }
    }

    /// Narrow a list's quiet interval to the offsets that keep every answer about its rows.
    pub(in crate::state) fn visible_quiet(
        &self,
        id: SlotId,
        interval: (f64, f64),
    ) -> Option<(f64, f64)> {
        self.watches()
            .filter(|(list, _)| *list == id)
            .try_fold(interval, |(lo, hi), (_, watch)| {
                let (from, to) = watch.quiet.get()?;
                Some((lo.max(from), hi.min(to))).filter(|(lo, hi)| lo < hi)
            })
    }
}
