//! What a host draws on a node while a pointer is over it or over an element around it, without
//! a turn of the engine.
use super::*;
use exact_core_plan::paint::{
    hover::{Colour, Looks},
    PaintInputs,
};
use exact_scene::{motion::hover_flag as flag, HoverFeedback};

type Ink = ([u32; 2], u32);

/// `currentcolor` where no text colour is set.
#[cfg(exact_no_scene_colours)]
const CANVAS_TEXT: Ink = ([0x0000_00ff, 0xffff_ffff], 0);
#[cfg(not(exact_no_scene_colours))]
const CANVAS_TEXT: Ink = ([0; 2], exact_scene::ColourRole::CanvasText as u32);

/// A light and dark pair, or a role, with `own` as the element's text colour.
fn resolve(colour: Colour, own: Ink) -> Ink {
    match colour {
        Colour::Pair(pair) => (pair, 0),
        Colour::Role(role) => ([0; 2], role.into()),
        Colour::Current => own,
    }
}

impl<const SELECT: u32> Sites<SELECT> {
    pub(super) fn hover_row(
        &self,
        looks: &Looks,
        core: &exact_core::CoreSession,
        row: &TextNode,
        site: Site,
        node: u32,
        paint: Option<&PaintInputs<'_>>,
    ) -> Option<HoverFeedback> {
        let above = |&id: &SlotId| core.layout_output(id)?.parent;
        let sites = || {
            let boxes = core::iter::successors(Some(row.id), above);
            boxes.map(|id| self.site(core, id).map_or(u32::MAX, |(_, s)| s.declaration))
        };
        let distance = |owner| sites().position(|site| site == owner).map(|up| up as u32);
        let look = looks
            .of(site.declaration, core, row)
            .and_then(|look| Some((look, distance(look.owner)?)));
        let ink = looks
            .ink(&self.plan, core, row, sites())
            .and_then(|(look, ink)| Some((distance(look.owner)?, ink)));
        if look.is_none() && ink.is_none() {
            return None;
        }
        let mut out = HoverFeedback {
            node,
            opacity: 1.,
            scale_x: 1.,
            scale_y: 1.,
            ..Default::default()
        };
        if let Some((up, ink)) = ink {
            (out.flags, out.ink_up) = (flag::HAS_INK, up);
            let ([light, dark], role) = resolve(ink, CANVAS_TEXT);
            (out.ink_light, out.ink_dark) = (light, dark);
            out.roles |= role << 8;
            // A border without a colour of its own is drawn in the text's.
            for side in 0..4 {
                if paint.is_none_or(|p| p.borders[side].is_none() && p.roles[side + 1] == 0) {
                    out.flags |= 1 << (flag::INK_SIDE_SHIFT + side as u32);
                }
            }
        }
        let Some((look, up)) = look else {
            return Some(out);
        };
        out.up = up;
        if let Some(opacity) = look.opacity {
            out.flags |= flag::HAS_OPACITY;
            out.opacity = opacity;
        }
        if let Some([x, y]) = look.scale {
            out.flags |= flag::HAS_SCALE;
            (out.scale_x, out.scale_y) = (x, y);
        }
        let own = row.layout.filter(|l| l.text.colour());
        let own = own.map_or(CANVAS_TEXT, |l| {
            let role = if l.text.role_ink() { l.color } else { 0 };
            (l.text.ink(l.color, l.dark), role)
        });
        if let Some(background) = look.background {
            let ([light, dark], role) = resolve(background, own);
            out.flags |= flag::HAS_BG;
            (out.bg_light, out.bg_dark) = (light, dark);
            out.roles |= role;
        }
        let sides = [
            (&mut out.top_light, &mut out.top_dark),
            (&mut out.right_light, &mut out.right_dark),
            (&mut out.bottom_light, &mut out.bottom_dark),
            (&mut out.left_light, &mut out.left_dark),
        ];
        for (side, (colour, (light, dark))) in look.borders.into_iter().zip(sides).enumerate() {
            let Some(colour) = colour else {
                continue;
            };
            let follows = flag::INK_SIDE_SHIFT + side as u32;
            out.flags &= !(1 << follows);
            if colour == Colour::Current && ink.is_some() {
                out.flags |= 1 << follows;
                continue;
            }
            let ([l, d], role) = resolve(colour, own);
            (*light, *dark) = (l, d);
            out.flags |= 1 << (flag::HAS_SIDE_SHIFT + side as u32);
            out.border_roles |= role << (8 * side);
        }
        Some(out)
    }
}
