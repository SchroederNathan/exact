//! Follow the strings that can reach a binding, including through state writes.
use super::{calc, StyleId};
use exact_plan::{
    bytecode::{
        stack::{Detail, Input, Operand, StackTypes},
        Instruction,
    },
    ActionsId, ArmsId, Code, Opcode as Op, Plan, Stdlib, StrId, TypeKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Binding,
    Arm(Option<ArmsId>),
    Action(usize),
}

/// The value that a body supplies: its result, what it stores in a slot, or an argument that it
/// passes to an action prop.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Output {
    Returned,
    Stored(u32),
    Passed(u32, usize),
}

type Body = (Code, Output, Scope);

fn binding_arm(plan: &Plan, index: usize) -> Option<ArmsId> {
    plan.nodes
        .iter()
        .find(|n| n.bindings.iter().any(|b| b.0 as usize == index))?
        .arm
}

impl Scope {
    fn read(self, plan: &Plan, index: usize, step: Instruction, depth: usize) -> Option<Input> {
        let load = |op, id: u32| {
            Some(Input::Declared(match op {
                Op::LoadSlot => plan.slots.get(id as usize)?.ty,
                Op::LoadDerive => plan.derives.get(id as usize)?.ty,
                Op::LoadResource => plan.resources.get(id as usize)?.ty,
                _ => return None,
            }))
        };
        let id = step.args[0] as u32;
        match step.op {
            Op::LoadItem | Op::LoadBound => {
                let arm = match self {
                    Self::Arm(arm) => arm,
                    Self::Binding => binding_arm(plan, index),
                    Self::Action(_) => return None,
                };
                let region =
                    exact_core_plan::guard_source::<true>(plan, arm, step.args[0], step.op)?;
                if let Some(input) = Input::direct_payload(plan, region, step.op, load) {
                    return Some(input);
                }
                let remaining = depth.checked_sub(1)?;
                let mut types = StackTypes::<0>::default();
                let (_, items) = types.trace(
                    plan,
                    &plan.code_at(region.subject),
                    |s| Self::Arm(region.arm).read(plan, index, s, remaining),
                    |_, _| {},
                )?;
                // The subject's local origins belong to its own walk.
                match types.element(plan, items)? {
                    (TypeKind::Record, Detail::Typed(ty)) => Some(Input::Declared(ty)),
                    (kind @ (TypeKind::Number | TypeKind::String | TypeKind::Bool), _) => {
                        Some(Input::Known((kind, Detail::Plain)))
                    }
                    _ => None,
                }
            }
            Op::LoadIndex => Some(Input::Known((TypeKind::Number, Detail::Plain))),
            Op::LoadParam => {
                let Self::Action(i) = self else { return None };
                let param = plan.actions[i].params.iter().nth(id as usize)?;
                Some(Input::Declared(plan.param(param).ty))
            }
            op if op != Op::LoadResource && exact_core_eval::reads_resource(op) => {
                Some(Input::Known((TypeKind::Bool, Detail::Plain)))
            }
            op => load(op, id),
        }
    }
}

/// The type of what `step` loads in an expression of `arm`, for [`StackTypes::trace`].
pub fn loaded_input(plan: &Plan, arm: Option<ArmsId>, step: Instruction) -> Option<Input> {
    Scope::Arm(arm).read(plan, 0, step, exact_plan::MAX_SITE_DEPTH)
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    Literal(StrId),
    Load(Op, u32),
    /// A number as text, with its value if the source writes it.
    Digits(Option<u32>),
    Boolean,
    Invalid(StrId),
    Join(Detail, Detail),
    Template(StrId, StrId),
    Part(StrId),
    Partial(StrId, StrId, bool),
    Other,
}

/// The operands of one body that can be the value it supplies.
struct Traced {
    types: StackTypes<0>,
    origins: BTreeMap<usize, Source>,
    results: Vec<Operand>,
    branches: bool,
    complete: bool,
}

impl Traced {
    fn new(plan: &Plan, index: usize, (body, output, scope): Body) -> Self {
        use Source::*;
        let mut types = StackTypes::<0>::default();
        let mut origins = BTreeMap::new();
        let mut results = Vec::new();
        let mut branches = false;
        let value = types.trace(
            plan,
            &plan.code_at(body),
            |s| scope.read(plan, index, s, exact_plan::MAX_SITE_DEPTH),
            |step, stack| {
                branches |= matches!(step.op, Op::JumpIfFalse | Op::JumpIfNone);
                let id = step.args[0] as u32;
                let origin = match (step.op, stack) {
                    (Op::LoadDerive | Op::LoadSlot | Op::LoadParam, _) => Load(step.op, id),
                    (Op::StoreSlot, [.., value]) if output == Output::Stored(id) => {
                        results.push(*value);
                        return;
                    }
                    (Op::CallActionProp, _) => {
                        let first = stack.len().saturating_sub(step.args[1] as usize);
                        if let Output::Passed(prop, at) = output {
                            results.extend(stack[first..].get(at).filter(|_| prop == id));
                        }
                        return;
                    }
                    (Op::Call, [.., (kind, detail)])
                        if Stdlib::from_wire(id as u8) == Some(Stdlib::ToString) =>
                    {
                        match kind {
                            TypeKind::Number => Digits(match detail {
                                Detail::Constant(n) => Some(*n),
                                _ => None,
                            }),
                            TypeKind::Bool => Boolean,
                            _ => return,
                        }
                    }
                    (Op::Concat, [.., (_, left), (_, right)]) => Join(*left, *right),
                    _ => return,
                };
                origins.insert(step.pc, origin);
            },
        );
        let complete = value.is_some();
        if output == Output::Returned {
            results.extend(value);
        }
        Self {
            types,
            origins,
            results,
            branches,
            complete,
        }
    }

    /// Whether a guard outside can keep one of its values: a text joined on every path has one
    /// form, whatever its operands are.
    fn chooses(&self) -> bool {
        let joined = |d| matches!(source(d, &self.origins), Source::Join(..));
        self.results.iter().any(|&(_, d)| !joined(d))
    }

    /// The payload of an option and both sides of a choice, or `None` for one text. An absent
    /// option has a payload of no type.
    fn parts(&self, plan: &Plan, (kind, detail): Operand) -> Option<Vec<Operand>> {
        if kind == TypeKind::Option {
            let unknown = (TypeKind::String, Detail::Plain);
            return Some(vec![self.types.element(plan, detail).unwrap_or(unknown)]);
        }
        let Detail::Choice(i) = detail else {
            return None;
        };
        let (a, b) = self.types.choice(i);
        Some(vec![(kind, a), (kind, b)])
    }
}

/// The bodies that supply a load in `scope`, and whether the plan has no other source for it.
fn suppliers(plan: &Plan, op: Op, id: u32, scope: Scope) -> (Vec<Body>, bool) {
    let mut bodies = Vec::new();
    let mut complete = true;
    let mut add = |expr: Option<Code>, output, scope| match expr {
        Some(expr) => bodies.push((expr, output, scope)),
        None => complete = false,
    };
    match (op, scope) {
        (Op::LoadDerive, _) => {
            if let Some((def, prop)) = plan.component_prop(id) {
                for site in plan.component_uses.iter().filter(|site| site.def == def) {
                    let arg = site.args.iter().nth(prop as usize);
                    let scope = Scope::Arm(site.arm);
                    add(arg.map(|a| plan.arg(a).expr), Output::Returned, scope);
                }
            } else {
                let row = &plan.derives[id as usize];
                add(Some(row.body), Output::Returned, Scope::Arm(row.owner));
            }
        }
        (Op::LoadSlot, _) => {
            let slot = exact_plan::SlotsId(id);
            let row = plan.slot(slot);
            add(Some(row.init), Output::Returned, Scope::Arm(row.owner));
            for (at, action) in plan.actions.iter().enumerate() {
                if action.writes.iter().any(|i| plan.write(i).slot == slot) {
                    add(Some(action.body), Output::Stored(id), Scope::Action(at));
                }
            }
            complete &= plan.router != Some(slot) && !exact_core_plan::external_slot(plan, slot);
        }
        (Op::LoadParam, Scope::Action(at)) => {
            // An action prop runs the action of each use, behind the arguments bound there.
            let mut pending = vec![(ActionsId(at as u32), id as usize)];
            let mut seen = BTreeSet::new();
            while let Some((action, at)) = pending.pop() {
                if !seen.insert((action.0, at)) {
                    continue;
                }
                for node in plan.nodes.iter() {
                    for h in node.handlers.iter().map(|h| plan.handler(h)) {
                        if h.action == action {
                            let arg = h.args.iter().nth(at).map(|a| plan.arg(a).expr);
                            add(arg, Output::Returned, Scope::Arm(node.arm));
                        }
                    }
                }
                for frame in &plan.component_use_frames {
                    let site = plan.component_use(frame.use_id);
                    for (prop, row) in (0..).zip(frame.action_args.iter()) {
                        let row = plan.component_use_action(row);
                        if row.target != action {
                            continue;
                        }
                        if let Some(arg) = row.curried.iter().nth(at) {
                            let expr = plan.arg(arg).expr;
                            add(Some(expr), Output::Returned, Scope::Arm(site.arm));
                        } else if let Some(def) = plan.def_frame(site.def) {
                            let prop = ActionsId(def.action_props.start + prop);
                            pending.push((prop, at - row.curried.len as usize));
                        }
                    }
                }
                if plan.component_action_prop(action).is_some() {
                    for (caller, row) in plan.actions.iter().enumerate() {
                        let calls = exact_plan::bytecode::instructions(&plan.code_at(row.body))
                            .flatten()
                            .any(|s| s.op == Op::CallActionProp && s.args[0] as u32 == action.0);
                        if calls {
                            let output = Output::Passed(action.0, at);
                            add(Some(row.body), output, Scope::Action(caller));
                        }
                    }
                }
                // The host supplies the arguments of these actions.
                if plan.tools.iter().any(|t| t.action == action)
                    || plan.module_events.iter().any(|e| e.action == action)
                    || plan.mutations.iter().any(|m| m.then == Some(action))
                {
                    add(None, Output::Returned, scope);
                }
            }
        }
        _ => add(None, Output::Returned, scope),
    }
    (bodies, complete)
}

/// Whether a condition can keep some of the texts of a load out of the length.
fn guarded(plan: &Plan, index: usize, property: StyleId, branches: bool, op: Op, id: u32) -> bool {
    match op {
        // A line height refuses a malformed write and keeps its value (LLP 1190).
        Op::LoadSlot => {
            branches || property == StyleId::LineHeight || binding_arm(plan, index).is_some()
        }
        Op::LoadDerive if plan.component_prop(id).is_none() => {
            branches
                && exact_plan::bytecode::instructions(&plan.code_at(plan.derives[id as usize].body))
                    .flatten()
                    .any(|s| matches!(s.op, Op::JumpIfFalse | Op::JumpIfNone))
        }
        _ => false,
    }
}

/// A text around at most one live number.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Text {
    pub head: String,
    /// What stands after the number.
    pub tail: Option<String>,
    /// The text with a mark for each piece that a guard can keep out of the length. A guard can
    /// choose between texts of one form only.
    pub form: String,
}

/// More alternatives than this stay with the readers of their parts.
const MAX_TEXTS: usize = 32;

/// Reads every text that an expression can have, if the plan writes them all.
struct Texts<'a> {
    plan: &'a Plan,
    index: usize,
    property: StyleId,
    bodies: usize,
    active: Vec<Body>,
}

impl Texts<'_> {
    fn of(&mut self, body: &Traced, scope: Scope, value: Operand) -> Option<Vec<Text>> {
        let plan = self.plan;
        let mut texts = Vec::new();
        if value == (TypeKind::Unit, Detail::Empty) {
            return Some(texts);
        }
        if let Some(parts) = body.parts(plan, value) {
            for part in parts {
                texts.extend(self.of(body, scope, part)?);
            }
        } else {
            match source(value.1, &body.origins) {
                Source::Literal(id) => texts.push(Text {
                    head: plan.str(id).into(),
                    tail: None,
                    form: plan.str(id).into(),
                }),
                Source::Digits(Some(n)) => texts.push(Text {
                    head: n.to_string(),
                    tail: None,
                    form: n.to_string(),
                }),
                Source::Digits(None) => texts.push(Text {
                    head: String::new(),
                    tail: Some(String::new()),
                    form: "\0".into(),
                }),
                Source::Join(left, right) => {
                    let mut side = |d| self.of(body, scope, (TypeKind::String, d));
                    let (left, right) = (side(left)?, side(right)?);
                    for a in &left {
                        for b in &right {
                            let (head, tail) = match (&a.tail, &b.tail) {
                                (None, tail) => (format!("{}{}", a.head, b.head), tail.clone()),
                                (Some(tail), None) => {
                                    (a.head.clone(), Some(format!("{tail}{}", b.head)))
                                }
                                // A reader takes one number.
                                _ => return None,
                            };
                            let form = format!("{}{}", a.form, b.form);
                            texts.push(Text { head, tail, form });
                        }
                    }
                }
                Source::Load(op, id) => {
                    let guarded = guarded(plan, self.index, self.property, body.branches, op, id);
                    let (bodies, complete) = suppliers(plan, op, id, scope);
                    if !complete {
                        return None;
                    }
                    let several = bodies.len() > 1;
                    for next in bodies {
                        self.bodies = self.bodies.checked_sub(1)?;
                        if self.active.contains(&next) {
                            return None;
                        }
                        let traced = Traced::new(plan, self.index, next);
                        let guarded = guarded && (several || traced.chooses());
                        self.active.push(next);
                        for &value in traced.results.iter().filter(|_| traced.complete) {
                            let mut found = self.of(&traced, next.2, value)?;
                            if guarded {
                                for text in &mut found {
                                    text.form = format!("\0{}.{id}", op as u8);
                                }
                            }
                            texts.extend(found);
                        }
                        self.active.pop();
                        traced.complete.then_some(())?;
                    }
                }
                _ => return None,
            }
        }
        texts.sort_unstable();
        texts.dedup();
        (texts.len() <= MAX_TEXTS).then_some(texts)
    }
}

/// Return each whole word, template or fragment and whether a guard can
/// keep it out of the binding. A held word can still supply a reader.
/// `link` takes the texts of a joined length and says whether it answers for them.
pub(super) fn open_results(
    plan: &Plan,
    expr: Code,
    index: usize,
    property: StyleId,
    mut link: impl FnMut(&[Text], bool) -> bool,
) -> Vec<(Source, bool)> {
    use Source::*;
    let font = property == StyleId::FontSize;
    let mut output = Vec::new();
    let first = (expr, Output::Returned, Scope::Binding);
    let mut bodies = vec![(first, true, false, false)];
    let mut seen = BTreeSet::new();
    while let Some((body, whole, kept, guard)) = bodies.pop() {
        let (code, supplies, scope) = body;
        if !seen.insert((code.offset, code.len, supplies, scope, whole, kept, guard)) {
            continue;
        }
        let traced = Traced::new(plan, index, body);
        let kept = kept || guard && traced.chooses();
        let origins = &traced.origins;
        let mut results: Vec<_> = traced.results.iter().map(|&v| (v, whole)).collect();
        let mut visited = BTreeSet::new();
        let mut joined = BTreeSet::new();
        let mut before_number = BTreeSet::new();
        while let Some((value, whole)) = results.pop() {
            let detail = value.1;
            if matches!(detail, Detail::Choice(i) if !visited.insert((i, whole))) {
                continue;
            }
            if let Some(parts) = traced.parts(plan, value) {
                results.extend(parts.into_iter().map(|v| (v, whole)));
                continue;
            }
            if let Detail::Source(pc) = detail {
                if !joined.insert((pc, whole)) {
                    continue;
                }
            }
            match source(detail, origins) {
                Load(op, id) => {
                    let guard = guarded(plan, index, property, traced.branches, op, id);
                    let kept = kept || guard && op == Op::LoadSlot;
                    let (next, _) = suppliers(plan, op, id, scope);
                    bodies.extend(next.into_iter().map(|b| (b, whole, kept, guard)));
                }
                Join(left, right) => {
                    if whole && property != StyleId::LineHeight {
                        let mut texts = Texts {
                            plan,
                            index,
                            property,
                            bodies: 256,
                            active: vec![body],
                        };
                        let found = texts.of(&traced, scope, value);
                        if found.is_some_and(|found| link(&found, kept)) {
                            continue;
                        }
                    }
                    let from = |d| source(d, origins);
                    if let (Detail::Source(pc), Digits(_) | Boolean) = (left, from(right)) {
                        before_number.insert(pc);
                    }
                    let template = || {
                        let (Join(head, input), Literal(tail)) = (from(left), from(right)) else {
                            return None;
                        };
                        let Literal(head) = from(head) else {
                            return None;
                        };
                        calc::math_function(plan.str(head))?;
                        match from(input) {
                            _ if font && whole => Some(Template(head, tail)),
                            Digits(_) if whole => Some(Template(head, tail)),
                            Digits(_) => {
                                let another = matches!(detail, Detail::Source(pc) if before_number.contains(&pc));
                                Some(Partial(head, tail, another))
                            }
                            Boolean => Some(Invalid(head)),
                            _ => None,
                        }
                    };
                    if let Some(term) = template() {
                        output.push((term, kept));
                        continue;
                    }
                    results.extend([left, right].map(|d| ((TypeKind::String, d), false)));
                }
                Literal(id) => output.push((if whole { Literal(id) } else { Part(id) }, kept)),
                _ => {}
            }
        }
    }
    output
}

fn source(detail: Detail, origins: &BTreeMap<usize, Source>) -> Source {
    match detail {
        Detail::Literal(id) => Source::Literal(id),
        Detail::Source(pc) => origins.get(&pc).copied().unwrap_or(Source::Other),
        _ => Source::Other,
    }
}
