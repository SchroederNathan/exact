#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::{CalcExpression, CalcId, CalcTable, LayoutUnit};

/// A length expression is linear or a bounded calculation tree (CSS Values 4 §10.2).
/// It is built by a style adapter and stored with `CalcTable::insert_value`.
#[derive(Clone, Debug, PartialEq)]
pub enum CalcValue {
    Linear(CalcExpression),
    Number(f64),
    Compare(CalcComparison),
}

impl From<CalcExpression> for CalcValue {
    #[inline]
    fn from(expression: CalcExpression) -> Self {
        Self::Linear(expression)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcFunction {
    Min,
    Max,
    Clamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Nonnegative,
    Function(CalcFunction),
    Binary(CalcOperator),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CalcComparison {
    operation: Operation,
    length_power: i8,
    arguments: Vec<CalcValue>,
    nodes: usize,
}

/// The most nodes a comparison tree holds.
const MAX_NODES: usize = 64;

impl CalcValue {
    /// Apply the property's lower bound to the result at its arithmetic precision.
    pub fn nonnegative(self) -> Result<Self, &'static str> {
        Self::operation(Operation::Nonnegative, self.length_power(), vec![self])
    }

    #[inline]
    pub fn compare(function: CalcFunction, arguments: Vec<Self>) -> Result<Self, &'static str> {
        let power = arguments.first().ok_or("calc")?.length_power();
        if arguments.iter().any(|a| a.length_power() != power)
            || (function == CalcFunction::Clamp && arguments.len() != 3)
        {
            return Err("calc");
        }
        Self::operation(Operation::Function(function), power, arguments)
    }

    /// Percentages are lengths in a length context. Products and quotients
    /// can cancel units before the result is installed as a length.
    pub fn binary(op: CalcOperator, left: Self, right: Self) -> Result<Self, &'static str> {
        let (a, b) = (left.length_power(), right.length_power());
        let power = match op {
            CalcOperator::Multiply => a + b,
            CalcOperator::Divide => a - b,
            _ if a == b => a,
            _ => return Err("calc-type"),
        };
        Self::operation(Operation::Binary(op), power, vec![left, right])
    }
    fn length_power(&self) -> i8 {
        match self {
            Self::Linear(_) => 1,
            Self::Number(_) => 0,
            Self::Compare(c) => c.length_power,
        }
    }
    fn operation(
        operation: Operation,
        length_power: i8,
        arguments: Vec<Self>,
    ) -> Result<Self, &'static str> {
        let mut nodes = 1;
        for arg in &arguments {
            nodes += if let Self::Compare(c) = arg {
                c.nodes
            } else {
                1
            };
            if nodes > MAX_NODES {
                return Err("calc");
            }
        }
        Ok(Self::Compare(CalcComparison {
            operation,
            length_power,
            arguments,
            nodes,
        }))
    }

    #[inline]
    pub fn reads_basis(&self) -> bool {
        match self {
            Self::Linear(value) => value.reads_basis(),
            Self::Number(_) => false,
            Self::Compare(value) => value.arguments.iter().any(Self::reads_basis),
        }
    }

    #[inline]
    fn invalid(&self) -> bool {
        match self {
            Self::Number(_) => false,
            Self::Linear(value) => value.has_nan() || value.fraction.is_infinite(),
            Self::Compare(value) => value.arguments.iter().any(Self::invalid),
        }
    }

    /// Append the tree in prefix order: a node is a header entry, its
    /// arguments follow it.
    #[inline]
    fn flatten(&self, into: &mut Vec<CalcExpression>) {
        match self {
            Self::Linear(value) => into.push(*value),
            Self::Number(px) => into.push(px_expression(*px)),
            Self::Compare(value) => {
                into.push(header(value.operation, value.arguments.len()));
                for argument in &value.arguments {
                    argument.flatten(into);
                }
            }
        }
    }
}

fn px_expression(px: f64) -> CalcExpression {
    CalcExpression {
        px,
        ..Default::default()
    }
}

/// A comparison node's entry: its fraction is infinite, which no linear
/// expression the table resolves has, and its pixels name the function and
/// argument count (never zero, so the entry is not read as a percentage).
#[inline]
fn header(operation: Operation, arguments: usize) -> CalcExpression {
    let tag = match operation {
        Operation::Nonnegative => 0,
        Operation::Function(f) => f as usize + 1,
        Operation::Binary(op) => op as usize + 4,
    };
    CalcExpression {
        px: (tag + 8 * arguments) as f64,
        fraction: f64::INFINITY,
        ..Default::default()
    }
}

#[inline]
fn is_header(entry: &CalcExpression) -> bool {
    entry.fraction.is_infinite() && entry.px >= 1.
}

/// Walk prefix entries once. Comparisons use the captured precision of
/// their terms. Arithmetic outside a comparison keeps the authored fraction.
fn walk<V: Copy>(
    entries: &[CalcExpression],
    at: usize,
    comparison: bool,
    leaf: &mut impl FnMut(CalcExpression, bool) -> V,
    apply: &impl Fn(u8, V, V) -> V,
) -> (V, usize) {
    let entry = entries[at];
    if !is_header(&entry) {
        return (leaf(entry, comparison), at + 1);
    }
    let code = entry.px as usize;
    let (tag, count) = ((code % 8) as u8, code / 8);
    let comparison = comparison || matches!(tag, 1..=3);
    let (first, mut next) = walk(entries, at + 1, comparison, leaf, apply);
    // The implicit zero consumes no node. Both evaluation and bounds use max.
    if tag == 0 {
        let zero = leaf(CalcExpression::default(), false);
        return (apply(2, zero, first), next);
    }
    let mut value = first;
    for i in 1..count {
        let (arg, after) = walk(entries, next, comparison, leaf, apply);
        next = after;
        value = match (tag, i) {
            (3, 1) => arg,
            (3, 2) => apply(2, first, apply(1, value, arg)),
            _ => apply(tag, value, arg),
        };
    }
    (value, next)
}
fn scalar(tag: u8, a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    match tag {
        1 => a.min(b),
        2 => a.max(b),
        4 => a + b,
        5 => a - b,
        6 => a * b,
        7 => a / b,
        _ => unreachable!("invalid calculation tag"),
    }
}
// CSS Values 4 §10.9: constrain the result only after the whole calculation.
fn calculation_result(px: f64) -> f64 {
    if px.is_nan() {
        0.
    } else {
        px.clamp(LayoutUnit::MIN.to_f64(), LayoutUnit::MAX.to_f64())
    }
}

impl CalcTable {
    // Only a host offset has a negative-infinity header. Its last leaf is
    // pixels, outside the authored tree and its property bound.
    pub(crate) fn offset_tree(&mut self, id: CalcId, len: usize, px: f64) -> CalcId {
        let result = self.next_id();
        let start = id.0 as usize;
        if self.get(id).fraction == f64::NEG_INFINITY {
            self.expressions.extend_from_within(start..start + len);
            self.expressions.last_mut().unwrap().px += px;
        } else {
            let mut add = header(Operation::Binary(CalcOperator::Add), 2);
            add.fraction = f64::NEG_INFINITY;
            self.expressions.push(add);
            self.expressions.extend_from_within(start..start + len);
            self.insert(px_expression(px));
        }
        result
    }

    /// Install a calculation only if its final dimension is a length.
    pub fn insert_length(&mut self, value: CalcValue) -> Result<CalcId, &'static str> {
        if value.length_power() != 1 {
            return Err("calc-type");
        }
        Ok(self.insert_value(value))
    }

    /// Store a length expression. A comparison that reads no basis is folded
    /// to its pixels; an invalid one is stored as a not-a-number expression,
    /// refused as any is. Only this function selects the comparison evaluator.
    #[inline]
    pub fn insert_value(&mut self, value: CalcValue) -> CalcId {
        match value {
            value if value.length_power() != 1 || value.invalid() => {
                self.insert(px_expression(f64::NAN))
            }
            CalcValue::Linear(expression) => self.insert(expression),
            value if !value.reads_basis() => {
                let mut entries = Vec::new();
                value.flatten(&mut entries);
                let (px, _) = walk(&entries, 0, false, &mut |term, _| term.px, &scalar);
                self.insert(px_expression(calculation_result(px)))
            }
            value => {
                let id = self.next_id();
                // The entries go in directly: `insert` refuses a header.
                value.flatten(&mut self.expressions);
                self.compare = Some(resolve_comparison);
                id
            }
        }
    }

    /// The pixels of the comparison `id` against `basis`. The pinned
    /// browser evaluates each term of a comparison in single precision, as
    /// `pixels + percent / 100 * basis`, and compares those values.
    #[inline]
    fn at(&self, id: CalcId, basis: LayoutUnit) -> f64 {
        let mut term = |term: CalcExpression, comparison: bool| {
            if !comparison {
                return if term.reads_basis() {
                    term.at(basis)
                } else {
                    term.px
                };
            }
            // Adding an absent percentage would turn a negative zero divisor positive.
            if !term.reads_basis() {
                return f64::from(term.px as f32);
            }
            let basis = basis.to_f64() as f32;
            let percent = term.percent.fraction() * 100.;
            f64::from(term.px as f32 + percent as f32 / 100. * basis + term.fraction as f32 * basis)
        };
        walk(&self.expressions, id.0 as usize, false, &mut term, &scalar).0
    }

    /// An upper bound of the expression `id` over nonnegative containing
    /// sizes up to `largest`.
    #[inline]
    pub fn upper_bound(&self, id: CalcId, largest: f64) -> f64 {
        let mut limits = |term: CalcExpression, _: bool| {
            let end = term.px + (term.fraction + term.percent.fraction()) * largest;
            [term.px.min(end), term.px.max(end)]
        };
        let combine = |tag, a: [f64; 2], b: [f64; 2]| {
            if tag == 7 && b[0] <= 0. && b[1] >= 0. {
                return [f64::NEG_INFINITY, f64::INFINITY];
            }
            let corners = [
                scalar(tag, a[0], b[0]),
                scalar(tag, a[0], b[1]),
                scalar(tag, a[1], b[0]),
                scalar(tag, a[1], b[1]),
            ];
            if corners.iter().any(|v| v.is_nan()) {
                return [f64::NEG_INFINITY, f64::INFINITY];
            }
            [
                corners.into_iter().fold(f64::INFINITY, f64::min),
                corners.into_iter().fold(f64::NEG_INFINITY, f64::max),
            ]
        };
        walk(
            &self.expressions,
            id.0 as usize,
            false,
            &mut limits,
            &combine,
        )
        .0[1]
    }
}

/// The pixels of the comparison `id` against `basis`, rounded once by the
/// caller; not a number for an entry that is not a comparison.
#[inline]
fn resolve_comparison(table: &CalcTable, id: CalcId, basis: LayoutUnit) -> f64 {
    if !is_header(&table.expressions[id.0 as usize]) {
        return f64::NAN;
    }
    calculation_result(table.at(id, basis))
}

#[cfg(test)]
mod tests;
