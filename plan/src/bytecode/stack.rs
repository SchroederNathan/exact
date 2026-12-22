//! Static bytecode operands for checking calls and joining expression results.
//! No signature strings or evaluated values are needed at run time.

use crate::{Opcode, Plan, Stdlib, StrId, TypeKind as Kind, TypesId};
use alloc::vec::Vec;
use Detail::{
    Bounded, Choice, Constant, Empty, Failure, Literal, Nested, Plain, Scalar, Typed, Upper,
};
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
    /// A declared list with a maximum length.
    Bounded(TypesId),
    /// The index of a computed payload in the current [`StackTypes`].
    Nested(usize),
    /// A string literal.
    Literal(StrId),
    /// The index of the two domains in the current [`StackTypes`].
    Choice(usize),
    /// A nonnegative integer operand of a range or slice.
    Constant(u32),
    /// An upper bound on a count, such as the length of a bounded list.
    Upper(u32),
}

/// A literal has to belong to the destination enum.
pub fn enum_member(p: &Plan, ty: TypesId, member: StrId) -> bool {
    p.field_index(ty, p.str(member)).is_some()
}

/// A typed read may supply any value of its declared type.
pub fn type_fits(p: &Plan, source: TypesId, target: TypesId) -> bool {
    let (mut from, mut to) = (source, target);
    for _ in 0..=super::MAX_VALUE_DEPTH {
        if from == to {
            return true;
        }
        let (a, b) = (p.type_(from), p.type_(to));
        if a.kind != b.kind {
            return false;
        }
        match a.kind {
            String => {
                return b.fields.is_empty()
                    || !a.fields.is_empty()
                        && a.fields.iter().all(|f| enum_member(p, to, p.field(f).name))
            }
            List | Optional => {
                if let Some(max) = p.list_maximum(to) {
                    if p.list_maximum(from).is_none_or(|n| n > max) {
                        return false;
                    }
                }
                let (Some(x), Some(y)) = (a.elem, b.elem) else {
                    return false;
                };
                (from, to) = (x, y);
            }
            _ => return false,
        }
    }
    false
}

fn item(p: &Plan, ty: TypesId) -> Detail {
    let row = p.type_(ty);
    match row.kind {
        String if !row.fields.is_empty() => Typed(ty),
        kind @ (Bool | Number | String) => Scalar(kind),
        _ => Typed(ty),
    }
}

/// The shape a declared value supplies to a bytecode operation.
pub fn declared(p: &Plan, ty: TypesId) -> Operand {
    let row = p.type_(ty);
    let detail = match row.kind {
        Record => Typed(ty),
        String if !row.fields.is_empty() => Typed(ty),
        List if p.list_maximum(ty).is_some() => Bounded(ty),
        _ => row.elem.map_or(Plain, |id| item(p, id)),
    };
    (row.kind, detail)
}

/// A callback or a match can produce nested types absent from the plan's
/// type table. The reader bounds how many layers it compares at a join.
#[derive(Default)]
pub struct StackTypes<const DEPTH: usize> {
    nested: Vec<Payload>,
    choices: Vec<(Detail, Detail)>,
}

struct Payload {
    element: Operand,
    maximum: Option<u32>,
    flattened: Option<u32>,
}

impl<const DEPTH: usize> StackTypes<DEPTH> {
    /// Capture an operand as the payload of a computed list or option.
    pub fn payload(&mut self, value: Operand) -> Detail {
        self.wrap(value, None)
    }

    fn wrap(&mut self, value: Operand, maximum: Option<u32>) -> Detail {
        if maximum.is_none() {
            match value {
                (Record, detail) | (String, detail @ Typed(_)) => return detail,
                (kind @ (Bool | Number), _) | (kind @ String, Plain) => return Scalar(kind),
                _ => {}
            }
        }
        self.nested.push(Payload {
            element: value,
            maximum,
            flattened: None,
        });
        Nested(self.nested.len() - 1)
    }

    /// Recover the element of a list or the value of a present option.
    pub fn element(&self, p: &Plan, detail: Detail) -> Option<Operand> {
        Some(match detail {
            Nested(i) => self.nested.get(i)?.element,
            Failure => (Record, Failure),
            Bounded(ty) => declared(p, p.type_(ty).elem?),
            Typed(ty) => declared(p, ty),
            Scalar(kind) => (kind, Plain),
            _ => return None,
        })
    }

    fn maximum(&self, p: &Plan, value: Detail) -> Option<u32> {
        match value {
            Empty => Some(0),
            Bounded(ty) => p.list_maximum(ty).map(|n| n.get()),
            Nested(i) => self.nested.get(i)?.maximum,
            _ => None,
        }
    }

    /// A map preserves the source count. A filter can only reduce it.
    pub fn mapped(&mut self, p: &Plan, source: Detail, result: Operand) -> Detail {
        self.wrap(result, self.maximum(p, source))
    }

    fn strings_fit(&self, p: &Plan, value: Detail, ty: TypesId) -> bool {
        if p.type_(ty).fields.is_empty() {
            return true;
        }
        let mut pending = Vec::new();
        let mut seen = alloc::collections::BTreeSet::new();
        let mut current = value;
        loop {
            match current {
                Literal(id) if enum_member(p, ty, id) => {}
                Typed(from) if type_fits(p, from, ty) => {}
                Choice(i) => {
                    if seen.insert(i) {
                        let Some(&(a, b)) = self.choices.get(i) else {
                            return false;
                        };
                        pending.push(b);
                        current = a;
                        continue;
                    }
                }
                _ => return false,
            }
            let Some(next) = pending.pop() else {
                return true;
            };
            current = next;
        }
    }

    /// Assignment is directional. A join that can widen a string or list
    /// would lose the guarantee the receiving slot needs.
    pub fn assign(&self, p: &Plan, mut value: Operand, mut ty: TypesId) -> Option<()> {
        for _ in 0..DEPTH {
            let row = p.type_(ty);
            let (kind, detail) = value;
            (kind == row.kind).then_some(())?;
            match kind {
                String => return self.strings_fit(p, detail, ty).then_some(()),
                Record => {
                    return (detail == Typed(ty) || detail == Failure && p.is_failure_record(ty))
                        .then_some(())
                }
                List | Optional if detail == Empty => return Some(()),
                List | Optional => {
                    if let Some(limit) = p.list_maximum(ty) {
                        (self.maximum(p, detail)? <= limit.get()).then_some(())?;
                    }
                    value = self.element(p, detail)?;
                    ty = row.elem?;
                }
                _ => return Some(()),
            }
        }
        None
    }

    /// Only a list producer needs computed containers and string domains.
    #[inline]
    pub fn common(&mut self, p: &Plan, a: Operand, b: Operand, producer: bool) -> Option<Operand> {
        if producer {
            self.combine(p, a, b)
        } else if a == b {
            Some(a)
        } else {
            (a.0 == String && b.0 == String).then_some((String, Plain))
        }
    }

    /// Both arms must supply the same stack shape at a branch target.
    #[inline]
    pub fn join(
        &mut self,
        p: &Plan,
        stack: &mut [Operand],
        other: &[Operand],
        producer: bool,
    ) -> Option<()> {
        (stack.len() == other.len()).then_some(())?;
        for (value, &incoming) in stack.iter_mut().zip(other) {
            *value = self.common(p, *value, incoming, producer)?;
        }
        Some(())
    }

    /// Find a common shape for two results, retaining nominal record types.
    pub fn combine(&mut self, p: &Plan, a: Operand, b: Operand) -> Option<Operand> {
        self.merge(p, a, b, DEPTH)
    }

    fn merge(&mut self, p: &Plan, a: Operand, b: Operand, depth: usize) -> Option<Operand> {
        if a == b {
            return Some(a);
        }
        let depth = depth.checked_sub(1)?;
        (a.0 == b.0).then_some(())?;
        match (a.0, a.1, b.1) {
            (Number, ..) => Some((Number, Plain)),
            (String, Plain, _) | (String, _, Plain) => Some((String, Plain)),
            (String, x, y) => {
                self.choices.push((x, y));
                Some((String, Choice(self.choices.len() - 1)))
            }
            (Record, Failure, Typed(ty)) | (Record, Typed(ty), Failure) => {
                p.is_failure_record(ty).then_some(a)
            }
            (List | Optional, Empty, _) => Some(b),
            (List | Optional, _, Empty) => Some(a),
            (kind @ (List | Optional), x, y) => {
                let max = self
                    .maximum(p, x)
                    .zip(self.maximum(p, y))
                    .map(|(u, v)| u.max(v));
                let element = self.merge(p, self.element(p, x)?, self.element(p, y)?, depth)?;
                Some((kind, self.wrap(element, max)))
            }
            _ => None,
        }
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
                    self.assign(p, input, p.field(field).ty)?;
                }
                (n, (Record, Typed(ty)))
            }
            Opcode::List => {
                let n = usize::try_from(arg).ok()?;
                let mut items = inputs(n)?.iter().copied();
                let detail = match items.next() {
                    Some(first) => {
                        let common = items.try_fold(first, |a, b| self.combine(p, a, b))?;
                        let payload = self.wrap(common, Some(u32::try_from(n).ok()?));
                        // A literal can contain lists of unequal length. Use
                        // their sum for flat before the join loses that fact.
                        if let (List, Nested(index)) = (common.0, payload) {
                            self.nested[index].flattened = inputs(n)?
                                .iter()
                                .try_fold(0u32, |sum, v| sum.checked_add(self.maximum(p, v.1)?));
                        }
                        payload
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

    fn simple(&self, p: &Plan, value: Operand) -> Option<Operand> {
        if value.0 == List && value.1 != Empty {
            let (kind, _) = self.element(p, value.1)?;
            return Some((List, Scalar(kind)));
        }
        Some(value)
    }

    fn limit(&mut self, p: &Plan, value: Operand, maximum: Option<u32>) -> Option<Operand> {
        let (List, item) = value else { return None };
        if item == Empty || maximum == Some(0) {
            return Some((List, Empty));
        }
        Some((List, self.wrap(self.element(p, item)?, maximum)))
    }

    /// Check argument shapes in wire order. Only a successful call consumes
    /// stack entries. The evaluator checks value constraints such as lengths.
    pub fn call(&mut self, p: &Plan, call: Stdlib, stack: &mut Vec<Operand>) -> Option<Operand> {
        use Stdlib::*;
        let mut args = stack.iter().rev().copied();
        let mut take = |kind| args.next().filter(|v| v.0 == kind).map(|v| v.1);
        let count = |n| match n {
            Constant(k) | Upper(k) => Some(k),
            _ => None,
        };
        let result = match call {
            First => (Optional, take(List)?),
            At => {
                take(Number)?;
                (Optional, take(List)?)
            }
            Slice => {
                // A negative end is relative to the end of the list.
                let end = match take(Number)? {
                    Constant(n) => Some(n),
                    _ => None,
                };
                let start = take(Number)?;
                match args.next()? {
                    (String, _) => (String, Plain),
                    list @ (List, item) => {
                        let cap =
                            |k: u32| k.saturating_sub(if let Constant(n) = start { n } else { 0 });
                        let max = end.into_iter().chain(self.maximum(p, item)).min().map(cap);
                        self.limit(p, list, max)?
                    }
                    _ => return None,
                }
            }
            SortBy => {
                take(Bool)?;
                matches!(
                    self.simple(p, (List, take(List)?))?.1,
                    Scalar(String | Number) | Empty
                )
                .then_some(())?;
                (List, take(List)?)
            }
            Concat => {
                let (x, y) = (take(List)?, take(List)?);
                let both = self.combine(p, (List, x), (List, y))?;
                let max = self
                    .maximum(p, x)
                    .zip(self.maximum(p, y))
                    .map(|(a, b)| a.saturating_add(b));
                self.limit(p, both, max)?
            }
            Flat => match take(List)? {
                Empty => (List, Empty),
                detail => {
                    let inner = self.element(p, detail)?;
                    let max = match detail {
                        Nested(i) => self.nested.get(i)?.flattened,
                        _ => None,
                    }
                    .or_else(|| {
                        self.maximum(p, detail)?
                            .checked_mul(self.maximum(p, inner.1)?)
                    });
                    self.limit(p, inner, max)?
                }
            },
            Join => {
                take(String)?;
                matches!(
                    self.simple(p, (List, take(List)?))?.1,
                    Scalar(Number | Bool | String) | Empty
                )
                .then_some(())?;
                (String, Plain)
            }
            Length | IsEmpty => {
                let (List | String, value) = args.next()? else {
                    return None;
                };
                if call == Length {
                    (Number, self.maximum(p, value).map_or(Plain, Upper))
                } else {
                    (Bool, Plain)
                }
            }
            ToString if matches!(args.next()?.0, Bool | Number | String) => (String, Plain),
            IndexOf | Includes => {
                let needle = args.next()?.0;
                matches!(needle, Bool | Number | String).then_some(())?;
                match self.simple(p, args.next()?)? {
                    (String, _) if needle == String => {}
                    (List, Scalar(item)) if item == needle => {}
                    (List, Empty) => {}
                    _ => return None,
                }
                (if call == Includes { Bool } else { Number }, Plain)
            }
            _ => {
                let result = call.fixed_result(p, || self.simple(p, args.next()?))?;
                let inputs = &stack[args.len()..];
                match (call, inputs) {
                    (Range, [(_, n)]) => self.limit(p, result, count(*n))?,
                    (Min, _) => (
                        Number,
                        inputs
                            .iter()
                            .filter_map(|x| count(x.1))
                            .min()
                            .map_or(Plain, Upper),
                    ),
                    _ => result,
                }
            }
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
