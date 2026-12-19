//! Possible scalar results of a binding. Predicates and unused fields do not
//! contribute values. List elements and option payloads retain their origins.
use exact_plan::{
    bytecode, bytes::Reader, ActionsId, ArgsRange, ArmsId, BindingsId, Code, ComponentDefsId,
    ComponentUsesId, Opcode as Op, Plan, SlotsId, Stdlib, StrId, TypeKind, TypesId,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The caller decides which properties of a string expression to retain.
pub trait Scalar<'a>: Copy + Ord {
    const NUMBER: Self;
    const STRING: Self;
    const OTHER: Self;
    fn literal(s: &'a str) -> Self;
    fn concat(self, rhs: Self) -> Self;
    fn transform(f: Stdlib, args: impl Iterator<Item = Self>) -> Self;
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Input {
    Slot(SlotsId),
    Prop(ComponentDefsId, u32),
    Expression(usize),
    Alternatives(usize),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Source<T> {
    Alias(Input, Vec<Option<usize>>),
    EmptyLiteral,
    Scalar(T),
    Typed(TypesId),
    Geometry,
    Record(usize),
    List(usize),
}
type Values<T> = BTreeSet<Source<T>>;
type State<T> = (Vec<Values<T>>, Vec<Values<T>>);
type Paths<T> = BTreeMap<usize, State<T>>;

fn join<T: Ord>(paths: &mut Paths<T>, pc: usize, state: State<T>) -> Option<()> {
    if let Some((stack, locals)) = paths.get_mut(&pc) {
        for (to, from) in [(stack, state.0), (locals, state.1)] {
            (to.len() == from.len()).then_some(())?;
            for (target, values) in to.iter_mut().zip(from) {
                target.extend(values);
            }
        }
    } else {
        paths.insert(pc, state);
    }
    Some(())
}

type Context = (Code, Option<ArmsId>);
type Subjects<'a> = dyn Fn(Option<ArmsId>, usize, Op) -> Option<Vec<Context>> + 'a;
type Forward = (ActionsId, ComponentUsesId);
type Call = (ArgsRange, Option<ArmsId>, Option<Forward>);

struct Body<'a, T> {
    code: &'a [u8],
    arm: Option<ArmsId>,
    paths: Paths<T>,
    returned: Values<T>,
    // A shared fill can have many callers. Resume with the unexplored
    // subjects and the alternatives already collected at this instruction.
    loading: Option<(Vec<Context>, Values<T>)>,
}

#[derive(Clone)]
enum Expression<T> {
    Concat(Values<T>, Values<T>),
    Transform(Stdlib, Values<T>),
}

#[derive(Default)]
struct Pass {
    seen: BTreeSet<usize>,
    repeated: BTreeSet<usize>,
    changed: bool,
    fold: bool,
    budget: usize,
}

enum Resume<T> {
    Load(Context, bool),
    Map(usize, State<T>),
}

/// Identical bytecode can read different enclosing items in different arms.
/// Only bodies without captured locals share their results across bindings.
pub struct ReturnedValues<'a, T> {
    plan: &'a Plan,
    subjects: &'a Subjects<'a>,
    owners: Vec<Option<ArmsId>>,
    writers: HashMap<SlotsId, Vec<ActionsId>>,
    calls: Vec<Vec<Call>>,
    scanned: BTreeSet<ActionsId>,
    stores: HashMap<Input, Values<T>>,
    cache: HashMap<(Context, bool, Vec<ComponentUsesId>), Option<Values<T>>>,
    expressions: Vec<Expression<T>>,
    records: Vec<Vec<Values<T>>>,
    lists: Vec<Values<T>>,
}

impl<'a, T: Scalar<'a>> ReturnedValues<'a, T> {
    /// `subjects` resolves a payload read in every lexical caller of its arm.
    /// A missing subject in any caller makes the binding unanalyzable.
    pub fn new(plan: &'a Plan, subjects: &'a Subjects<'a>) -> Self {
        let mut owners = vec![None; plan.bindings.len()];
        let mut calls = vec![Vec::new(); plan.actions.len()];
        for node in plan.nodes.iter() {
            for binding in node.bindings.iter() {
                owners[binding.0 as usize] = node.arm;
            }
            for h in node.handlers.iter().map(|id| plan.handler(id)) {
                let mut args = h.args;
                if plan.view_event_name(h).is_some() {
                    args.len = 0; // The event name stands in for a host payload.
                }
                calls[h.action.0 as usize].push((args, node.arm, None));
            }
        }
        for frame in plan.component_use_frames.iter() {
            let site = plan.component_use(frame.use_id);
            if let Some(def) = plan.def_frame(site.def) {
                for (prop, arg) in def.action_props.iter().zip(frame.action_args.iter()) {
                    let call = plan.component_use_action(arg);
                    let from = Some((prop, frame.use_id));
                    calls[call.target.0 as usize].push((call.curried, site.arm, from));
                }
            }
        }
        let mut writers = HashMap::<SlotsId, Vec<ActionsId>>::new();
        for (index, action) in plan.actions.iter().enumerate() {
            let id = ActionsId(index as u32);
            for write in action.writes.iter() {
                writers.entry(plan.write(write).slot).or_default().push(id);
            }
        }
        let mutations = plan.mutations.iter().map(|m| m.slot);
        for slot in mutations.chain(plan.locale).chain(plan.format) {
            writers.entry(slot).or_default();
        }
        Self {
            plan,
            subjects,
            owners,
            writers,
            calls,
            scanned: BTreeSet::new(),
            stores: HashMap::new(),
            cache: HashMap::new(),
            expressions: Vec::new(),
            records: Vec::new(),
            lists: Vec::new(),
        }
    }

    /// With folding disabled, report all reachable operands of string operations.
    pub fn binding(&mut self, id: BindingsId, fold: bool) -> Option<BTreeSet<T>> {
        let key = (self.plan.binding(id).expr, *self.owners.get(id.0 as usize)?);
        let values = self.scan(key, None, &[])?;
        let mut budget = bytecode::MAX_LIST_STEPS as usize;
        // A writer can transform its own previous result. Iterate until all
        // reachable operations have stopped contributing new alternatives.
        loop {
            let mut pass = Pass {
                budget,
                fold,
                ..Pass::default()
            };
            let out = self.expand(values.clone(), bytecode::MAX_VALUE_DEPTH, &mut pass)?;
            if !pass.changed {
                return Some(out);
            }
            budget = pass.budget;
        }
    }

    // Absence contributes no scalar. Unwrap can only return the payload.
    fn typed(&self, mut ty: TypesId) -> Option<Source<T>> {
        for _ in 0..=bytecode::MAX_VALUE_DEPTH {
            let row = self.plan.type_(ty);
            match row.kind {
                TypeKind::Option => ty = row.elem?,
                TypeKind::Number => return Some(Source::Scalar(T::NUMBER)),
                TypeKind::String => return Some(Source::Scalar(T::STRING)),
                TypeKind::List | TypeKind::Record => return Some(Source::Typed(ty)),
                _ => return Some(Source::Scalar(T::OTHER)),
            }
        }
        None
    }
    fn list(&mut self, items: Values<T>) -> Values<T> {
        let index = self.lists.len();
        self.lists.push(items);
        Values::from([Source::List(index)])
    }

    fn project(&self, values: &Values<T>, field: Option<usize>) -> Option<Values<T>> {
        let mut out = Values::new();
        for source in values.iter().cloned() {
            match source {
                Source::Record(i) => out.extend(self.records[i].get(field?)?.iter().cloned()),
                Source::List(i) => out.extend(self.lists[i].iter().cloned()),
                Source::Typed(ty) => {
                    let row = self.plan.type_(ty);
                    let ty = match field {
                        Some(i) => self.plan.field(row.fields.iter().nth(i)?).ty,
                        None => row.elem?,
                    };
                    out.insert(self.typed(ty)?);
                }
                Source::Alias(input, mut path) => {
                    (path.len() < bytecode::MAX_VALUE_DEPTH as usize).then_some(())?;
                    path.push(field);
                    out.insert(Source::Alias(input, path));
                }
                // Geometry is x, y, width, height, provisional, unavailable.
                Source::Geometry if field? < 4 => out.extend([Source::Scalar(T::NUMBER)]),
                _ => out.extend([Source::Scalar(T::OTHER)]),
            }
        }
        Some(out)
    }

    // Evaluate only the expressions that reach a result. Their inputs can include
    // projections from actions that have not been scanned yet.
    fn expression(&mut self, expr: Expression<T>) -> Values<T> {
        let input = Input::Expression(self.expressions.len());
        self.expressions.push(expr);
        Values::from([Source::Alias(input, Vec::new())])
    }

    fn call(&mut self, f: Stdlib, args: Vec<Values<T>>) -> Option<Values<T>> {
        let one = |v| Values::from([Source::Scalar(v)]);
        let first = args.first();
        let list = |s: &Source<T>| matches!(s, Source::List(_) | Source::Typed(_));
        Some(match f {
            Stdlib::First | Stdlib::At | Stdlib::Flat => self.project(first?, None)?,
            Stdlib::SortBy | Stdlib::ToString => first?.clone(),
            Stdlib::Split => {
                // A piece can retain the entire receiver. The separator contributes no text.
                let piece = self.expression(Expression::Transform(f, args.into_iter().next()?));
                self.list(piece)
            }
            Stdlib::Concat => args.into_iter().flatten().collect(),
            Stdlib::Slice if first?.iter().any(list) => first?.clone(),
            _ => match f.returns() {
                "Geometry" => Values::from([Source::Geometry]),
                "number" | "option<number>" => one(T::NUMBER),
                "list<number>" => self.list(one(T::NUMBER)),
                "list<string>" => self.list(one(T::STRING)),
                "string" | "option<string>" | "any" => {
                    let mut values: Values<T> = args.into_iter().flatten().collect();
                    if f == Stdlib::Join {
                        values.extend(self.project(&values, None)?);
                    }
                    self.expression(Expression::Transform(f, values))
                }
                _ => one(T::OTHER),
            },
        })
    }

    // A writer can read its own slot or another writer's result. Keep those
    // aliases symbolic until a binding reads the value, then follow each once.
    fn expand(&mut self, mut work: Values<T>, depth: u32, pass: &mut Pass) -> Option<BTreeSet<T>> {
        let mut seen = BTreeSet::new();
        let mut out = BTreeSet::new();
        while let Some(source) = work.pop_last() {
            let Source::Alias(input, path) = source else {
                out.insert(match source {
                    Source::EmptyLiteral => T::literal(""),
                    Source::Scalar(s) => s,
                    _ => T::OTHER,
                });
                continue;
            };
            if !seen.insert((input, path.clone())) {
                continue;
            }
            pass.budget = pass.budget.checked_sub(1)?;
            match input {
                Input::Slot(slot) => {
                    for id in self.writers.get(&slot)?.clone() {
                        if !self.scanned.contains(&id) {
                            self.writer(id, &mut pass.budget)?;
                            self.scanned.insert(id);
                        }
                    }
                }
                Input::Prop(def, index) if !self.stores.contains_key(&input) => {
                    let p = self.plan;
                    let mut args = Values::new();
                    for site in p.component_uses.iter().filter(|u| u.def == def) {
                        pass.budget = pass.budget.checked_sub(1)?;
                        let arg = site.args.iter().nth(index as usize)?;
                        args.extend(self.scan((p.arg(arg).expr, site.arm), None, &[])?);
                    }
                    self.stores.insert(input, args);
                }
                Input::Expression(i) if !pass.fold => {
                    match self.expressions[i].clone() {
                        Expression::Concat(a, b) => work.extend(a.into_iter().chain(b)),
                        Expression::Transform(_, args) => work.extend(args),
                    }
                    continue;
                }
                Input::Expression(i) if pass.seen.insert(i) => {
                    let depth = depth.checked_sub(1)?;
                    let mut result = Values::new();
                    match self.expressions[i].clone() {
                        Expression::Transform(f, args) => {
                            let args = self.expand(args, depth, pass)?;
                            result.insert(Source::Scalar(T::transform(f, args.into_iter())));
                        }
                        Expression::Concat(left, right) => {
                            let left = self.expand(left, depth, pass)?;
                            let right = self.expand(right, depth, pass)?;
                            let pairs = left.len().checked_mul(right.len())?;
                            pass.budget = pass.budget.checked_sub(pairs)?;
                            for a in left {
                                result.extend(right.iter().map(|&b| Source::Scalar(a.concat(b))));
                            }
                        }
                    }
                    let stored = self.stores.entry(input).or_default();
                    let before = stored.len();
                    stored.extend(result);
                    // Only a back edge could have observed a partial result.
                    pass.changed |= stored.len() != before && pass.repeated.contains(&i);
                }
                Input::Expression(i) => {
                    pass.repeated.insert(i);
                }
                Input::Prop(..) | Input::Alternatives(_) => {}
            }
            if let Some(stored) = self.stores.get(&input) {
                let mut projected = stored.clone();
                for field in path {
                    projected = self.project(&projected, field)?;
                }
                work.extend(projected);
            }
        }
        Some(out)
    }

    fn writer(&mut self, id: ActionsId, budget: &mut usize) -> Option<()> {
        let p = self.plan;
        let action = p.action(id);
        let mut args = Vec::new();
        for param in action.params.iter() {
            args.push(Values::from([self.typed(p.param(param).ty)?]));
        }
        if !args.is_empty() {
            self.arguments(id, &mut args, &mut Vec::new(), budget)?;
        }
        self.scan((action.body, None), Some(&args), &[]).map(drop)
    }

    // Follow the invocation backwards. Each caller supplies the leading arguments.
    // Only a path ending at an actual handler can supply values to this action.
    fn arguments(
        &mut self,
        id: ActionsId,
        args: &mut [Values<T>],
        frames: &mut Vec<ComponentUsesId>,
        budget: &mut usize,
    ) -> Option<bool> {
        let mut used = false;
        let action = id.0 as usize;
        for index in 0..self.calls.get(action)?.len() {
            let (range, arm, from) = self.calls[action][index];
            *budget = budget.checked_sub(1)?;
            if let Some((prop, site)) = from {
                (frames.len() < 16 && !frames.contains(&site)).then_some(())?;
                frames.push(site);
                let tail = args.get_mut(range.len as usize..)?;
                let called = self.arguments(prop, tail, frames, budget)?;
                frames.pop();
                if !called {
                    continue;
                }
            }
            used = true;
            for (arg, row) in args.iter_mut().zip(range.iter()) {
                arg.extend(self.scan((self.plan.arg(row).expr, arm), None, frames)?);
            }
        }
        Some(used)
    }

    fn scan(
        &mut self,
        (code, arm): Context,
        params: Option<&[Values<T>]>,
        frames: &[ComponentUsesId],
    ) -> Option<Values<T>> {
        let p = self.plan;
        let start = |code, arm, pc, locals| Body {
            code,
            arm,
            paths: BTreeMap::from([(pc, (Vec::new(), locals))]),
            returned: Values::new(),
            loading: None,
        };
        let mut body = start(p.code(code), arm, 0, Vec::new());
        let mut initial = false;
        let one = |v| Values::from([Source::Scalar(v)]);
        // A chain of settled derives can be much deeper than the value it produces.
        let mut callers = Vec::<(Body<'a, T>, Resume<T>)>::new();
        'scan: loop {
            // Forward jumps put every predecessor before its destination.
            let Some((pc, (mut stack, mut locals))) = body.paths.pop_first() else {
                let Some((mut parent, resume)) = callers.pop() else {
                    return Some(body.returned);
                };
                match resume {
                    Resume::Load(key, caller_initial) => {
                        // A derive may add just one more choice to a long chain.
                        // Keep its scalar alternatives shared until expansion.
                        use Source::{Alias, EmptyLiteral, Scalar};
                        let mut result = body.returned;
                        let scalar =
                            |s: &Source<T>| matches!(s, Scalar(_) | Alias(..) | EmptyLiteral);
                        if result.len() > 1 && result.iter().all(scalar) {
                            let input = Input::Alternatives(self.stores.len());
                            self.stores.insert(input, result);
                            result = Values::from([Source::Alias(input, Vec::new())]);
                        }
                        self.cache
                            .insert((key, initial, frames.to_vec()), Some(result));
                        initial = caller_initial;
                    }
                    Resume::Map(next, (mut stack, locals)) => {
                        stack.push(self.list(body.returned));
                        join(&mut parent.paths, next, (stack, locals))?;
                    }
                }
                body = parent;
                continue;
            };
            if pc == body.code.len() {
                // A map callback falls through to its end without a Return.
                body.returned.extend(stack.pop()?);
                continue;
            }
            let (mut loads, mut values) = body.loading.take().unwrap_or_default();
            let writing = params.is_some() && callers.is_empty();
            let mut r = Reader::new(body.code.get(pc..)?);
            let i = bytecode::decode(&mut r).ok()?;
            let arg = i.args[0] as usize;
            let mut next = pc + r.position();
            let mut replace = |n, v| {
                stack.truncate(stack.len().checked_sub(n)?);
                stack.push(one(v));
                Some(())
            };
            match i.op {
                // A suspended load has already resolved its callers.
                _ if !loads.is_empty() => {}
                Op::Return if writing => continue,
                Op::Return => {
                    body.returned.extend(stack.pop()?);
                    continue;
                }
                Op::Str => stack.push(match p.str(StrId(arg as u32)) {
                    "" => Values::from([Source::EmptyLiteral]),
                    text => one(T::literal(text)),
                }),
                Op::BindLocal => locals.push(stack.pop()?),
                Op::LoadLocal => stack.push(locals.get(arg)?.clone()),
                Op::DropLocal => drop(locals.pop()?),
                Op::Pop => drop(stack.pop()?),
                Op::Jump | Op::Filter => next = arg,
                Op::JumpIfFalse | Op::JumpIfNone => {
                    (arg > pc).then_some(())?;
                    if i.op == Op::JumpIfFalse {
                        stack.pop()?;
                    }
                    join(&mut body.paths, arg, (stack.clone(), locals.clone()))?;
                }
                Op::None => stack.push(Values::new()),
                Op::Some | Op::Unwrap => (!stack.is_empty()).then_some(())?,
                Op::Map => {
                    let items = self.project(&stack.pop()?, None)?;
                    let mut names = locals.clone();
                    names.extend([items, one(T::NUMBER)]);
                    let callback = start(body.code.get(..arg)?, body.arm, next, names);
                    callers.push((body, Resume::Map(arg, (stack, locals))));
                    body = callback;
                    continue;
                }
                Op::LoadDerive => {
                    let d = p.derives.get(arg)?;
                    if p.type_(d.ty).kind == TypeKind::Number {
                        stack.push(one(T::NUMBER));
                    } else if let Some((def, index)) =
                        d.unsettled.then(|| p.component_prop(arg as u32)).flatten()
                    {
                        let fallback = self.typed(d.ty)?;
                        let mut sites = frames.iter().map(|&id| p.component_use(id));
                        if let Some(site) = sites.find(|u| u.def == def) {
                            let arg = site.args.iter().nth(index as usize)?;
                            loads.push((p.arg(arg).expr, site.arm));
                            values.insert(fallback);
                        } else {
                            let prop = Source::Alias(Input::Prop(def, index), Vec::new());
                            stack.push(Values::from([fallback, prop]));
                        }
                    } else {
                        loads.push((d.body, d.owner));
                    }
                }
                Op::Concat => {
                    let right = stack.pop()?;
                    let left = stack.pop()?;
                    let empty = |v: &Values<T>| v.len() == 1 && v.contains(&Source::EmptyLiteral);
                    stack.push(match (empty(&left), empty(&right)) {
                        (true, _) => right,
                        (_, true) => left,
                        _ => self.expression(Expression::Concat(left, right)),
                    });
                }
                Op::Call => {
                    let f = Stdlib::from_wire(arg as u8)?;
                    let args = stack.split_off(stack.len().checked_sub(f.arity())?);
                    stack.push(self.call(f, args)?);
                }
                Op::Record => {
                    let n = p.types.get(arg)?.fields.len as usize;
                    let fields = stack.split_off(stack.len().checked_sub(n)?);
                    stack.push(Values::from([Source::Record(self.records.len())]));
                    self.records.push(fields);
                }
                Op::List => {
                    let items = stack.drain(stack.len().checked_sub(arg)?..);
                    let list = self.list(items.flatten().collect());
                    stack.push(list);
                }
                Op::Field => {
                    let values = stack.pop()?;
                    stack.push(self.project(&values, Some(arg))?);
                }
                Op::LoadSlot => {
                    let slot = p.slots.get(arg)?;
                    let id = SlotsId(arg as u32);
                    let ty = p.type_(slot.ty).kind;
                    if p.router == Some(id)
                        || slot.init.len == 0
                        || matches!(ty, TypeKind::Number | TypeKind::Bool | TypeKind::Unit)
                    {
                        stack.push(Values::from([self.typed(slot.ty)?]));
                    } else {
                        loads.push((slot.init, slot.owner));
                        // A restored or written value can differ from the initializer.
                        let writers = self.writers.get(&id);
                        let written = writers.is_some() && !initial;
                        let restored = slot.persist || p.surface == "terminal";
                        if restored || written || writers.is_some_and(Vec::is_empty) {
                            values.insert(self.typed(slot.ty)?);
                        }
                        if written {
                            values.insert(Source::Alias(Input::Slot(id), Vec::new()));
                        }
                    }
                }
                Op::LoadResource => {
                    stack.push(Values::from([self.typed(p.resources.get(arg)?.ty)?]))
                }
                Op::LoadItem | Op::LoadBound => {
                    loads = (self.subjects)(body.arm, arg, i.op)?;
                    loads.last()?;
                }
                Op::NativeProps => replace(2 * arg, T::OTHER)?,
                Op::Neg => replace(1, T::NUMBER)?,
                Op::Not => replace(1, T::OTHER)?,
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => replace(2, T::NUMBER)?,
                Op::Eq | Op::Ne | Op::Ge | Op::Gt | Op::Le | Op::Lt => replace(2, T::OTHER)?,
                Op::Number | Op::LoadIndex => replace(0, T::NUMBER)?,
                Op::Bool
                | Op::Unit
                | Op::PendingResource
                | Op::PendingMutation
                | Op::FailedResource
                | Op::FailedMutation
                | Op::HasMoreResource
                | Op::CappedResource
                | Op::PendingMoreResource
                | Op::FailedMoreResource
                | Op::CurrentResource
                | Op::FailureResource
                | Op::FailureMoreResource
                | Op::FailureMutation => replace(0, T::OTHER)?,
                Op::LoadParam => stack.push(match params {
                    Some(args) => args.get(arg)?.clone(),
                    None => one(T::OTHER),
                }),
                Op::StoreSlot if writing => {
                    let slot = Input::Slot(SlotsId(arg as u32));
                    self.stores.entry(slot).or_default().extend(stack.pop()?);
                }
                Op::Command | Op::Send if writing => {
                    let count = i.args[if i.op == Op::Command { 1 } else { 2 }] as usize;
                    stack.truncate(stack.len().checked_sub(count)?);
                }
                Op::Refresh | Op::MoreResource | Op::RetryResource => writing.then_some(())?,
                Op::StoreSlot | Op::Command | Op::Send => return None,
            }
            (next > pc).then_some(())?;
            if !loads.is_empty() {
                while let Some(&key) = loads.last() {
                    // Only root initializers run before every action.
                    let child_initial = initial || i.op == Op::LoadSlot && key.1.is_none();
                    let scope = (key, child_initial, frames.to_vec());
                    let Some(cached) = self.cache.get(&scope) else {
                        // Retry the load after the dependency completes. A second
                        // visit to an unfinished dependency is a cycle.
                        self.cache.insert(scope, None);
                        body.paths.insert(pc, (stack, locals));
                        body.loading = Some((loads, values));
                        callers.push((body, Resume::Load(key, initial)));
                        initial = child_initial;
                        body = start(p.code(key.0), key.1, 0, Vec::new());
                        continue 'scan;
                    };
                    values.extend(cached.as_ref()?.iter().cloned());
                    loads.pop();
                }
                // An empty initializer does not make a state read a literal delimiter.
                if i.op == Op::LoadSlot && values.remove(&Source::EmptyLiteral) {
                    values.insert(Source::Scalar(T::literal("")));
                }
                stack.push(if i.op == Op::LoadItem {
                    self.project(&values, None)?
                } else {
                    values
                });
            }
            join(&mut body.paths, next, (stack, locals))?;
        }
    }
}

#[cfg(test)]
mod tests;
