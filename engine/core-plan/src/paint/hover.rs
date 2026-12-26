//! The look that an element takes while a pointer is over it. The compiler accepts only literals in
//! a `:hover` block, so each look is read once for all mounts of its node.
use super::{literal_declaration, node_bindings, Declaration, PaintField, PaintValue};
use crate::{vocab::StyleId, BindingKey, StyleLink};
use alloc::{boxed::Box, collections::BTreeMap, vec};
use exact_core::{scene_delta::TextNode, style_ir::StyleValue, CoreSession};
use exact_plan::{NodesId, Plan};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Colour {
    /// The element's text colour, under the same pointer.
    Current,
    Pair([u32; 2]),
    /// One plus the schema colour role.
    Role(u8),
}

impl Colour {
    fn of(ink: StyleValue) -> Option<Self> {
        Some(match ink {
            StyleValue::Color(c) => Self::Pair([c; 2]),
            StyleValue::ColorPair(pair) => Self::Pair(pair),
            StyleValue::ColorRole(role) => Self::Role(role),
            _ => return None,
        })
    }
}

/// The properties that a `:hover` block writes. Each replaces the element's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// The declaration of the element that the pointer is over.
    pub owner: u32,
    pub background: Option<Colour>,
    pub borders: [Option<Colour>; 4],
    ink: Option<StyleValue>,
    pub opacity: Option<f32>,
    pub scale: Option<[f32; 2]>,
}

/// The looks of a plan, and which nodes stop an inherited text colour with one of their own.
pub struct Looks {
    /// One look, or one for each mode where a mode changes it.
    by_node: BTreeMap<u32, Box<[Look]>>,
    inks: bool,
}

impl Looks {
    /// `None` for a plan in which no `:hover` block writes anything that a native host draws.
    pub fn new(p: &Plan, parse: StyleLink) -> Option<Self> {
        if !crate::hover_looks(p) {
            return None;
        }
        let owner = p.look_owner();
        let mut by_node = BTreeMap::<u32, Box<[Look]>>::new();
        for row in p.looks.iter().filter(|row| row.held() == 1) {
            let Some(NodesId(owner)) = owner(row) else {
                continue;
            };
            let bare = Look {
                owner,
                ..Look::default()
            };
            let mut looks = vec![bare];
            for id in row.bindings.iter() {
                let b = p.binding(id);
                let value = crate::literal_value(p, &b);
                let declaration =
                    value.and_then(|v| literal_declaration(p, &v, |v| parse(p, &b, v)));
                let Some(declaration) = declaration else {
                    continue;
                };
                #[cfg(exact_theme_modes)]
                if let Declaration::Moded(moded) = &declaration {
                    if looks.len() == 1 {
                        looks = vec![looks[0]; moded.by.len()];
                    }
                    for (look, &at) in looks.iter_mut().zip(&moded.by) {
                        look.write(b.style_id(), moded.values[usize::from(at)].clone());
                    }
                    continue;
                }
                for look in &mut looks {
                    look.write(b.style_id(), declaration.clone());
                }
            }
            // A node shows one look. The block of the node itself goes before one that names it.
            let drawn = looks.iter().any(|look| *look != bare);
            if drawn && (owner == row.node.0 || !by_node.contains_key(&row.node.0)) {
                by_node.insert(row.node.0, looks.into());
            }
        }
        let mut looks = by_node.values().flat_map(|looks| looks.iter());
        let inks = looks.any(|look| look.ink.is_some());
        (!by_node.is_empty()).then_some(Self { by_node, inks })
    }

    /// The look of the box `row` in its own mode.
    pub fn of(&self, declaration: u32, core: &CoreSession, row: &TextNode) -> Option<&Look> {
        let looks = self.by_node.get(&declaration)?;
        looks.get(usize::from(mode(core, row))).or(looks.first())
    }

    /// The look whose text colour a text takes. `sites` are the text and the elements around it,
    /// from the inside out. An element that writes a `color`, and has none in a `:hover` block, ends
    /// the search.
    pub fn ink(
        &self,
        p: &Plan,
        core: &CoreSession,
        row: &TextNode,
        sites: impl Iterator<Item = u32>,
    ) -> Option<(&Look, Colour)> {
        if !self.inks {
            return None;
        }
        for site in sites {
            let look = self.by_node.get(&site).and_then(|looks| looks.first());
            if let Some((look, ink)) = look.and_then(|look| Some((look, look.ink?))) {
                // Each text reads a token in its own mode.
                #[cfg(exact_theme_modes)]
                let ink = match ink {
                    StyleValue::ModeColor(token, _) => core.modes().ink(token, mode(core, row))?,
                    ink => ink,
                };
                return Some((look, Colour::of(ink)?));
            }
            // A generated wrapper has no declaration in the plan.
            let node = p.nodes.get(site as usize);
            if node.is_some_and(|n| node_bindings(p, &n).any(|b| b.is_style(StyleId::TextColor))) {
                return None;
            }
        }
        None
    }
}

/// The mode of a box, which is 0 without modes.
fn mode(core: &CoreSession, row: &TextNode) -> u8 {
    #[cfg(exact_theme_modes)]
    return (row.layout.as_ref()).map_or(core.modes().window, |layout| layout.mode);
    #[cfg(not(exact_theme_modes))]
    {
        let _ = (core, row);
        0
    }
}

impl Look {
    fn write(&mut self, id: Option<StyleId>, declaration: Declaration) {
        let op = match declaration {
            Declaration::Paint(op) => op,
            Declaration::Set(ink) if id == Some(StyleId::TextColor) => {
                self.ink = Some(ink);
                return;
            }
            // An initial value, which here undoes the element's own.
            Declaration::Clear => {
                match id {
                    Some(StyleId::BackgroundColor) => self.background = Some(Colour::Pair([0; 2])),
                    Some(StyleId::Opacity) => self.opacity = Some(1.),
                    Some(StyleId::Scale) => self.scale = Some([1.; 2]),
                    _ => {}
                }
                return;
            }
            _ => return,
        };
        let colour = match op.value {
            PaintValue::Pair(pair) | PaintValue::Accent(pair) => Some(Colour::Pair(pair)),
            PaintValue::Role(role) => Some(Colour::Role(role)),
            PaintValue::Current => Some(Colour::Current),
            _ => None,
        };
        match (op.field, op.value) {
            (PaintField::Background, _) => self.background = colour,
            (PaintField::Border(side @ 0..=3), _) => self.borders[usize::from(side)] = colour,
            (PaintField::Opacity, PaintValue::Opacity(bits)) => {
                self.opacity = Some(f32::from_bits(bits).clamp(0., 1.));
            }
            (PaintField::Scale, PaintValue::Pair(bits)) => {
                self.scale = Some(bits.map(f32::from_bits));
            }
            _ => {}
        }
    }
}
