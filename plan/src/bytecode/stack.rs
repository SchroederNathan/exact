//! Static bytecode operands for checking calls and joining expression results.
//! No signature strings or evaluated values are needed at run time.

use crate::{Opcode, Plan, Stdlib, TypeKind as Kind, TypesId};
use alloc::vec::Vec;
use Detail::{Empty, Failure, Nested, Plain, Scalar, Typed};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

/// An operand's outer kind and the type information needed by its consumer.
pub type Operand = (Kind, Detail);

/// A refinement of a scalar or record, or the payload of a list or option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// The outer kind alone is known.
    Plain,
    /// An empty list or absent option is compatible with any payload.
    Empty,
    /// An inline failure record can occur without a corresponding type row.
    Failure,
    /// A primitive payload.
    Scalar(Kind),
    /// A declared record, string enum or nested payload.
    Typed(TypesId),
    /// The index of a computed payload in the current [`StackTypes`].
    Nested(usize),
}

/// The payload of a list or option whose element has a declared type.
pub fn item(p: &Plan, ty: TypesId) -> Detail {
    match p.type_(ty).kind {
        kind @ (Bool | Number | String) => Scalar(kind),
        _ => Typed(ty),
    }
}

/// The shape a declared value must supply to a bytecode operation.
pub fn declared(p: &Plan, ty: TypesId) -> Operand {
    let row = p.type_(ty);
    let detail = match row.kind {
        Record => Typed(ty),
        _ => row.elem.map_or(Plain, |id| item(p, id)),
    };
    (row.kind, detail)
}

/// A callback or a match can produce nested types absent from the plan's
/// type table. The reader bounds how many layers it compares at a join.
#[derive(Default)]
pub struct StackTypes<const DEPTH: usize> {
    nested: Vec<Operand>,
}

impl<const DEPTH: usize> StackTypes<DEPTH> {
    /// Capture an operand as the payload of a computed list or option.
    pub fn payload(&mut self, value: Operand) -> Detail {
        match value {
            (List | Optional, _) => {
                self.nested.push(value);
                Nested(self.nested.len() - 1)
            }
            (Record, detail) => detail,
            (kind, _) => Scalar(kind),
        }
    }

    /// Recover the element of a list or the value of a present option.
    pub fn element(&self, p: &Plan, detail: Detail) -> Option<Operand> {
        Some(match detail {
            Nested(i) => *self.nested.get(i)?,
            Failure => (Record, Failure),
            Typed(ty) => declared(p, ty),
            Scalar(kind) => (kind, Plain),
            _ => return None,
        })
    }

    /// Find a common shape for two results, retaining nominal record types.
    pub fn combine(&self, p: &Plan, a: Operand, b: Operand) -> Option<Operand> {
        let (mut x, mut y) = (a, b);
        for _ in 0..DEPTH {
            if x == y {
                return Some(a);
            }
            (x.0 == y.0).then_some(())?;
            match (x.0, x.1, y.1) {
                (String, _, _) => return Some((String, Plain)),
                (Record, Failure, Typed(ty)) | (Record, Typed(ty), Failure) => {
                    return p.is_failure_record(ty).then_some(a)
                }
                (List | Optional, Empty, _) => return Some(b),
                (List | Optional, _, Empty) => return Some(a),
                (List | Optional, ..) => {
                    x = self.element(p, x.1)?;
                    y = self.element(p, y.1)?;
                }
                _ => return None,
            }
        }
        None
    }

    /// Join the operands at a branch target. Discard the result on failure.
    pub fn join(&self, p: &Plan, stack: &mut [Operand], incoming: &[Operand]) -> Option<()> {
        (stack.len() == incoming.len()).then_some(())?;
        for (value, &other) in stack.iter_mut().zip(incoming) {
            *value = self.combine(p, *value, other)?;
        }
        Some(())
    }

    /// Check a list, record or option constructor before consuming its operands.
    pub fn construct(
        &mut self,
        p: &Plan,
        op: Opcode,
        arg: u64,
        stack: &mut Vec<Operand>,
    ) -> Option<Operand> {
        let inputs = |count| stack.get(stack.len().checked_sub(count)?..);
        let (count, value) = match op {
            Opcode::None => (0, (Optional, Empty)),
            Opcode::Some => (1, (Optional, self.payload(*stack.last()?))),
            Opcode::Record => {
                let ty = TypesId(u32::try_from(arg).ok()?);
                let row = p.types.get(ty.0 as usize)?;
                (row.kind == Record).then_some(())?;
                let n = row.fields.len as usize;
                for (&input, field) in inputs(n)?.iter().zip(row.fields.iter()) {
                    self.combine(p, input, declared(p, p.field(field).ty))?;
                }
                (n, (Record, Typed(ty)))
            }
            Opcode::List => {
                let n = usize::try_from(arg).ok()?;
                let mut items = inputs(n)?.iter().copied();
                let detail = match items.next() {
                    Some(first) => {
                        self.payload(items.try_fold(first, |a, b| self.combine(p, a, b))?)
                    }
                    None => Empty,
                };
                (n, (List, detail))
            }
            _ => return None,
        };
        stack.truncate(stack.len() - count);
        Some(value)
    }

    /// Check argument shapes in wire order. Only a successful call consumes
    /// stack entries. The evaluator checks value constraints such as lengths.
    pub fn call(&self, p: &Plan, call: Stdlib, stack: &mut Vec<Operand>) -> Option<Operand> {
        use Stdlib::*;
        let mut args = stack.iter().rev().copied();
        let mut take = |kind| args.next().filter(|v| v.0 == kind).map(|v| v.1);
        let result = match call {
            First => (Optional, take(List)?),
            At => {
                take(Number)?;
                (Optional, take(List)?)
            }
            Slice => {
                take(Number)?;
                take(Number)?;
                match args.next()? {
                    (String, _) => (String, Plain),
                    list @ (List, _) => list,
                    _ => return None,
                }
            }
            SortBy => {
                take(Bool)?;
                matches!(take(List)?, Scalar(String | Number) | Empty).then_some(())?;
                (List, take(List)?)
            }
            Concat => self.combine(p, (List, take(List)?), (List, take(List)?))?,
            Flat => match take(List)? {
                Empty => (List, Empty),
                detail => self.element(p, detail).filter(|v| v.0 == List)?,
            },
            Join => {
                take(String)?;
                matches!(take(List)?, Scalar(_) | Empty).then_some(())?;
                (String, Plain)
            }
            Length | IsEmpty if matches!(args.next()?.0, List | String) => {
                (if call == Length { Number } else { Bool }, Plain)
            }
            ToString if matches!(args.next()?.0, Bool | Number | String) => (String, Plain),
            IndexOf | Includes => {
                let needle = args.next()?.0;
                matches!(needle, Bool | Number | String).then_some(())?;
                match args.next()? {
                    (String, _) if needle == String => {}
                    (List, Scalar(item)) if item == needle => {}
                    (List, Empty) => {}
                    _ => return None,
                }
                (if call == Includes { Bool } else { Number }, Plain)
            }
            _ => call.fixed_result(p, || args.next())?,
        };
        stack.truncate(args.len());
        Some(result)
    }
}

pub(crate) fn router(p: &Plan) -> Option<Detail> {
    Some(Typed(p.slot(p.router?).ty))
}

pub(crate) fn entry(p: &Plan) -> Option<Detail> {
    let element = |ty, name| {
        let index = p.field_index(ty, name)?;
        let field = p.type_(ty).fields.iter().nth(index)?;
        p.type_(p.field(field).ty).elem
    };
    let tab = element(p.slot(p.router?).ty, "tabs")?;
    Some(Typed(element(tab, "stack")?))
}
