//! The `transition` that a box declares, and the names in it that a box cannot animate.
use super::*;

/// Sorted by property after applying the last declaration for each property.
#[derive(Clone, Debug, PartialEq)]
pub struct CssList(pub Cow<'static, [(u32, TransitionTiming)]>);

// The literal parser rejects non-finite timing components.
impl Eq for CssList {}

impl CssList {
    // The scene clock owns visibility. Keep it in the choice key even when
    // the two lists give the layer exactly the same timings.
    pub(super) fn layer(&self) -> impl Iterator<Item = &(u32, TransitionTiming)> {
        self.0.iter().filter(|(bit, _)| *bit != VISIBILITY)
    }

    pub(super) fn compatible(&self, other: &Self) -> bool {
        let delays = |&(bit, timing): &(u32, TransitionTiming)| (bit, timing.delay);
        self.layer().map(delays).eq(other.layer().map(delays))
    }

    pub fn apply(&self, policy: &mut Presentation) {
        for &(bit, timing) in self.layer() {
            match bit {
                64 => policy.background = timing,
                128 | LIST_TRANSITION => policy.rotate = timing,
                _ => policy.timing[bit.trailing_zeros() as usize] = timing,
            }
            policy.transitions |= bit;
        }
    }
}

pub(crate) fn transitions(text: &str) -> Option<Transitions> {
    if !cfg!(exact_transitions) {
        return None;
    }
    Transitions::parse(text).ok()
}

/// A list owns the whole layer transform, so it can use the rotation clock.
pub const LIST_TRANSITION: u32 = 256;
const VISIBILITY: u32 = 512;

pub fn transition_properties(plan: &Plan, binding: &BindingsRow) -> u32 {
    if !binding.is_style(StyleId::Transition) {
        return 0;
    }
    let mut found = 0;
    let _ = crate::binding_closed_values(plan, binding, |value| {
        let list = transitions(transition_text(&value)?)?;
        // The last transform declaration wins within one choice. Other properties
        // reserve their clocks even when their duration is zero.
        let mut moving = false;
        for row in list.0 {
            if row.property == TransitionProperty::All {
                // The canvas expands all to individual properties, including rotation.
                found |= 128;
                moving = false;
            } else if row.property == TransitionProperty::Transform {
                moving = row.starts();
            } else {
                found |= box_transition(row.property).unwrap_or(0);
            }
        }
        if moving {
            found |= LIST_TRANSITION;
        }
        Some(())
    });
    found
}

pub fn uses_list_transition(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        crate::vocab::NodeType::from_wire(node.node_type).is_some_and(|ty| ty.svg_tag().is_none())
            && node_bindings(plan, &node).any(|b| b.is_style(StyleId::Transform))
            && node_bindings(plan, &node)
                .any(|b| transition_properties(plan, &b) & LIST_TRANSITION != 0)
    })
}

/// The flag of a property that a box can transition.
fn box_transition(property: TransitionProperty) -> Option<u32> {
    use TransitionProperty::Property as Named;
    Some(match property {
        Named(Property::Scale) => 1,
        Named(Property::Opacity) => 2,
        Named(Property::Translate) => 4,
        Named(Property::Height) => 8,
        Named(Property::BackgroundColor) => 64,
        Named(Property::Rotate) => 128,
        TransitionProperty::Transform => LIST_TRANSITION,
        _ => return None,
    })
}

fn is_svg_transition(property: TransitionProperty) -> bool {
    matches!(property, TransitionProperty::Property(p) if p.is_svg())
}

pub fn css_declaration(_: &Plan, _: &BindingsRow, value: &Value) -> Option<Declaration> {
    declaration(value, false)
}

pub fn canvas_transition(value: &Value) -> Option<Declaration> {
    declaration(value, true)
}

fn declaration(value: &Value, canvas: bool) -> Option<Declaration> {
    let list = transitions(transition_text(value)?)?;
    // A final immediate change cancels earlier visibility timings. Every easing
    // must still be supported before the canvas can play the list.
    let immediate = list
        .matching(Property::Visibility)
        .is_some_and(|row| !row.starts());
    let mut timings = BTreeMap::new();
    for row in list.0 {
        // The box of an `svg` leaves these to its drawing. `names_svg` finds them on other boxes.
        if is_svg_transition(row.property) {
            continue;
        }
        let timing = Presentation::timing(&row)?;
        if canvas && row.property == TransitionProperty::All {
            // A later all supersedes any explicit transform timing.
            timings.remove(&LIST_TRANSITION);
            for property in [
                Property::Scale,
                Property::Opacity,
                Property::Translate,
                Property::Rotate,
            ] {
                timings.insert(
                    box_transition(TransitionProperty::Property(property))?,
                    timing,
                );
            }
            if !immediate {
                if !cfg!(exact_visibility_motion) || timing.curve > 4 {
                    return None;
                }
                timings.insert(VISIBILITY, timing);
            }
            continue;
        }
        // An immediate transform must leave the shared clock to rotate.
        if canvas
            && row.property == TransitionProperty::Transform
            && !row.starts()
            && timings.contains_key(&128)
        {
            timings.remove(&LIST_TRANSITION);
            continue;
        }
        if immediate && row.property == TransitionProperty::Property(Property::Visibility) {
            continue;
        }
        if row.property == TransitionProperty::Property(Property::Visibility) {
            if !cfg!(exact_visibility_motion) || timing.curve > 4 {
                return None;
            }
            timings.insert(VISIBILITY, timing);
        } else {
            timings.insert(box_transition(row.property)?, timing);
        }
    }
    Some(Declaration::Transition(CssList(Cow::Owned(
        timings.into_iter().collect(),
    ))))
}

/// Properties an Apple host cannot animate on a box. An `svg` can own the drawing
/// properties, so name them only when nothing else explains the refusal.
pub fn refused_transitions(plan: &Plan, binding: &BindingsRow) -> Vec<&'static str> {
    let (mut refused, mut drawing, mut timed) = (Vec::new(), Vec::new(), true);
    crate::binding_closed_values(plan, binding, |value| {
        for row in transitions(transition_text(&value)?)?.0 {
            timed &= Presentation::timing(&row).is_some();
            let names = match row.property {
                p if is_svg_transition(p) => &mut drawing,
                p if box_transition(p).is_none() => &mut refused,
                _ => continue,
            };
            if !names.contains(&row.property.css_name()) {
                names.push(row.property.css_name());
            }
        }
        Some(())
    });
    // Visibility can fail the node check even when the list itself is valid.
    // If the list fails, report its unsupported properties or timing instead.
    if cfg!(exact_visibility_motion)
        && refused.contains(&"visibility")
        && !uikit_carries(plan, binding)
    {
        refused.retain(|name| *name != "visibility");
    }
    if refused.is_empty() && timed {
        return drawing;
    }
    refused
}

/// Whether a list that the binding can choose names a value of a drawing.
pub(crate) fn names_svg(plan: &Plan, binding: &BindingsRow) -> bool {
    names(plan, binding, Property::is_svg)
}

/// Whether a box animates its `height`.
pub fn uses_height_transition(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| {
        b.is_style(StyleId::Transition) && names(plan, &b, |p| matches!(p, Property::Height))
    })
}

pub(super) fn names(plan: &Plan, binding: &BindingsRow, wanted: impl Fn(Property) -> bool) -> bool {
    let mut named = false;
    crate::binding_closed_values(plan, binding, |value| {
        let list = transitions(transition_text(&value)?)?;
        named |= list
            .0
            .iter()
            .any(|t| matches!(t.property, TransitionProperty::Property(p) if wanted(p)));
        Some(())
    });
    named
}
