//! The labels of a GTK window, with the text that the worker measured.
use super::*;
pub(super) use crate::shaped::*;
#[cfg(feature = "wayland-desktop")]
use exact_core_engine::ParagraphFacts;
use exact_scene::{Role, Text};

pub(super) fn theme_row(skip: bool) -> f32 {
    // Only text, fields and symbols use the theme's row height.
    if skip {
        return 0.;
    }
    let vertical = gtk4::Orientation::Vertical;
    Button::with_label("M")
        .measure(vertical, -1)
        .0
        .max(Entry::new().measure(vertical, -1).0) as f32
}

pub(super) fn runs(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    palette: crate::paint::Palette,
    node: u32,
    title: &mut String,
) -> Vec<Run> {
    let hover = native::hover::ink_owner(scene, node);
    let mut runs = Vec::new();
    let mut first = Some((node, palette));
    let mut stack = Vec::new();
    while let Some((id, inherited)) = first.take().or_else(|| stack.pop()) {
        let Some(item) = scene.item(id) else { continue };
        if id != node && scene.display_none(id) {
            continue;
        }
        let palette = inherited.enter(companion, id);
        stack.extend(item.children.iter().rev().map(|&id| (id, palette)));
        let Some((_, raw)) = scene.row::<Text>(id) else {
            continue;
        };
        let Some(m) = companion.nodes.get(&id) else {
            continue;
        };
        if id == node && item.children.is_empty() && raw.len() <= 128 {
            title.reserve(raw.len());
            runs.reserve_exact(1);
        }
        exact_core_plan::presentation::append_caption(title, raw, m.white_space);
        // A run that changes with the whole text takes its colour from the widget.
        let follows = hover.is_some() && native::hover::ink_owner(scene, id) == hover;
        runs.push(from_meta(
            m,
            title.len() as u32,
            palette.text_ink(scene, id).filter(|_| !follows),
            language(scene, id),
        ));
    }
    let space = companion.nodes.get(&node).map(|m| m.white_space);
    if !matches!(space, Some(2 | 3)) {
        title.truncate(title.trim_end_matches(' ').len());
    }
    runs
}

pub(super) fn attrs(c: &Control) -> pango::AttrList {
    let attrs = pango::AttrList::new();
    let mut start = 0;
    for run in &c.runs {
        run.apply(&attrs, start);
        start = run.end;
    }
    if c.runs.is_empty() {
        let ink = c
            .ink
            .filter(|_| !c.hover.as_ref().is_some_and(|h| h.inks()));
        let mut run = from_meta(&c.meta, u32::MAX, ink, c.language);
        run.face.size = c.font.unwrap_or_default();
        if let Some(style) = c.style {
            run.face.weight = style.weight as u16;
        }
        run.apply(&attrs, 0);
    }
    if c.role == Role::Link {
        attrs.insert(pango::AttrInt::new_underline(pango::Underline::Single));
    }
    attrs
}

/// Break a presenter's own layout exactly where the measurement did, and
/// return how far across its width the text sits.
#[cfg(feature = "wayland-desktop")]
pub(super) fn fit(layout: &pango::Layout, c: &Control, width: f32) -> (f32, ParagraphFacts) {
    let face = c
        .meta
        .paragraph
        .or_else(|| c.runs.first().map(|r| r.face))
        .unwrap_or_default();
    let alignment = c.style.map_or(0, |s| s.alignment);
    (
        crate::shaped::fit(layout, &c.meta, &face, alignment, width),
        face,
    )
}

pub(super) fn draw_caption(
    snapshot: &gtk4::Snapshot,
    rect: crate::Rect,
    layout: &pango::Layout,
    ink: &gdk::RGBA,
) {
    layout.set_width(rect.w.saturating_mul(pango::SCALE));
    let (_, logical) = layout.pixel_extents();
    // A right-to-left line already has an offset inside its layout.
    let x = rect.x + (rect.w - logical.width()).div_euclid(2) - logical.x();
    let y = rect.y + (rect.h - logical.height()).div_euclid(2) - logical.y();
    snapshot.save();
    snapshot.translate(&graphene::Point::new(x as f32, y as f32));
    snapshot.append_layout(layout, ink);
    snapshot.restore();
}

pub(super) fn apply(label: &Label, c: &Control) {
    let attrs = attrs(c);
    if label.attributes().as_ref() != Some(&attrs) {
        label.set_attributes(Some(&attrs));
    }
    if c.kind != Kind::Text {
        return;
    }
    let face = c.meta.paragraph.unwrap_or_default();
    let wrap = !matches!(c.meta.white_space, 1 | 2);
    label.set_wrap(wrap);
    label.set_wrap_mode(pango::WrapMode::WordChar);
    label.set_lines(if face.clamp == 0 {
        -1
    } else {
        face.clamp.min(i32::MAX as u32) as i32
    });
    label.set_ellipsize(if face.clamp != 0 || !wrap {
        ellipsize(&c.meta)
    } else {
        pango::EllipsizeMode::None
    });
    label.set_max_width_chars(1);
    label.set_selectable(!c.meta.pointer_ignored);
    // A selectable label can trap Tab even when its focusable flag is off.
    label.set_can_focus(false);
    let alignment = c.style.map_or(0, |s| s.alignment);
    label.set_xalign(crate::font::xalign(alignment, face.rtl == Some(true)));
    if face.balance {
        let layout = label.layout().copy();
        layout.set_width(units(c.rect.w as f32));
        label.set_width_request(balanced(&layout, c.rect.w));
    }
}

#[cfg(test)]
#[path = "../../tests/desktop/text.rs"]
mod tests;
