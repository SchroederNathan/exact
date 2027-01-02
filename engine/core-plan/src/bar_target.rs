//! Which native view a bottom bar can name, also by an ID that only the running app completes.
use super::*;
use crate::vocab::{NodeType, PropId};
use alloc::collections::BTreeMap;
use exact_plan::{bytecode::Instruction, Code, NodesId, NodesRow};

/// On a scroll port the inset sets margins. Only a bar names a target.
fn targets<'a>(plan: &'a Plan, node: &NodesRow) -> impl Iterator<Item = Code> + 'a {
    let port =
        node.node_type == NodeType::ScrollView as u8 || node.node_type == NodeType::List as u8;
    node_bindings(plan, node)
        .filter(move |b| !port && b.is_prop(PropId::ScrollContentInset))
        .map(|b| b.expr)
}

pub fn has_bottom_bar(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .any(|node| targets(plan, &node).next().is_some())
}

/// Whether a bottom bar can name a native view, even one with a computed ID.
pub fn bar_reaches_native_view(plan: &Plan) -> bool {
    native_bar_target(plan, true).is_some()
}

/// Refuse a native target only when the plan establishes its ID.
pub fn bar_over_native_view(plan: &Plan) -> Option<(NodesId, String)> {
    native_bar_target(plan, false)
}

/// Stands in a text for a value that only the running app has.
const HOLE: char = '\0';

/// A possible text, with the instructions behind each of its holes. A hole has none
/// where a choice or a local value decides it.
#[derive(Clone, PartialEq)]
struct Text {
    words: String,
    holes: Vec<Vec<Instruction>>,
}

impl Text {
    fn literal(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            holes: Vec::new(),
        }
    }

    fn computed(steps: Vec<Instruction>) -> Self {
        Self {
            words: HOLE.into(),
            holes: vec![steps],
        }
    }

    /// Whether the two can be equal in the running app, as far as their ends say.
    fn may_equal(&self, other: &Self) -> bool {
        if self.holes.is_empty() && other.holes.is_empty() {
            return self.words == other.words;
        }
        // Each hole stands for zero or more bytes.
        let fits = |id: &Self, pattern: &Self| {
            !id.holes.is_empty() || id.words.len() >= pattern.words.len() - pattern.holes.len()
        };
        if !fits(self, other) || !fits(other, self) {
            return false;
        }
        let start = |text: &'_ Self| text.words.split(HOLE).next().map_or(0, str::len);
        let end = |text: &'_ Self| text.words.rsplit(HOLE).next().map_or(0, str::len);
        let (a, b) = (self.words.as_bytes(), other.words.as_bytes());
        let first = start(self).min(start(other));
        let last = end(self).min(end(other));
        a[..first] == b[..first] && a[a.len() - last..] == b[b.len() - last..]
    }

    /// Whether the two are always equal. Each stands below some regions of one element.
    fn equals(&self, regions: u64, other: &Self, other_regions: u64) -> bool {
        // A row value counts its region from the inside. One of a region below the element is
        // another value for each text.
        let step = |s: &Instruction, regions: u64| {
            let mut args = s.args;
            if let Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound = s.op {
                args[0] = args[0].checked_sub(regions)?;
            }
            Some((s.op, args, s.number))
        };
        let same = |(a, b): (&Vec<Instruction>, &Vec<Instruction>)| {
            let equal = |(a, b)| {
                let a = step(a, regions);
                a.is_some() && a == step(b, other_regions)
            };
            !a.is_empty() && a.len() == b.len() && a.iter().zip(b).all(equal)
        };
        self.words == other.words
            && self.holes.len() == other.holes.len()
            && self.holes.iter().zip(&other.holes).all(same)
    }
}

/// The texts between which the choices of an expression decide, or `None` for an expression
/// that does more than join and choose.
fn texts(plan: &Plan, code: Code) -> Option<Vec<Text>> {
    // Each value of the stack starts at a step and has one text for each choice.
    type Stack = Vec<(usize, Vec<Text>)>;
    let steps = exact_plan::bytecode::instructions_of(plan.code_at(code))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    type Frame = (Stack, Stack);
    let mut stack = Some(Frame::default());
    let mut joins = BTreeMap::new();
    // A jump can carry a result on the value stack or in a local.
    let meet = |into: &mut Option<Frame>, arm: Frame| {
        let Some((values, locals)) = into else {
            *into = Some(arm);
            return Some(());
        };
        for (current, incoming) in [(values, arm.0), (locals, arm.1)] {
            if current.len() != incoming.len() {
                return None;
            }
            for ((_, present), (_, alternatives)) in current.iter_mut().zip(incoming) {
                if *present != alternatives {
                    present.extend(alternatives);
                }
            }
        }
        Some(())
    };
    for (index, step) in steps.iter().enumerate() {
        if let Some(arm) = joins.remove(&step.pc) {
            meet(&mut stack, arm)?;
        }
        let (values, locals) = stack.as_mut()?;
        let target = step.args[0] as usize;
        let hole = |start: usize| {
            let steps = &steps[start..=index];
            let known = |step: &Instruction| !matches!(step.op, Opcode::Jump | Opcode::LoadLocal);
            Text::computed(if steps.iter().all(known) {
                steps.to_vec()
            } else {
                Vec::new()
            })
        };
        match step.op {
            Opcode::Return => return values.pop().map(|(_, texts)| texts),
            Opcode::Str => {
                let text = Text::literal(plan.str(exact_plan::StrId(target as u32)));
                values.push((index, vec![text]));
            }
            // The stack represents each value as template text already. Converting a
            // local to text must preserve the expression bound to it.
            Opcode::Number => values.push((index, vec![Text::literal(exact_num::js(step.number))])),
            Opcode::Call if step.args[0] == Stdlib::ToString as u64 => (),
            Opcode::BindLocal => locals.push(values.pop()?),
            Opcode::LoadLocal => values.push((index, locals.get(target)?.1.clone())),
            Opcode::DropLocal => drop(locals.pop()?),
            Opcode::Concat => {
                let (_, mut right) = values.pop()?;
                let (_, left) = values.last_mut()?;
                for side in [&mut *left, &mut right] {
                    if side.len() > 1 {
                        *side = vec![Text::computed(Vec::new())];
                    }
                }
                let (left, right) = (left.first_mut()?, right.pop()?);
                left.words.push_str(&right.words);
                left.holes.extend(right.holes);
            }
            Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                // An optional match keeps its subject for Unwrap or Pop in the chosen arm.
                if step.op == Opcode::JumpIfFalse {
                    values.pop()?;
                }
                let taken = if step.op == Opcode::Jump {
                    stack.take()?
                } else {
                    stack.clone()?
                };
                let mut arm = joins.remove(&target);
                meet(&mut arm, taken)?;
                joins.insert(target, arm?);
            }
            Opcode::Pop => drop(values.pop()?),
            _ => {
                let inputs = match step.op {
                    Opcode::Call => Stdlib::from_wire(target as u8)?.arity(),
                    op => exact_core_eval::fixed_inputs(op)?,
                };
                let first = values.len().checked_sub(inputs)?;
                let start = values.drain(first..).next().map_or(index, |(at, _)| at);
                values.push((start, vec![hole(start)]));
            }
        }
    }
    None
}

/// The texts that an expression can answer. A literal behind a derived value is among them.
fn answers(plan: &Plan, code: Code) -> Vec<Text> {
    let results = crate::code::results::<false>(plan, code, |_| false);
    let mut found: Vec<_> = (results.iter().flatten())
        .filter_map(|value| value.as_str().map(Text::literal))
        .collect();
    if results.iter().any(Option::is_none) {
        let choices = texts(plan, code).unwrap_or_else(|| vec![Text::computed(Vec::new())]);
        // Keep literals from derives that the template walk cannot see.
        found.retain(|word| !choices.contains(word));
        found.extend(choices);
    }
    found
}

/// How many regions stand between a site and an element around it in the same component.
fn regions_below(plan: &Plan, site: &NodesRow, parent: NodesId) -> Option<u64> {
    let (mut node, mut arm) = (site.parent, site.arm);
    let mut count = 0;
    while node != Some(parent) {
        (node, arm) = if let Some(id) = node {
            (plan.node(id).parent, plan.node(id).arm)
        } else {
            count += 1;
            let region = plan.region(plan.arm(arm?).region);
            (region.parent, region.arm)
        };
    }
    Some(count)
}

fn native_bar_target(plan: &Plan, include_computed: bool) -> Option<(NodesId, String)> {
    if !has_bottom_bar(plan) {
        return None;
    }
    let visit =
        |node: &NodesRow| node_bindings(plan, node).any(|b| b.is_prop(PropId::NavigationKey));
    let mut views = Vec::new();
    for node in plan.nodes.iter() {
        if node.node_type != NodeType::NativeView as u8 || visit(&node) {
            continue;
        }
        for b in node_bindings(plan, &node).filter(|b| b.is_prop(PropId::Id)) {
            if !closed_words(plan, &b, |id| views.push((node, Text::literal(id)))) {
                views.extend(answers(plan, b.expr).into_iter().map(|id| (node, id)));
            }
        }
    }
    if views.is_empty() {
        return None;
    }
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let mut found = None;
    mounts.visit_child_sites(|bar, parent, _| {
        let node = plan.node(bar);
        if found.is_some() || visit(&node) {
            return;
        }
        let under = |view: &NodesRow| {
            mounts
                .ancestors_until(view.parent, view.arm, None, |id, _, _| {
                    id == parent || visit(&plan.node(id))
                })
                .contains(&parent)
        };
        for code in targets(plan, &node) {
            for bar_text in answers(plan, code) {
                let whole = bar_text.words.chars().eq([HOLE]);
                let target = match exact_schema::safe_area::bottom_bar(&bar_text.words) {
                    // A gap has no hole, so they all belong to the ID.
                    Some((id, _)) => id,
                    None if whole => &bar_text.words,
                    None => continue,
                };
                let target = Text {
                    words: target.into(),
                    holes: bar_text.holes,
                };
                let literal = target.holes.is_empty();
                let same = |view: &NodesRow, id: &Text| {
                    if include_computed || literal && id.holes.is_empty() {
                        return target.may_equal(id);
                    }
                    let regions = |site| regions_below(plan, site, parent);
                    let (Some(bar), Some(view)) = (regions(&node), regions(view)) else {
                        return false;
                    };
                    target.equals(bar, id, view)
                };
                let names = |(view, id): &(NodesRow, Text)| same(view, id) && under(view);
                if views.iter().any(names) {
                    found = Some((bar, target.words.replace(HOLE, "…")));
                    return;
                }
            }
        }
    });
    found
}

#[cfg(test)]
#[path = "bar_target_tests.rs"]
mod tests;
