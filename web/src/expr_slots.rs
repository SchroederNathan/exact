//! The values that an operation body holds while it prints, across the arms of its branches.

use super::*;

/// The operand stack or the local bindings. Both arms of a branch share the
/// prefix that neither has popped or overwritten, so a branch copies only the
/// slots that an arm changes.
#[derive(Default)]
pub(super) struct Slots {
    pub(super) values: Vec<Entry>,
    /// Each open branch, outermost first: the length of its shared prefix and
    /// the slots after it, last slot first. Those slots are the branch's input
    /// during the first arm and the first arm's result during the second.
    branches: Vec<(usize, Vec<Entry>)>,
}

impl std::ops::Deref for Slots {
    type Target = [Entry];

    fn deref(&self) -> &[Entry] {
        &self.values
    }
}

impl Slots {
    pub(super) fn new(values: Vec<Entry>) -> Self {
        Self {
            values,
            ..Default::default()
        }
    }

    pub(super) fn branch(&mut self) {
        self.branches.push((self.values.len(), Vec::new()));
    }

    /// Ends the first arm: keeps its result and restores the branch's input.
    /// Returns true when no changed slot survives the arm.
    pub(super) fn switch(&mut self) -> Checked<bool> {
        let (shared, saved) = self.branches.last_mut().ok_or("missing resource branch")?;
        let mut yes = self.values.split_off(*shared);
        yes.reverse();
        self.values.extend(saved.drain(..).rev());
        *saved = yes;
        Ok(saved.is_empty())
    }

    /// Ends the second arm: the shared length and the first arm's slots after it.
    pub(super) fn join(&mut self) -> Checked<(usize, Vec<Entry>)> {
        let (shared, mut yes) = self.branches.pop().ok_or("missing resource join")?;
        yes.reverse();
        Ok((shared, yes))
    }

    /// Saves the slots from `start` for every open branch that still shares
    /// them. In a second arm this extends the first arm's result, which left
    /// those slots unchanged.
    pub(super) fn write_from(&mut self, start: usize) -> &mut Vec<Entry> {
        for (shared, saved) in self.branches.iter_mut().rev() {
            // No outer branch shares more slots than an inner one.
            if *shared <= start {
                break;
            }
            saved.extend(self.values[start..*shared].iter().rev().cloned());
            *shared = start;
        }
        &mut self.values
    }

    /// The slots, with the last `count` free to change.
    pub(super) fn arguments(&mut self, count: usize) -> &mut Vec<Entry> {
        self.write_from(self.len().saturating_sub(count))
    }

    pub(super) fn push(&mut self, value: Entry) {
        self.values.push(value);
    }

    pub(super) fn pop(&mut self) -> Option<Entry> {
        self.arguments(1).pop()
    }

    pub(super) fn last_mut(&mut self) -> Option<&mut Entry> {
        self.arguments(1).last_mut()
    }

    pub(super) fn split_off(&mut self, at: usize) -> Vec<Entry> {
        self.write_from(at).split_off(at)
    }

    pub(super) fn truncate(&mut self, at: usize) {
        self.write_from(at).truncate(at);
    }
}

/// A check at the end of an arm can initialize the result directly. When the
/// arm uses the check in a calculation, declare its name outside the choice
/// and keep both the assignment and the calculation on the selected path.
pub(super) fn checked_arm(
    statements: &mut String,
    result: &mut String,
    prefix: usize,
    check: std::ops::Range<usize>,
    names: &mut String,
) {
    if prefix + statements.len() != check.end || check.start < prefix || check.is_empty() {
        return;
    }
    let start = check.start - prefix;
    let declaration = &statements[start..];
    let Some((bindings, value)) = declaration
        .strip_prefix("var ")
        .and_then(|s| s.strip_suffix(';'))
        .and_then(|s| s.split_once('='))
    else {
        return;
    };
    // A nested choice declares its checks before the result. Both arms
    // can use the same names because only the selected initializer runs.
    let (checks, name) = bindings.rsplit_once(',').unwrap_or(("", bindings));
    let keep = if name == result {
        *result = value.to_owned();
        checks
    } else if start == 0 {
        *result = format!("({name}={value},{result})");
        bindings
    } else {
        return;
    };
    if !keep.is_empty() && names.strip_suffix(',') != Some(keep) {
        names.push_str(keep);
        names.push(',');
    }
    statements.truncate(start);
}

/// The declarations that count the list steps of one action or page view.
pub(super) fn list_budget(
    plan: &Plan,
    ops: &[exact_plan::bytecode::Instruction],
    page: bool,
) -> String {
    let limit = exact_plan::bytecode::MAX_LIST_STEPS;
    if page {
        printer::page_budget(ops)
    } else if !printer::shares_list_budget(plan) {
        format!(
            "let $left={limit};const $step=n=>{{if(($left-=n)<0)throw Error('IterationLimit');}};"
        )
    } else {
        Helper::ListBudget.require(plan);
        format!("const $step=$budget({limit});")
    }
}

#[cfg(test)]
#[path = "expr_slots_tests.rs"]
mod tests;
