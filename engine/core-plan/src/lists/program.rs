//! Lower the template once per visit. A new immutable input list publishes a
//! new table. A selection change only updates the highlight.
use crate::sites::{node_bindings, BindingKey};
use exact_plan::{
    bytecode::{instructions_of, Instruction},
    ArmsId, Code, EventKind, Items, NodesId, Opcode, Plan, RegionKind, Stdlib, StrId, Value,
};
use exact_schema::{NodeType, PropId, StyleId};
use std::cell::RefCell;
use std::sync::Arc;

pub struct Row {
    pub caption: String,
    pub basic_latin: bool,
    original: Option<Box<str>>,
    pub fill: u32,
}

impl Row {
    pub fn name(&self) -> &str {
        self.original.as_deref().unwrap_or(&self.caption)
    }
}

pub struct Program {
    height: i32,
    source: Source,
    selection: Option<(String, u32)>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub live: bool,
    pub height: i32,
    pub rows: Arc<[Row]>,
    selected: Option<(usize, u32)>,
}

impl Snapshot {
    /// Rows touching at least one pixel of the given vertical viewport.
    pub fn visible(&self, top: i32, viewport: i32) -> std::ops::Range<usize> {
        if viewport <= 0 {
            return 0..0;
        }
        let row = self.height as usize;
        let start = top.max(0) as usize;
        let end = top.saturating_add(viewport).max(0) as usize;
        (start / row).min(self.rows.len())..end.div_ceil(row).min(self.rows.len())
    }

    /// A focused row entering or leaving the viewport needs an immediate update.
    pub fn stays_offscreen(&self, index: usize, from: i32, to: i32, viewport: i32) -> bool {
        !self.visible(from, viewport).contains(&index)
            && !self.visible(to, viewport).contains(&index)
    }

    pub fn fill(&self, index: usize) -> u32 {
        match self.selected {
            Some((at, fill)) if at == index => fill,
            _ => self.rows[index].fill,
        }
    }
}

fn literal(p: &Plan, code: Code) -> Option<Instruction> {
    let mut it = instructions_of(p.code_at(code));
    let value = it.next()?.ok()?;
    (it.next()?.ok()?.op == Opcode::Return && it.next().is_none()).then_some(value)
}

fn color(text: &str) -> Option<u32> {
    crate::computed::srgb(text).filter(|rgba| rgba & 255 == 255)
}

fn string(p: &Plan, op: Instruction) -> Option<&str> {
    (op.op == Opcode::Str).then(|| p.str(StrId(op.args[0] as u32)))
}

/// A closed, full-window list that can be drawn before the first engine update.
/// The caption is centered in its row, with an absolute size and opaque sRGB ink.
pub struct Opening {
    pub table: Snapshot,
    pub size: u32,
    pub ink: u32,
}
impl Opening {
    pub fn lower(p: &Plan) -> Option<Self> {
        if p.slots.len() != 1
            || p.actions.len() != 1
            || p.handlers.len() != 1
            || !p.timers.is_empty()
            || p.router.is_some()
            || !p.resources.is_empty()
            || !p.derives.is_empty()
            || !p.component_defs.is_empty()
        {
            return None;
        }
        let slot = &p.slots[0];
        if slot.owner.is_some()
            || slot.late
            || slot.persist
            || p.type_(slot.ty).kind != exact_plan::TypeKind::Number
        {
            return None;
        }
        let mut init = instructions_of(p.code_at(slot.init));
        let v = init.next()?.ok()?;
        if v.op != Opcode::Number || !v.number.is_finite() {
            return None;
        }
        let mut op = init.next()?.ok()?.op;
        let mut n = v.number;
        if op == Opcode::Neg {
            n = -n;
            op = init.next()?.ok()?.op;
        }
        if op != Opcode::Return || init.next().is_some() {
            return None;
        }
        let initial = Value::Number(n);
        let program = Program::compile(p)?;
        let (size, ink) = opening_style(p)?;
        let table = program.snapshot(|name| (p.str(slot.name) == name).then_some(&initial))?;
        (!table.live && !table.rows.is_empty()).then_some(Self { table, size, ink })
    }
}
fn opening_style(p: &Plan) -> Option<(u32, u32)> {
    use exact_plan::BindingKind::{Prop, Style};
    use exact_schema::{PropId as P, StyleId as S};
    let mut size = None;
    let mut ink = None;
    let mut present = 0_u32;
    for (i, n) in p.nodes.iter().enumerate() {
        for id in n.bindings.iter() {
            let b = p.binding(id);
            let prop = |v: P| b.kind == Prop && b.id == v as u16;
            let style = |v: S| b.kind == Style && b.id == v as u16;
            // Program::compile has already validated the four non-literals below.
            let bit = if i == 0 && prop(P::EstimatedItemHeight) {
                0
            } else if i == 1 && style(S::Height) {
                1
            } else if i == 1 && style(S::BackgroundColor) {
                2
            } else if i == 2 && prop(P::Text) {
                3
            } else {
                let v = literal(p, b.expr)?;
                let text = string(p, v);
                let eq = |s| text == Some(s);
                match i {
                    0 if prop(P::AccessibilityRole) && eq("list") => 4,
                    0 if prop(P::Virtualized) && v.op == Opcode::Bool && v.args[0] == 1 => 5,
                    0 if style(S::Width) && eq("100%") => 6,
                    0 if style(S::Height) && eq("100%") => 7,
                    0 if style(S::Appearance) && eq("none") => 8,
                    0 if style(S::PositionType) && eq("relative") => 9,
                    1 if prop(P::AccessibilityRole) && eq("button") => 10,
                    1 if style(S::TextAlign) && eq("center") => 11,
                    1 if style(S::Display) && eq("flex") => 12,
                    1 if style(S::Width) && eq("100%") => 13,
                    1 if style(S::FlexShrink) && v.op == Opcode::Number && v.number == 0. => 14,
                    1 if style(S::Appearance) && eq("none") => 15,
                    1 if style(S::AlignItems) && eq("center") => 16,
                    1 if style(S::JustifyContent) && eq("center") => 17,
                    2 if style(S::TextAlign) && eq("center") => 18,
                    2 if style(S::TextColor) => {
                        ink = Some(color(text?)?);
                        19
                    }
                    2 if style(S::FontSize)
                        && v.op == Opcode::Number
                        && v.number.fract() == 0.
                        && (12.0..=24.0).contains(&v.number) =>
                    {
                        size = Some(v.number as u32);
                        20
                    }
                    _ => return None,
                }
            };
            if present & (1 << bit) != 0 {
                return None;
            }
            present |= 1 << bit;
        }
    }
    (present == (1 << 21) - 1).then_some((size?, ink?))
}

enum Part {
    Text(Box<str>),
    Item,
    Index,
}

fn caption(p: &Plan, expr: Code) -> Option<Vec<Part>> {
    let mut code = instructions_of(p.code_at(expr));
    let mut parts = Vec::new();
    let mut depth = 0;
    while let Some(op) = code.next() {
        let op = op.ok()?;
        let part = match op.op {
            Opcode::Str => Part::Text(string(p, op)?.into()),
            Opcode::LoadItem if op.args[0] == 0 => Part::Item,
            Opcode::LoadIndex if op.args[0] == 0 => {
                let cast = code.next()?.ok()?;
                (cast.op == Opcode::Call && cast.args[0] == Stdlib::ToString as u64)
                    .then_some(Part::Index)?
            }
            Opcode::Concat if depth >= 2 => {
                depth -= 1;
                continue;
            }
            Opcode::Return if depth == 1 && code.next().is_none() => return Some(parts),
            _ => return None,
        };
        depth += 1;
        parts.push(part);
    }
    None
}

fn fill(p: &Plan, expr: Code) -> Option<(Option<u32>, Option<(String, u32)>)> {
    use Opcode::{Eq, Jump, JumpIfFalse, LoadIndex, LoadItem, LoadSlot, Return, Str};
    let ops = instructions_of(p.code_at(expr))
        .take(9)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let (normal, selection) = match ops.as_slice() {
        [normal, ret] if ret.op == Return => (normal, None),
        [slot, index, eq, branch, chosen, jump, normal, ret]
            if slot.op == LoadSlot
                && index.op == LoadIndex
                && index.args[0] == 0
                && eq.op == Eq
                && branch.op == JumpIfFalse
                && branch.args[0] == normal.pc as u64
                && jump.op == Jump
                && jump.args[0] == ret.pc as u64
                && ret.op == Return =>
        {
            let slot = p.slots.get(slot.args[0] as usize)?;
            if slot.owner.is_some() || p.type_(slot.ty).kind != exact_plan::TypeKind::Number {
                return None;
            }
            (
                normal,
                Some((p.str(slot.name).to_owned(), color(string(p, *chosen)?)?)),
            )
        }
        _ => return None,
    };
    let fixed = match normal.op {
        LoadItem if normal.args[0] == 0 => None,
        Str => Some(color(string(p, *normal)?)?),
        _ => return None,
    };
    Some((fixed, selection))
}

impl Program {
    pub fn compile(p: &Plan) -> Option<Self> {
        if p.nodes.len() != 3
            || p.regions.len() != 1
            || p.arms.len() != 1
            || !p.looks.is_empty()
            || !p.component_uses.is_empty()
            || !p.routes.is_empty()
        {
            return None;
        }
        let region = &p.regions[0];
        let key = literal(p, region.key)?;
        let slot = match literal(p, region.subject) {
            Some(op) if op.op == Opcode::LoadSlot => {
                let field = p.slots.get(op.args[0] as usize)?;
                let ty = p.type_(field.ty);
                if field.owner.is_some()
                    || ty.kind != exact_plan::TypeKind::List
                    || p.type_(ty.elem?).kind != exact_plan::TypeKind::String
                {
                    return None;
                }
                Some(p.str(field.name).to_owned())
            }
            _ => None,
        };
        if region.kind != RegionKind::Each
            || region.parent != Some(NodesId(0))
            || region.arm.is_some()
            || !matches!(
                (key.op, slot.is_some()),
                (Opcode::LoadItem, true) | (Opcode::LoadIndex, false)
            )
            || key.args[0] != 0
        {
            return None;
        }
        let mut virtualized = false;
        let mut estimate = None;
        let mut height = None;
        let mut title = None;
        let mut background = None;
        let shape = [
            (NodeType::List, None, None),
            (NodeType::Pressable, None, Some(ArmsId(0))),
            (NodeType::Text, Some(NodesId(1)), Some(ArmsId(0))),
        ];
        for (node, (kind, parent, arm)) in p.nodes.iter().zip(shape) {
            if node.node_type != kind as u8
                || node.parent != parent
                || node.arm != arm
                || node.surface.is_some()
                || node.handlers.len != u32::from(kind == NodeType::Pressable)
                || node
                    .handlers
                    .iter()
                    .any(|id| p.handler(id).event != EventKind::Press)
            {
                return None;
            }
            for b in node_bindings(p, &node) {
                if kind == NodeType::Text && b.is_prop(PropId::Text) {
                    title = Some(caption(p, b.expr)?);
                    continue;
                }
                if kind == NodeType::Pressable && b.is_style(StyleId::BackgroundColor) {
                    background = Some(fill(p, b.expr)?);
                    continue;
                }
                let value = crate::literal_value(p, &b)?;
                if kind == NodeType::List && b.is_prop(PropId::Virtualized) {
                    virtualized = matches!(value, Value::Bool(true));
                } else if kind == NodeType::List && b.is_prop(PropId::EstimatedItemHeight) {
                    estimate = Some(value.as_number()?);
                } else if kind == NodeType::Pressable && b.is_style(StyleId::Height) {
                    height = Some(value.as_number()?);
                } else if !(b.is_prop(PropId::AccessibilityRole)
                    || [
                        StyleId::Width,
                        StyleId::Height,
                        StyleId::FlexShrink,
                        StyleId::PositionType,
                        StyleId::Display,
                        StyleId::Appearance,
                        StyleId::TextAlign,
                        StyleId::TextColor,
                        StyleId::FontSize,
                        StyleId::JustifyContent,
                        StyleId::AlignItems,
                    ]
                    .into_iter()
                    .any(|style| b.is_style(style)))
                {
                    return None;
                }
            }
        }
        let height = height?;
        if !virtualized
            || height != estimate?
            || height.fract() != 0.
            || !(1.0..=16384.).contains(&height)
        {
            return None;
        }
        let template = title?;
        let (fixed, selection) = background?;
        let source = if let Some(name) = slot {
            Source::Slot(Bound {
                name,
                fixed,
                template,
                cached: RefCell::default(),
            })
        } else {
            let mut items = Vec::new();
            let mut code = instructions_of(p.code_at(region.subject));
            loop {
                let op = code.next()?.ok()?;
                if op.op == Opcode::List {
                    if op.args[0] != items.len() as u64
                        || items.is_empty()
                        || code.next()?.ok()?.op != Opcode::Return
                        || code.next().is_some()
                    {
                        return None;
                    }
                    break;
                }
                if items.len() >= 65536 {
                    return None;
                }
                items.push(string(p, op)?);
            }
            Source::Literal(expand(&template, fixed, items.into_iter().map(Some))?)
        };
        Some(Self {
            source,
            height: height as i32,
            selection,
        })
    }

    pub fn snapshot<'a>(&self, read: impl Fn(&str) -> Option<&'a Value>) -> Option<Snapshot> {
        let rows = match &self.source {
            Source::Literal(rows) => rows.clone(),
            Source::Slot(slot) => slot.rows(read(&slot.name)?)?,
        };
        let selected = if let Some((name, color)) = &self.selection {
            let n = read(name)?.as_number()?;
            (n.fract() == 0. && n >= 0. && n < rows.len() as f64).then_some((n as usize, *color))
        } else {
            None
        };
        Some(Snapshot {
            live: matches!(self.source, Source::Slot(_)),
            rows,
            height: self.height,
            selected,
        })
    }

    /// Validate the committed input and the exact rendering before resolving an action.
    pub fn current<'a>(
        &self,
        seen: &Snapshot,
        read: impl Fn(&str) -> Option<&'a Value>,
    ) -> Option<&'a [Value]> {
        let Source::Slot(slot) = &self.source else {
            return None;
        };
        let Value::List(current) = read(&slot.name)? else {
            return None;
        };
        let cache = slot.cached.borrow();
        let (items, rows) = cache.as_ref()?;
        (Items::ptr_eq(items, current) && Arc::ptr_eq(rows.as_ref()?, &seen.rows))
            .then_some(current.as_slice())
    }
}

enum Source {
    Literal(Arc<[Row]>),
    Slot(Bound),
}

struct Bound {
    name: String,
    fixed: Option<u32>,
    template: Vec<Part>,
    // Retain the immutable backing list on the worker. Its address alone
    // can be reused after a deletion. Only derived rows leave this thread.
    cached: RefCell<Option<(Items, Option<Arc<[Row]>>)>>,
}
impl Bound {
    fn rows(&self, value: &Value) -> Option<Arc<[Row]>> {
        let Value::List(items) = value else {
            return None;
        };
        let mut cache = self.cached.borrow_mut();
        if let Some((before, table)) = cache.as_ref() {
            if Items::ptr_eq(before, items) {
                return table.clone();
            }
        }
        cache.take();
        if items.is_empty() || items.len() > 65536 {
            return None;
        }
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        let mut budget = 4usize << 20;
        let keys = items.iter().map(|value| {
            let key = value.as_str()?;
            budget = budget.checked_sub(key.len())?;
            seen.insert(key).then_some(key)
        });
        let table = expand(&self.template, self.fixed, keys);
        *cache = Some((items.clone(), table.clone()));
        table
    }
}

fn expand<'a>(
    template: &[Part],
    fixed: Option<u32>,
    items: impl ExactSizeIterator<Item = Option<&'a str>>,
) -> Option<Arc<[Row]>> {
    let mut rows = Vec::with_capacity(items.len());
    let mut bytes = 4usize << 20;
    let mut name = String::new();
    for item in items {
        let item = item?;
        name.clear();
        for part in template {
            let text = match part {
                Part::Text(s) => s.as_ref(),
                Part::Item => item,
                Part::Index => {
                    use std::fmt::Write;
                    let start = name.len();
                    write!(name, "{}", rows.len()).ok()?;
                    bytes = bytes.checked_sub(name.len() - start)?;
                    continue;
                }
            };
            bytes = bytes.checked_sub(text.len())?;
            name.push_str(text);
        }
        let basic = |s: &str| {
            s.len() <= 256
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ')
                && s.bytes().any(|b| b.is_ascii_alphabetic())
        };
        // A plain caption with single interior spaces is already normalized.
        let (caption, original, basic_latin) = if !name.starts_with(' ')
            && !name.ends_with(' ')
            && basic(&name)
            && !name.contains("  ")
        {
            (name.clone(), None, true)
        } else {
            let mut text = String::with_capacity(name.len());
            crate::presentation::append_caption(&mut text, &name, 0);
            text.truncate(text.trim_end_matches(' ').len());
            if text.is_empty() || text.contains(['\0', '\n', '\r', '\u{2028}', '\u{2029}']) {
                return None;
            }
            // Reuse only a short buffer. A long accessible name can take its storage.
            let original = if name.capacity() > 256 {
                let raw = std::mem::take(&mut name);
                (raw != text).then(|| raw.into_boxed_str())
            } else {
                (name != text).then(|| Box::from(name.as_str()))
            };
            let latin = basic(&text);
            (text, original, latin)
        };
        rows.push(Row {
            basic_latin,
            original,
            caption,
            fill: fixed.or_else(|| color(item))?,
        });
    }
    Some(rows.into())
}

#[cfg(test)]
#[path = "program_tests.rs"]
mod tests;
