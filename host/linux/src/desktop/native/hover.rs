//! What a control draws while the pointer is over it or over an element around it. GTK keeps the
//! state and draws the look from the style sheet of the widget, so the worker takes no turn.
use super::*;
use exact_motion::{Easing, Property as Slot, StepPosition, TimingFunction, TransitionProperty};
use exact_scene::{motion::hover_flag as flag, ColourRole, HoverFeedback, Snapshot};

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::desktop) struct Hover {
    /// The element whose hover shows the paint, where that is not the control.
    over: Option<u32>,
    /// The same for the text colour.
    ink_over: Option<u32>,
    /// The same for the sides of the border that follow the control's own colour.
    edge_over: Option<u32>,
    /// `edge_over` is inside `over`.
    edge_inside: bool,
    flags: u32,
    opacity: f32,
    scale: [f32; 2],
    background: u32,
    borders: [u32; 4],
    ink: u32,
}

/// The element that is `up` levels above `node`.
fn above(scene: &Snapshot, node: u32, up: u32) -> Option<u32> {
    std::iter::successors(Some(node), |&id| scene.parent(id)).nth(up as usize)
}

/// The elements over which the pointer changes something, other than themselves.
pub(in crate::desktop) fn owners(scene: &Snapshot) -> std::collections::HashSet<u32> {
    let rows = scene.rows::<HoverFeedback>().values();
    rows.flat_map(|(row, _)| {
        let paint = (row.flags & !flag::HAS_INK != 0).then_some(row.up);
        let ink = (row.flags & flag::HAS_INK != 0).then_some(row.ink_up);
        [paint, ink].into_iter().flatten().map(|up| (row.node, up))
    })
    .filter(|&(_, up)| up != 0)
    .filter_map(|(node, up)| above(scene, node, up))
    .collect()
}

/// The element over which the pointer changes the colour of the text `node`.
pub(in crate::desktop) fn ink_owner(scene: &Snapshot, node: u32) -> Option<u32> {
    let (row, _) = scene.row::<HoverFeedback>(node)?;
    (row.flags & flag::HAS_INK != 0).then(|| above(scene, node, row.ink_up))?
}

impl Hover {
    /// `text` is the node whose colour the caption takes: the control or a text inside it.
    pub fn read(
        scene: &Snapshot,
        palette: crate::paint::Palette,
        node: u32,
        text: u32,
        owner: bool,
    ) -> Option<Box<Self>> {
        let row = |id| scene.row::<HoverFeedback>(id).map(|(row, _)| *row);
        let own = row(node).unwrap_or_default();
        let caption = row(text).unwrap_or_default();
        // The system's colours replace the app's under a pointer too.
        let colours = palette.contrast().is_none();
        let pick = |light, dark, role: u32| {
            let role = ColourRole::of(role & 255).and_then(|role| palette.role(role));
            role.unwrap_or_else(|| palette.pick([light, dark]))
        };
        let mut hover = Self {
            flags: own.flags & !flag::HAS_INK | caption.flags & flag::HAS_INK,
            opacity: own.opacity,
            scale: [own.scale_x, own.scale_y],
            ..Self::default()
        };
        if !colours {
            hover.flags &= flag::HAS_OPACITY | flag::HAS_SCALE;
        }
        if hover.flags == 0 {
            return owner.then(|| Box::new(hover));
        }
        let over = |id, up| above(scene, id, up).filter(|&id| id != node && id != text);
        hover.over = over(node, own.up);
        hover.ink_over = over(text, caption.ink_up);
        hover.edge_over = over(node, own.ink_up);
        hover.edge_inside = own.ink_up < own.up;
        hover.ink = pick(caption.ink_light, caption.ink_dark, caption.roles >> 8);
        hover.background = pick(own.bg_light, own.bg_dark, own.roles);
        let sides = [
            (own.top_light, own.top_dark),
            (own.right_light, own.right_dark),
            (own.bottom_light, own.bottom_dark),
            (own.left_light, own.left_dark),
        ];
        let own_ink = pick(own.ink_light, own.ink_dark, own.roles >> 8);
        for (side, (light, dark)) in sides.into_iter().enumerate() {
            hover.borders[side] = if own.flags & 1 << (flag::INK_SIDE_SHIFT + side as u32) != 0 {
                own_ink
            } else {
                pick(light, dark, own.border_roles >> (8 * side))
            };
        }
        Some(Box::new(hover))
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn inks(&self) -> bool {
        self.has(flag::HAS_INK)
    }

    pub fn fades(&self) -> bool {
        self.has(flag::HAS_OPACITY)
    }

    pub fn scales(&self) -> bool {
        self.has(flag::HAS_SCALE)
    }

    /// The style sheet of a control whose resting look is `rest`.
    fn sheet(&self, c: &Control, mut rest: String) -> String {
        let timing = transitions(c.motion.as_deref());
        if self.fades() {
            write!(rest, " opacity: {};", c.meta.opacity.clamp(0., 1.)).unwrap();
        }
        if self.scales() {
            let [x, y] = c.motion.as_ref().map_or([1.; 2], |m| m.scale());
            write!(rest, " transform: scale({x}, {y});").unwrap();
        }
        if let Some(ink) = c.ink.filter(|_| self.inks()) {
            write!(rest, " color: #{ink:08x};").unwrap();
        }
        let border = c.background.unwrap_or_default();
        let sides = |shift| (self.flags >> shift) & 15;
        let mut paint = String::new();
        if self.has(flag::HAS_BG) {
            write!(paint, "background: #{:08x};", self.background).unwrap();
            if c.background.is_some_and(|p| p.background_light & 255 == 0) {
                push_radii(&mut paint, &border);
            }
        }
        if self.fades() {
            write!(paint, " opacity: {};", self.opacity).unwrap();
        }
        if self.scales() {
            let [x, y] = self.scale;
            write!(paint, " transform: scale({x}, {y});").unwrap();
        }
        let (own, inked) = (sides(flag::HAS_SIDE_SHIFT), sides(flag::INK_SIDE_SHIFT));
        let mut ink = String::new();
        if self.inks() {
            write!(ink, "color: #{:08x};", self.ink).unwrap();
        }
        // One property holds all four sides. The pointer is over the outer of two elements
        // whenever it is over the inner one, so the inner rule holds the sides of both and
        // comes last.
        let edges = |css: &mut String, changed: u32| {
            if changed != 0 {
                push_insets(css, &self.bordered(border, changed));
            }
        };
        let both = own | inked;
        edges(&mut paint, if self.edge_inside { own } else { both });
        let mut edge = String::new();
        if inked != 0 {
            edges(&mut edge, if self.edge_inside { both } else { inked });
        }
        let mut css = format!("* {{{rest} transition: {timing};}}");
        let mut rules = [
            (self.ink_over, ink),
            (self.edge_over, edge),
            (self.over, paint),
        ];
        if self.edge_inside {
            rules.reverse();
        }
        for (over, properties) in rules {
            if properties.is_empty() {
                continue;
            }
            let id = over.unwrap_or(c.target.node);
            let inside = if over.is_some() { " *" } else { "" };
            write!(
                css,
                "\n.{}:hover:not(:disabled){inside} {{{properties} transition: {timing};}}",
                class(id)
            )
            .unwrap();
        }
        css
    }

    fn bordered(&self, mut paint: exact_scene::Paint, changed: u32) -> exact_scene::Paint {
        let sides = [
            &mut paint.top_light,
            &mut paint.right_light,
            &mut paint.bottom_light,
            &mut paint.left_light,
        ];
        for (side, colour) in sides.into_iter().enumerate() {
            if changed & 1 << side != 0 {
                *colour = self.borders[side];
            }
        }
        paint
    }
}

/// The style class that says which element a widget shows.
fn class(node: u32) -> String {
    format!("exact-over-{node}")
}

/// Give the widget its resting look and the one under a pointer.
pub(super) fn apply(background: &mut Background, w: &Widget, c: &Control, rest: String) {
    let name = class(c.target.node);
    if c.hover.is_some() {
        w.add_css_class(&name);
    } else if w.has_css_class(&name) {
        w.remove_css_class(&name);
    }
    match c.hover.as_ref().filter(|h| h.flags != 0) {
        Some(hover) => background.style(w, hover.sheet(c, rest)),
        None => background.apply(w, rest),
    }
}

/// The opacity of the widget itself. A style sheet holds one that changes under the pointer.
pub(in crate::desktop) fn widget_opacity(c: &Control) -> f64 {
    if c.hover.as_ref().is_some_and(|h| h.fades()) {
        1.
    } else {
        c.meta.opacity.clamp(0., 1.).into()
    }
}

/// The element's `transition` for each property that a look changes.
fn transitions(motion: Option<&motion::Motion>) -> String {
    let Some(motion) = motion else {
        return "none".into();
    };
    let slots = [
        ("background-color", Some(Slot::BackgroundColor)),
        ("color", Some(Slot::Color)),
        ("opacity", Some(Slot::Opacity)),
        ("transform", Some(Slot::Scale)),
        // The sides of a border are inset shadows.
        ("box-shadow", None),
    ];
    let mut css = String::new();
    for (name, slot) in slots {
        let list = &motion.transitions().0;
        let row = list.iter().rev().find(|t| match slot {
            Some(slot) => t.property.covers(slot),
            None => {
                t.property == TransitionProperty::BorderColor
                    || t.property.covers(Slot::BorderTopColor)
            }
        });
        let Some(row) = row else { continue };
        let (duration, easing) = match &row.timing {
            TimingFunction::Easing(easing) => (row.duration, easing.clone()),
            TimingFunction::Spring(spring) => spring.easing(),
        };
        if duration + row.delay <= 0. {
            continue;
        }
        let comma = if css.is_empty() { "" } else { ", " };
        write!(
            css,
            "{comma}{name} {duration}s {} {}s",
            curve(&easing),
            row.delay
        )
        .unwrap();
    }
    if css.is_empty() {
        css.push_str("none");
    }
    css
}

/// GTK reads every CSS easing but `linear()`. Its nearest curve starts fast and settles.
fn curve(easing: &Easing) -> String {
    match easing {
        Easing::Linear => "linear".into(),
        Easing::Ease => "ease".into(),
        Easing::EaseIn => "ease-in".into(),
        Easing::EaseOut | Easing::PiecewiseLinear(_) => "ease-out".into(),
        Easing::EaseInOut => "ease-in-out".into(),
        Easing::CubicBezier { x1, y1, x2, y2 } => format!("cubic-bezier({x1}, {y1}, {x2}, {y2})"),
        Easing::Steps { count, position } => {
            let side = if *position == StepPosition::JumpStart {
                "start"
            } else {
                "end"
            };
            format!("steps({count}, {side})")
        }
    }
}
