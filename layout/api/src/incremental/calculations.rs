//! A calculation belongs to the job or to the box fields using it. Entries stay
//! at their original offsets while a live box or a suspended turn can read them.
use super::Chunked;
use crate::no_std_collections::{DefaultHasher, HashMap};
use crate::{
    AuthoredPercentage, BoxStyle, CalcExpression, CalcId, LayoutJob, LengthValue, TextStyle,
};
use alloc::vec::Vec;
use core::hash::{Hash, Hasher};
use hashbrown::HashTable;

#[derive(Default, Debug)]
pub(crate) struct Calculations {
    pub(super) scoped: usize,
    roots: HashTable<CalcId>,
    records: HashMap<CalcId, Record>,
    spare: HashMap<usize, Vec<CalcId>>,
    changes: Chunked<(CalcId, Change)>,
}

#[derive(Debug)]
struct Record {
    hash: u64,
    len: usize,
    users: usize,
    scoped: bool,
}

#[derive(Debug)]
enum Change {
    New { appended: bool },
    Attach,
    Detach,
}

// Bitwise equality preserves the sign of a zero divisor. Hash only complete
// roots so a shared leaf cannot outlive the expression that owns its storage.
fn bits(term: &CalcExpression) -> (u64, u64, AuthoredPercentage) {
    (term.px.to_bits(), term.fraction.to_bits(), term.percent)
}

impl crate::CalcTable {
    pub(crate) fn owns_box_calculations(&self) -> bool {
        self.index.as_ref().is_some_and(|index| index.scoped != 0)
    }

    pub(crate) fn retire_calculation(&mut self) -> bool {
        self.index
            .as_mut()
            .is_some_and(|index| index.changes.pop().is_some())
    }
}

impl LayoutJob {
    /// Add a box adjustment after the authored calculation and its property bound.
    /// Linear expressions can take the adjustment directly in their pixel term.
    pub fn offset_box_calc(&mut self, id: CalcId, px: f64) -> Option<CalcId> {
        super::finished!(self, "offset_box_calc", "turn");
        let len = self.tree.calc.index.as_ref()?.records.get(&id)?.len;
        if len == 1 {
            return None;
        }
        let root = self.tree.calc.offset_tree(id, len, px);
        Some(self.interned(root, self.state.txn.active))
    }
}

impl Calculations {
    pub(super) fn state_text(&self, out: &mut impl core::fmt::Write) {
        if self.records.is_empty() && self.spare.is_empty() {
            return;
        }
        let mut records: Vec<_> = self.records.iter().collect();
        records.sort_unstable_by_key(|(id, _)| id.0);
        let mut spare: Vec<_> = self.spare.iter().collect();
        spare.sort_unstable_by_key(|(len, _)| **len);
        let _ = writeln!(
            out,
            "calculation owners {records:?} spare {spare:?} pending {}",
            self.changes.len()
        );
    }

    pub(super) fn intern(
        &mut self,
        entries: &mut Vec<CalcExpression>,
        added: CalcId,
        scoped: bool,
        in_turn: bool,
    ) -> CalcId {
        let start = added.0 as usize;
        let (prior, value) = entries.split_at(start);
        let len = value.len();
        let mut state = DefaultHasher::new();
        scoped.hash(&mut state);
        for term in value {
            bits(term).hash(&mut state);
        }
        let hash = state.finish();
        if let Some(&id) = self.roots.find(hash, |id| {
            let record = &self.records[id];
            let at = id.0 as usize;
            let candidate = &prior[at..at + record.len];
            record.scoped == scoped && candidate.iter().map(bits).eq(value.iter().map(bits))
        }) {
            entries.truncate(start);
            return id;
        }
        let id = self.spare.get_mut(&len).and_then(Vec::pop).unwrap_or(added);
        let appended = id == added;
        if !appended {
            entries.copy_within(start.., id.0 as usize);
            entries.truncate(start);
        }
        self.scoped += usize::from(scoped);
        let record = Record {
            hash,
            len,
            users: 1,
            scoped,
        };
        self.records.insert(id, record);
        self.roots
            .insert_unique(hash, id, |id| self.records[id].hash);
        if in_turn {
            self.changes.push((id, Change::New { appended }));
        }
        id
    }

    // Acquire immediately. Only a successful commit can release the old style,
    // and only rollback can release the new one.
    pub(super) fn style(&mut self, style: &BoxStyle, attach: bool) {
        style.visit_box_lengths(|_, value| self.field(value, attach));
    }

    pub(super) fn text(&mut self, style: &TextStyle, attach: bool) {
        style.visit_text_lengths(|_, value| self.field(value, attach));
    }

    fn field(&mut self, value: LengthValue, attach: bool) {
        let LengthValue::Calc(id) = value else {
            return;
        };
        let Some(record) = self.records.get_mut(&id).filter(|r| r.scoped) else {
            return;
        };
        if attach {
            record.users += 1;
            self.changes.push((id, Change::Attach));
        } else {
            self.changes.push((id, Change::Detach));
        }
    }

    pub(super) fn finish_one(&mut self, entries: &mut Vec<CalcExpression>, commit: bool) -> bool {
        let Some((id, change)) = self.changes.pop() else {
            self.changes.settle();
            return false;
        };
        let release = match change {
            Change::New { .. } => !commit || self.records[&id].scoped,
            Change::Attach => !commit,
            Change::Detach => commit,
        };
        if !release {
            return true;
        }
        let record = self.records.get_mut(&id).unwrap();
        record.users -= 1;
        if record.users == 0 {
            self.scoped -= usize::from(record.scoped);
            let Record { hash, len, .. } = self.records.remove(&id).unwrap();
            self.roots
                .find_entry(hash, |&other| other == id)
                .unwrap()
                .remove();
            let start = id.0 as usize;
            if !commit && matches!(change, Change::New { appended: true }) {
                entries.truncate(start);
            } else {
                entries[start..start + len].fill(CalcExpression::default());
                self.spare.entry(len).or_default().push(id);
            }
        }
        true
    }
}
