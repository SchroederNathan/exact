//! Compiled-once Contract `fn` bodies: what a `CallFn` may run.
#[cfg(exact_functions)]
use crate::{bytecode, code_pool, BindingKind, FunctionsRow, Opcode, PlanError, Stdlib, TypeKind};
use crate::{Code, Plan};

/// How a call runs a function's body, and what it leaves.
#[cfg(exact_functions)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FunctionForm {
    /// Number operators on number parameters, which the call runs itself.
    Arithmetic,
    /// Evaluator steps that leave a number.
    Number,
    /// Evaluator steps that leave a bool.
    Bool,
}

#[cfg(exact_functions)]
impl FunctionsRow {
    /// The row's form. A decoded plan holds no other value.
    pub fn form(&self) -> FunctionForm {
        match self.form {
            0 => FunctionForm::Arithmetic,
            1 => FunctionForm::Number,
            _ => FunctionForm::Bool,
        }
    }
}

#[cfg(exact_functions)]
impl FunctionForm {
    /// The kind of the value that a call leaves.
    pub fn result(self) -> TypeKind {
        match self {
            Self::Arithmetic | Self::Number => TypeKind::Number,
            Self::Bool => TypeKind::Bool,
        }
    }
}

impl Plan {
    /// Visit all code, including arithmetic interpreted directly by the call handler.
    #[inline]
    pub fn each_code(&self, f: &mut dyn FnMut(Code)) {
        self.each_step_body(f);
        #[cfg(exact_functions)]
        for row in &self.functions {
            if row.form() == FunctionForm::Arithmetic {
                f(row.body);
            }
        }
    }

    /// The function bodies that run on evaluator steps.
    #[inline]
    pub(crate) fn each_general_function(&self, _f: &mut dyn FnMut(Code)) {
        #[cfg(exact_functions)]
        for row in &self.functions {
            if row.form() != FunctionForm::Arithmetic {
                _f(row.body);
            }
        }
    }

    #[cfg(exact_functions)]
    pub(crate) fn validate_functions_in(
        &self,
        code: &mut code_pool::CodeReader<'_>,
    ) -> Result<(), PlanError> {
        let mut nested = alloc::vec::Vec::with_capacity(self.functions.len());
        for (i, row) in self.functions.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "functions",
                row: i as u32,
                field,
            };
            if row.form > FunctionForm::Bool as u8 {
                return Err(bad("form"));
            }
            if row.arity == 0 {
                return Err(bad("arity"));
            }
            let bytes = code.get(row.body).ok_or(bad("body"))?;
            let made = if row.form() == FunctionForm::Arithmetic {
                arithmetic(row, &bytes).map(|()| Nested::default())
            } else {
                closed(&nested, &bytes)
            };
            nested.push(made.ok_or(bad("body"))?);
        }
        if (self.functions.iter()).all(|row| row.form() == FunctionForm::Arithmetic) {
            return Ok(());
        }
        // Admission reads the instructions of a style, of an attribute and of the start value of
        // a state that one reads, so a call there has to be written out.
        let mut written_out = |table, row, field, body| {
            let bytes = code.get(body);
            let general = |op: bytecode::Instruction| {
                op.op == Opcode::CallFn
                    && (self.functions.get(op.args[0] as usize))
                        .is_none_or(|f| f.form() != FunctionForm::Arithmetic)
            };
            let valid = bytes.is_some_and(|bytes| {
                bytecode::instructions(&bytes).all(|op| op.is_ok_and(|op| !general(op)))
            });
            let bad = PlanError::BadReference { table, row, field };
            valid.then_some(()).ok_or(bad)
        };
        for (row, b) in self.bindings.iter().enumerate() {
            if b.kind != BindingKind::Prop || b.id != crate::collection::TEXT_PROP {
                written_out("bindings", row as u32, "expr", b.expr)?;
            }
        }
        for (row, slot) in self.slots.iter().enumerate() {
            written_out("slots", row as u32, "init", slot.init)?;
        }
        Ok(())
    }
}

/// Numbers, argument loads and the number operators, ending in one `Return`. The body
/// makes no call, jump or callback, so a call costs what the expression it replaces
/// costs, and no host needs more than the opcodes it lists.
#[cfg(exact_functions)]
fn arithmetic(row: &FunctionsRow, bytes: &[u8]) -> Option<()> {
    let (mut depth, mut returned) = (0usize, false);
    let mut ops = bytecode::instructions(bytes).peekable();
    while let Some(op) = ops.next() {
        let op = op.ok()?;
        let (pops, pushes) = match op.op {
            Opcode::Number if op.number.is_finite() => (0, 1),
            Opcode::LoadLocal if op.args[0] < u64::from(row.arity) => (0, 1),
            Opcode::Neg => (1, 1),
            Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Rem => (2, 1),
            Opcode::Return if ops.peek().is_none() && depth == 1 => (1, 0),
            _ => return None,
        };
        returned = op.op == Opcode::Return;
        depth = depth.checked_sub(pops)? + pushes;
    }
    returned.then_some(())
}

/// The most function calls inside one another. The compiler refuses a longer chain.
#[cfg(exact_functions)]
pub const MAX_FUNCTION_DEPTH: usize = 33;

/// The calls of other functions that a call of one row leads to.
#[cfg(exact_functions)]
#[derive(Clone, Copy, Default)]
struct Nested {
    calls: u32,
    /// The most of them that are inside one another.
    depth: usize,
}

/// The most calls of other functions that one call can lead to. The compiler refuses more in
/// an expansion.
#[cfg(exact_functions)]
const MAX_CALLS: u32 = 4096;

/// The calls that a body leads to, or none unless it reads nothing beside its locals.
/// `rows` holds the earlier rows, the only ones it can call, so no chain of calls comes
/// back to it.
#[cfg(exact_functions)]
fn closed(rows: &[Nested], bytes: &[u8]) -> Option<Nested> {
    use Opcode::*;
    let mut made = Nested::default();
    for op in bytecode::instructions(bytes) {
        let op = op.ok()?;
        match op.op {
            CallFn => {
                let callee = rows.get(op.args[0] as usize)?;
                made.calls = made.calls.saturating_add(1 + callee.calls);
                made.depth = made.depth.max(1 + callee.depth);
            }
            Call => {
                Stdlib::from_wire(op.args[0] as u8).filter(|&f| reads_only_arguments(f))?;
            }
            Number | Bool | Str | None | Some | Unit | Field | Record | List | Add | Concat
            | Sub | Mul | Div | Rem | Neg | Eq | Ne | Lt | Le | Gt | Ge | Not | Jump
            | JumpIfFalse | JumpIfNone | Unwrap | Pop | BindLocal | DropLocal | LoadLocal
            | Return => {}
            _ => return Option::None,
        }
    }
    (made.calls <= MAX_CALLS && made.depth < MAX_FUNCTION_DEPTH).then_some(made)
}

/// Whether a function body can call `f`: it answers from its arguments alone and needs no
/// row that the compiler adds for the call.
#[cfg(exact_functions)]
pub fn reads_only_arguments(f: Stdlib) -> bool {
    use Stdlib::*;
    matches!(
        f,
        Range
            | Slice
            | Concat
            | Flat
            | Includes
            | IndexOf
            | Sum
            | Length
            | First
            | At
            | Min
            | Max
            | Floor
            | Round
            | Ceil
            | Sqrt
            | Cbrt
            | Exp
            | Log
            | Pow
            | Sin
            | Cos
            | Atan2
            | IsEmpty
            | ParseNumber
            | ToString
            | ToFixed
            | ToLowerCase
            | ToUpperCase
            | Trim
            | StartsWith
            | EndsWith
            | ReplaceAll
            | Split
            | Join
    )
}
