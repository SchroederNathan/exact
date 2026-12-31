//! Sharing a body changes its storage. Every use still pays the inline work budget.
use super::{
    compile_value, err, Asm, BinOp, Expr, FnBudget, LowerError, Lowerer, Ref, Scope, Span, Ty,
    UnOp, MAX_FN_DEPTH, MAX_FN_EXPANSIONS, MAX_FN_STEPS,
};
use crate::sites::carries;
use contract_syntax::{Component, File, FnDecl, Node};
use contract_types::Shapes;
use exact_plan::{reads_only_arguments, FunctionForm, FunctionsId};
use std::collections::HashMap;

/// A `fn` with one body in the plan.
#[derive(Clone, Copy)]
pub(crate) struct Shared {
    form: FunctionForm,
    /// The row and what its expansion costs, once a call has compiled it.
    row: Option<(FunctionsId, Cost)>,
}

/// What one call of a shared `fn` adds to the expansion that it is part of.
#[derive(Clone, Copy)]
struct Cost {
    steps: u32,
    /// The calls inside its body, at every level.
    calls: u32,
    /// The most of them that are inside one another.
    depth: usize,
}

// Size of the inline arithmetic, excluding arguments and their bindings.
fn arithmetic_bytes(f: &FnDecl, shapes: &Shapes) -> Option<usize> {
    let (params, ret) = shapes.fns.get(&f.name)?;
    if params.is_empty()
        || params.len() > u16::MAX as usize
        || params.iter().chain([ret]).any(|t| *t != Ty::Number)
    {
        return None;
    }
    let mut bytes = 0;
    for expr in f.body.walk() {
        bytes += match expr {
            Expr::Number(..) => 9,
            Expr::Ident(name, _) if f.params.iter().any(|p| p.name == *name) => 3,
            Expr::Unary(UnOp::Neg, ..)
            | Expr::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem, ..) => 1,
            _ => return None,
        };
    }
    Some(bytes)
}

/// What a call of a `fn` adds to a body where it is written out.
#[derive(Default)]
struct Inline<'a> {
    /// The bytes of its own instructions and of every `fn` it calls.
    bytes: usize,
    calls: Vec<&'a str>,
}

/// The `fn`s that leave a number or a boolean and read nothing beside their parameters, each
/// after the ones it calls. A host can look for the text that an expression can leave, so a
/// `fn` of text stays where it is called.
struct General<'a> {
    fns: HashMap<&'a str, &'a FnDecl>,
    shapes: &'a Shapes,
    /// The size of each `fn` seen, or none if a part of it has to stay in the caller's body.
    seen: HashMap<&'a str, Option<Inline<'a>>>,
    order: Vec<&'a str>,
}

impl<'a> General<'a> {
    fn visit(&mut self, name: &'a str) -> Option<usize> {
        if !self.seen.contains_key(name) {
            // A `fn` inside its own body finds no size here.
            self.seen.insert(name, None);
            let inline = self.inline(self.fns[name]);
            self.seen.insert(name, inline);
            self.order.push(name);
        }
        Some(self.seen[name].as_ref()?.bytes)
    }

    fn inline(&mut self, f: &'a FnDecl) -> Option<Inline<'a>> {
        // A target can refuse a field of an event in one action and take it in another, so each
        // action that reads one has to be seen.
        let (params, _) = &self.shapes.fns[&f.name];
        if (params.iter()).any(|ty| EVENTS.iter().any(|e| carries(e, ty, self.shapes))) {
            return None;
        }
        let mut inline = Inline::default();
        for expr in f.body.walk() {
            let bytes = match expr {
                Expr::Number(..) => 9,
                Expr::Str(..) => 5,
                Expr::Bool(..) => 2,
                Expr::None(..) | Expr::Some(..) | Expr::Unary(..) => 1,
                // The caller's body reads file `data` from a derive.
                Expr::Ident(name, _) if self.shapes.data(name).is_some() => return None,
                Expr::Ident(..) | Expr::Member(..) => 3,
                Expr::Binary(BinOp::And | BinOp::Or, ..) => 12,
                Expr::Binary(..) => 1,
                Expr::Ternary(..) => 10,
                Expr::Match { .. } => 14,
                Expr::Template(parts, _) => parts.len() * 6,
                Expr::Call(name, args, _) => match self.fns.get_key_value(name.as_str()) {
                    Some((&name, _)) => {
                        let bytes = self.visit(name)?;
                        inline.calls.push(name);
                        bytes.saturating_add(args.len() * 2)
                    }
                    None => {
                        contract_types::resolve_stdlib(name)
                            .filter(|&f| reads_only_arguments(f))?;
                        2
                    }
                },
                _ => return None,
            };
            inline.bytes = inline.bytes.saturating_add(bytes);
        }
        Some(inline)
    }

    /// The `fn`s to compile once, by how often the program calls each. Take a caller before
    /// the `fn`s it calls: a shared caller holds their calls once.
    fn shared(
        &mut self,
        mut calls: HashMap<&'a str, usize>,
    ) -> impl Iterator<Item = (String, FunctionForm)> + '_ {
        let names: Vec<_> = self.fns.keys().copied().collect();
        for name in names {
            self.visit(name);
        }
        let mut chosen = Vec::new();
        for name in self.order.iter().rev() {
            let Some(inline) = &self.seen[name] else {
                continue;
            };
            let mut uses = calls.get(name).copied().unwrap_or(0);
            let (params, ret) = &self.shapes.fns[*name];
            let form = match ret {
                Ty::Number => Some(FunctionForm::Number),
                Ty::Bool => Some(FunctionForm::Bool),
                _ => None,
            };
            let form = form.filter(|_| (1..=usize::from(u16::MAX)).contains(&params.len()));
            let saving = inline.bytes.saturating_sub(5 + 3 * params.len());
            if let Some(form) = form {
                if uses.saturating_sub(1).saturating_mul(saving) >= LEAST_SAVING {
                    chosen.push((name.to_string(), form));
                    uses = 1;
                }
            }
            for callee in &inline.calls {
                let count = calls.entry(callee).or_default();
                *count = count.saturating_add(uses);
            }
        }
        chosen.into_iter()
    }
}

const EVENTS: [&str; 5] = [
    "ClipboardEvent",
    "FocusEvent",
    "KeyboardEvent",
    "MouseEvent",
    "PointerEvent",
];

/// The bytes that a body on evaluator steps has to save. Its call is slower than the code it
/// replaces, and a host that lacks the table has to be built again.
const LEAST_SAVING: usize = 4096;

impl FnBudget {
    pub(crate) fn new(
        file: &File,
        root: &Component,
        compiled: Option<&crate::components::Prepared>,
        shapes: &Shapes,
        native: bool,
    ) -> Self {
        // EXCL readers admit only the collection body tables.
        if !file.collections().is_empty() || file.fns.is_empty() {
            return Self::default();
        }
        // Count a retained component once per emitted body, regardless of its use count.
        let mut bodies = vec![root];
        if let Some(prep) = compiled {
            let called: HashMap<_, _> = prep.called.iter().map(|c| (&c.name, c)).collect();
            bodies.extend(prep.defs.keys().map(|(name, _)| called[name]));
        }
        let fns: HashMap<_, _> = file.fns.iter().map(|f| (f.name.as_str(), f)).collect();
        let mut calls = HashMap::new();
        for e in contract_types::routes::component_expressions(bodies.iter().copied()) {
            if let Expr::Call(name, _, _) = e {
                if let Some((&name, _)) = fns.get_key_value(name.as_str()) {
                    *calls.entry(name).or_insert(0usize) += 1;
                }
            }
        }
        let mut budget = Self::default();
        let mut share = |name: String, form| {
            let row = None;
            budget.shared.entry(name).or_insert(Shared { form, row });
        };
        for (&name, f) in &fns {
            let Some(bytes) = arithmetic_bytes(f, shapes) else {
                continue;
            };
            // A forwarded argument can cost a LoadLocal where inlining reused the local.
            let saving = bytes.saturating_sub(5 + 3 * f.params.len());
            // Budget for the whole extension even when another table already
            // pays for the 17-byte header. Directory, digest, row and Return
            // cost another 4 + 9 + 11 + 1 bytes.
            let count = calls.get(name).copied().unwrap_or(0);
            if count.saturating_mul(saving) > bytes + 42 {
                share(name.to_owned(), FunctionForm::Arithmetic);
            }
        }
        // A page prints each repeated `fn` as one function already.
        if native {
            // A call in a style, an attribute or a start value stays written out.
            let nodes = bodies.iter().flat_map(|c| Node::walk(&c.view));
            let attrs = nodes.flat_map(|node| match node {
                Node::Element { attrs, .. }
                | Node::WithStyle { attrs, .. }
                | Node::Section { attrs, .. } => attrs.as_slice(),
                _ => &[],
            });
            let states = bodies.iter().flat_map(|c| &c.states);
            let fixed = attrs.map(|a| &a.value).chain(states.map(|s| &s.expr));
            for e in fixed.flat_map(Expr::walk) {
                if let Expr::Call(name, ..) = e {
                    if let Some(count) = calls.get_mut(name.as_str()) {
                        *count -= 1;
                    }
                }
            }
            let mut general = General {
                fns,
                shapes,
                seen: HashMap::new(),
                order: Vec::new(),
            };
            for (name, form) in general.shared(calls) {
                share(name, form);
            }
        }
        budget
    }

    /// Whether a call of `name` here runs one body.
    pub(super) fn shares(&self, name: &str) -> bool {
        (self.shared.get(name)).is_some_and(|f| f.form == FunctionForm::Arithmetic || self.general)
    }

    /// Count one more call of `name`, inside the `fn`s that are being expanded.
    pub(super) fn enter(&mut self, name: &str, span: Span) -> Result<(), LowerError> {
        if self.chain.is_empty() {
            self.expansions = 0;
            self.steps = 0;
            self.spent.clear();
        }
        self.chain.push(name.to_owned());
        if let Err(error) = self.nest(1, 0, span) {
            self.chain.pop();
            return Err(error);
        }
        self.spent.entry(name.to_owned()).or_default().1 += 1;
        Ok(())
    }

    /// Count `calls`, of which up to `depth` are inside one another in the innermost `fn`.
    fn nest(&mut self, calls: u32, depth: usize, span: Span) -> Result<(), LowerError> {
        let level = self.chain.len() + depth;
        if level > MAX_FN_DEPTH + 1 {
            let (chain, largest) = self.spenders();
            return err(
                "lower-fn-depth",
                format!("{chain} calls go more than {MAX_FN_DEPTH} deep. The most steps so far: {largest}. Give a value that several places read its own `derive`, and move a long calculation to `app.ts` behind a `resource`"),
                span,
            );
        }
        if calls > MAX_FN_EXPANSIONS - self.expansions {
            return self.too_large(&format!("{MAX_FN_EXPANSIONS} calls"), span);
        }
        self.deepest = self.deepest.max(level);
        self.expansions += calls;
        Ok(())
    }

    pub(super) fn charge(&mut self, steps: u32, span: Span) -> Result<(), LowerError> {
        if steps > MAX_FN_STEPS - self.steps {
            return self.too_large(&format!("{MAX_FN_STEPS} steps"), span);
        }
        self.steps += steps;
        let innermost = self.chain.last().and_then(|name| self.spent.get_mut(name));
        innermost.expect("a charge is inside a `fn`").0 += steps;
        Ok(())
    }

    fn too_large(&self, limit: &str, span: Span) -> Result<(), LowerError> {
        let (chain, largest) = self.spenders();
        err(
            "lower-fn-size",
            format!("{chain} expands past {limit}. The most steps so far: {largest}. Give a value that several places read its own `derive`, and move a long calculation to `app.ts` behind a `resource`"),
            span,
        )
    }

    /// The calls that led here, and the three `fn`s with the most steps of their own.
    fn spenders(&self) -> (String, String) {
        let mut spent: Vec<_> = self.spent.iter().collect();
        spent.sort_by_key(|(_, (steps, _))| std::cmp::Reverse(*steps));
        let largest: Vec<_> = spent
            .iter()
            .take(3)
            .map(|(name, (steps, calls))| {
                let s = if *calls == 1 { "" } else { "s" };
                format!("`{name}` {steps} in {calls} call{s}")
            })
            .collect();
        (
            format!("`{}`", self.chain.join("` → `")),
            largest.join(", "),
        )
    }
}

impl Lowerer<'_> {
    /// Compile a body that can call a general `fn` compiled once: an action, a derive, a
    /// component's argument, the subject of a region or text. Admission reads the instructions
    /// of a style or an attribute, so a call there stays written out. A plan with the call in
    /// such a place is refused (`Plan::validate_functions_in`).
    pub(crate) fn sharing_general<T>(&mut self, compile: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.fn_budget.general, true);
        let made = compile(self);
        self.fn_budget.general = outer;
        made
    }
}

/// Where a body reads a parameter that holds `ty`.
pub(super) fn read_at(at: &Ref, ty: &Ty) -> (exact_plan::Opcode, u16, exact_plan::TypeKind) {
    let (op, id) = match at {
        Ref::Param(id) => (exact_plan::Opcode::LoadParam, *id),
        Ref::Local(id) => (exact_plan::Opcode::LoadLocal, *id),
        _ => unreachable!("an argument is a local or an action's parameter"),
    };
    (op, id as u16, kind(ty))
}

pub(super) fn kind(ty: &Ty) -> exact_plan::TypeKind {
    use contract_syntax::IdCarrier;
    use exact_plan::TypeKind;
    match ty {
        Ty::Number | Ty::Id(_, IdCarrier::Number) => TypeKind::Number,
        Ty::String | Ty::Enum(_) | Ty::Id(_, IdCarrier::String) => TypeKind::String,
        Ty::Bool => TypeKind::Bool,
        Ty::Option(_) => TypeKind::Option,
        Ty::List(_) | Ty::BoundedList(..) => TypeKind::List,
        _ => TypeKind::Record,
    }
}

pub(super) fn call(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    (f, body): (&FnDecl, &Expr),
    span: Span,
) -> Result<Ty, LowerError> {
    let Shared { form, row } = l.fn_budget.shared[&f.name];
    let id = if let Some((id, cost)) = row {
        l.fn_budget.nest(cost.calls, cost.depth, span)?;
        l.fn_budget.charge(cost.steps, span)?;
        id
    } else {
        let types = l.types.shapes.fns[&f.name].0.iter();
        let params = (f.params.iter().zip(types).enumerate())
            .map(|(i, (p, ty))| (p.name.clone(), Ref::Local(i as u32), ty.clone()))
            .collect();
        let mut scope = Scope::default();
        scope.push(params);
        let arity = f.params.len() as u16;
        let mut asm = Asm::new();
        let (steps, calls) = (l.fn_budget.steps, l.fn_budget.expansions);
        let level = l.fn_budget.chain.len();
        let outer = std::mem::replace(&mut l.fn_budget.deepest, level);
        let mut locals = arity;
        compile_value(l, &mut asm, body, &scope, &mut locals, false)?;
        let code = l.b.code(asm);
        let id = l.b.function(form, arity, code);
        let cost = Cost {
            steps: l.fn_budget.steps - steps,
            calls: l.fn_budget.expansions - calls,
            depth: l.fn_budget.deepest - level,
        };
        l.fn_budget.deepest = l.fn_budget.deepest.max(outer);
        let row = Some((id, cost));
        l.fn_budget
            .shared
            .insert(f.name.clone(), Shared { form, row });
        id
    };
    asm.call_fn(id);
    Ok(l.types.shapes.fns[&f.name].1.clone())
}

/// Whether the app can read the HTML of a paste: some value's `html`, or an event that it sends to
/// a source, whole or inside another value. A host reads the clipboard's HTML only where the plan's `ClipboardEvent` has the
/// field.
pub(crate) fn reads_paste_html(file: &File, types: &contract_types::Types) -> bool {
    let components = file.components.iter().chain(&file.members);
    contract_types::routes::component_expressions(components)
        .chain(file.fns.iter().flat_map(|f| f.body.walk()))
        .any(|e| matches!(e, Expr::Member(_, field, _) if field == "html"))
        || (types.components.iter().flat_map(|c| c.sources.values()))
            .flat_map(|(params, _)| params)
            .any(|ty| carries("ClipboardEvent", ty, &types.shapes))
}
