//! One changing pixel term in an otherwise fixed calculation. Only the
//! linker needs the specified order, before CSS folds the absolute lengths.
use super::{parse, simplify::simplify, Edge, EnvTerm, Node, StyleId, Unit};

/// A calculation with one child supplied by its caller on each evaluation.
#[derive(Clone, PartialEq)]
pub struct PixelInput {
    /// The input is a zero px leaf in this tree.
    pub tree: Node,
    /// Indices from the root to that leaf, after folding the fixed terms.
    pub path: Vec<usize>,
    /// The input follows a subtraction operator.
    pub subtract: bool,
    /// Pixel terms before the input, already folded.
    pub before: Option<f64>,
    /// Pixel terms following the input, in addition order.
    pub after: Vec<f64>,
    /// A window edge that can take the compact form after adding the pixel terms.
    pub edge: Option<Edge>,
}

impl PixelInput {
    /// The prefix of a returned length uses the same CSS tokenization as a literal.
    pub fn starts(prefix: &str) -> bool {
        parse::names_math(prefix)
    }

    /// Parse the whole authored calculation, including its changing term in the value limit.
    pub fn parse(row: StyleId, prefix: &str, suffix: &str) -> Option<Self> {
        // A closing CSS comment can separate the operator from the input.
        if !suffix.get(..2)?.eq_ignore_ascii_case("px")
            || !matches!(
                prefix.as_bytes().last()?,
                b'(' | b',' | b' ' | b'\n' | b'\t' | b'\r' | b'\x0c' | b'/'
            )
        {
            return None;
        }
        // Two values identify the operand without reserving a number or a CSS variable.
        let probe = |px| {
            let (mut root, direct) = parse::specified(&format!("{prefix}{px}{suffix}"), row)?;
            // A one-argument comparison is its operand. Keeping the wrapper changes
            // percentage rounding, consumes a layout node and hides a direct inset.
            while let Node::Min(args) | Node::Max(args) = &mut root {
                if args.len() != 1 {
                    break;
                }
                root = args.pop()?;
            }
            Some((root, direct))
        };
        let (mut tree, direct) = probe(0)?;
        let (other, _) = probe(1)?;
        let mut path = Vec::new();
        let (term, other) = match (&mut tree, &other) {
            (Node::Min(a), Node::Min(b)) | (Node::Max(a), Node::Max(b)) => {
                // Folding the comparison itself could discard the input when it is zero.
                let branch = differing(a, b)?;
                for (i, fixed) in a.iter_mut().enumerate() {
                    if i != branch {
                        *fixed = simplify(fixed.clone());
                    }
                }
                path.push(branch);
                (&mut a[branch], &b[branch])
            }
            pair => pair,
        };
        let (child, zero, one) = match (&*term, other) {
            (Node::Sum(a), Node::Sum(b)) => {
                let i = differing(a, b)?;
                (i, &a[i], &b[i])
            }
            (a, b) => (0, a, b),
        };
        let subtract = match (zero, one) {
            (Node::Value(0., Unit::Px), Node::Value(1., Unit::Px)) => false,
            (Node::Negate(a), Node::Negate(b))
                if **a == Node::Value(0., Unit::Px) && **b == Node::Value(1., Unit::Px) =>
            {
                true
            }
            _ => return None,
        };
        let mut before = None;
        let mut after = Vec::new();
        let mut edge = None;
        if let Node::Sum(terms) = term {
            // Only direct absolute terms fold with the input. A nested calculation
            // first simplifies on its own, just as it does in a fixed declaration.
            let mut fixed = Vec::new();
            for (i, term) in std::mem::take(terms).into_iter().enumerate() {
                if i == child {
                    continue;
                }
                let terms = match simplify(term) {
                    Node::Sum(v) => v,
                    term => vec![term],
                };
                for value in terms {
                    match value {
                        Node::Value(n, Unit::Px) if i < child => {
                            before = Some(before.unwrap_or(0.) + n)
                        }
                        Node::Value(n, Unit::Px) => after.push(n),
                        v => fixed.push(v),
                    }
                }
            }
            if let [Node::Env(EnvTerm::Inset(side))] = fixed.as_slice() {
                edge = (direct && path.is_empty()).then_some(*side);
            }
            fixed.push(Node::Value(0., Unit::Px));
            *term = simplify(Node::Sum(fixed));
            match term {
                Node::Sum(terms) => path.push(
                    terms
                        .iter()
                        .position(|v| matches!(v, Node::Value(_, Unit::Px)))?,
                ),
                Node::Value(0., Unit::Px) => {}
                _ => return None,
            }
        }
        Some(Self {
            tree,
            path,
            subtract,
            before,
            after,
            edge,
        })
    }
}

fn differing(a: &[Node], b: &[Node]) -> Option<usize> {
    if a.len() != b.len() {
        return None;
    }
    let mut changes = a.iter().zip(b).enumerate().filter(|(_, (x, y))| x != y);
    let (index, _) = changes.next()?;
    changes.next().is_none().then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn singleton_comparisons_keep_the_ordinary_sum_and_inset_reader() {
        for (row, prefix) in [
            (StyleId::Width, "65% + "),
            (StyleId::PaddingRight, "env(safe-area-inset-right) + "),
            (StyleId::PaddingTop, "env(safe-area-inset-top) - "),
            (StyleId::PaddingTop, &"1px + ".repeat(31)),
        ] {
            let parse =
                |name: &str| PixelInput::parse(row, &format!("{name}({prefix}"), "px)").unwrap();
            let sum = parse("calc");
            assert!(parse("min") == sum);
            assert!(parse("max") == sum);
        }
        let many = PixelInput::parse(StyleId::Width, "max(0px, 65% + ", "px)").unwrap();
        assert!(matches!(many.tree, Node::Max(_)));
    }
}
