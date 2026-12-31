//! Static, named anchor-size() declarations (CSS Anchor Positioning 1 §5.1).
use crate::{
    css::space,
    document::{Document, MAX_VISITS},
    model::LaidOut,
    runner, values,
};
use exact_layout::*;
use exact_layout_block::anchor::{AnchorAxis, AnchorSizes};
use std::collections::BTreeMap;

fn dashed(name: &str) -> bool {
    name.strip_prefix("--").is_some_and(|tail| {
        !tail.is_empty()
            && tail
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    })
}

fn names(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(|name| name.trim_matches(space))
}

enum Longhand {
    Size(usize),
    Minimum(usize),
    Maximum(usize),
    Inset(usize),
    Margin(usize),
}

impl Longhand {
    fn parse(property: &str, writing: Writing) -> Option<(Self, AnchorAxis)> {
        use AnchorAxis::{Height, Width};
        let width = usize::from(writing.mode.is_vertical());
        let height = 1 - width;
        Some(match property {
            "width" => (Self::Size(width), Width),
            "height" => (Self::Size(height), Height),
            "min-width" => (Self::Minimum(width), Width),
            "min-height" => (Self::Minimum(height), Height),
            "max-width" => (Self::Maximum(width), Width),
            "max-height" => (Self::Maximum(height), Height),
            "top" => (Self::Inset(0), Height),
            "right" => (Self::Inset(1), Width),
            "bottom" => (Self::Inset(2), Height),
            "left" => (Self::Inset(3), Width),
            "margin-top" => (Self::Margin(0), Height),
            "margin-right" => (Self::Margin(1), Width),
            "margin-bottom" => (Self::Margin(2), Height),
            "margin-left" => (Self::Margin(3), Width),
            _ => return None,
        })
    }

    fn set(self, style: &mut BoxStyle, px: f32) {
        let slot = match self {
            Self::Size(axis) => &mut style.size[axis],
            Self::Minimum(axis) => &mut style.min_size[axis],
            Self::Maximum(axis) => &mut style.max_size[axis],
            Self::Inset(edge) => &mut style.inset[edge],
            Self::Margin(edge) => &mut style.margin[edge],
        };
        *slot = LengthValue::Px(px);
    }
}

struct Query {
    name: String,
    axis: AnchorAxis,
    fallback: Option<f32>,
    property: Longhand,
}

fn query(property: &str, value: &str, writing: Writing) -> Option<Query> {
    let (property, implicit) = Longhand::parse(property, writing)?;
    let body = value.strip_prefix("anchor-size(")?.strip_suffix(')')?;
    let (args, fallback) = if let Some((args, other)) = body.split_once(',') {
        let (n, unit) = values::dimension(other.trim_matches(space))?;
        if n < 0. || unit != "px" {
            return None;
        }
        (args, Some(n))
    } else {
        (body, None)
    };
    let mut words = args.split(space).filter(|part| !part.is_empty());
    let name = words.next()?;
    let axis = match words.next() {
        None => implicit,
        Some("width") => AnchorAxis::Width,
        Some("height") => AnchorAxis::Height,
        Some("inline") => AnchorAxis::Inline,
        Some("block") => AnchorAxis::Block,
        Some("self-inline") => AnchorAxis::SelfInline,
        Some("self-block") => AnchorAxis::SelfBlock,
        _ => return None,
    };
    (dashed(name) && words.next().is_none()).then(|| Query {
        name: name.into(),
        property,
        axis,
        fallback,
    })
}

// A dashed identifier is case-sensitive. Validate it before value folding
// or comparison of declaration priorities.
pub fn declaration(property: &str, value: &str) -> Result<String, String> {
    if property == "anchor-name" {
        return (value == "none" || names(value).all(dashed))
            .then(|| value.to_owned())
            .ok_or_else(|| "anchor name".into());
    }
    // CSS Syntax 3 §5.5.10 returns the function at EOF even without a closing parenthesis.
    let value = if value.ends_with(')') {
        value.into()
    } else {
        format!("{value})")
    };
    let writing = Writing::default();
    let physical = values::physical(property, writing);
    query(physical.as_deref().unwrap_or(property), &value, writing).ok_or("anchor size")?;
    Ok(value)
}

#[derive(Default)]
pub struct Queries {
    names: BTreeMap<String, Vec<usize>>,
    targets: BTreeMap<usize, Vec<Query>>,
}

impl Queries {
    pub fn record(
        &mut self,
        index: usize,
        property: &str,
        value: &str,
        writing: Writing,
    ) -> Result<(), String> {
        if property == "anchor-name" {
            if value != "none" {
                for name in names(value) {
                    self.names.entry(name.into()).or_default().push(index);
                }
            }
        } else {
            self.targets
                .entry(index)
                .or_default()
                .push(query(property, value, writing).ok_or("anchor size")?);
        }
        Ok(())
    }

    pub fn validate(&self, doc: &Document<'_>, generated: bool) -> Result<(), String> {
        if self.targets.is_empty() && self.names.is_empty() {
            return Ok(());
        }
        if !doc.single_static_check()
            || !doc.constructed.range.is_empty()
            || generated
            || doc.quirks
            || self.targets.is_empty()
            || !doc.stable_when_logging()
        {
            return Err("anchor context".into());
        }
        let mut remaining = MAX_VISITS;
        for query in self.targets.values().flatten() {
            let candidates = self.names.get(&query.name).map_or(0, Vec::len);
            remaining = remaining
                .checked_sub(candidates.max(1))
                .ok_or("anchor lookups")?;
        }
        // Each named border box must be independent of the styles about
        // to change, including when the anchor is a descendant of a query.
        for &i in self.names.values().flatten() {
            if self.targets.contains_key(&i)
                || doc.ancestors(i).any(|p| self.targets.contains_key(&p))
            {
                return Err("anchor dependency".into());
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    pub fn apply(
        self,
        laid: &mut LaidOut,
        nodes: &[NodeKey],
    ) -> Result<Result<(), LayoutRefusal>, String> {
        let scope = AnchorSizes::from_layout(&laid.job, laid.root)?;
        let named: BTreeMap<_, Vec<_>> = self
            .names
            .into_iter()
            .map(|(name, indices)| (name, indices.into_iter().map(|i| nodes[i]).collect()))
            .collect();
        let mut updates = Vec::new();
        for (index, queries) in self.targets {
            let target = nodes[index];
            let mut style = laid.job.tree().style(target).clone();
            for q in queries {
                let candidates = named.get(&q.name).map(Vec::as_slice).unwrap_or_default();
                let value = match scope.resolve(target, candidates, q.axis)? {
                    Some(size) => {
                        let px = size.to_f64() as f32;
                        if f64::from(px) != size.to_f64() {
                            return Err("anchor precision".into());
                        }
                        px
                    }
                    None => match q.fallback {
                        Some(px) => px,
                        None => continue,
                    },
                };
                q.property.set(&mut style, value);
            }
            if style != *laid.job.tree().style(target) {
                updates.push((target, style));
            }
        }
        if updates.is_empty() {
            return Ok(Ok(()));
        }
        laid.job.begin_txn();
        for (target, style) in updates {
            laid.job.txn_set_style(target, style);
        }
        runner::publish(laid, nodes[0])
    }
}
