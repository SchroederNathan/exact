//! Refuse at opening what a frame would leave out.
use crate::host::admit;
use exact_core_plan::BindingKey;
use exact_motion::Keyframes;
use exact_plan::{Opcode, Plan, Stdlib, StrId};
use exact_schema::{NodeType, PropId, StyleId};

/// The styles that this host draws and the bitmap painter does not.
const DRAWN: [StyleId; 21] = {
    use StyleId::*;
    [
        Translate,
        TranslatePercent,
        // Without a perspective, depth moves nothing.
        TranslateZ,
        Transition,
        Animation,
        FontWeight,
        FontStyle,
        FontFamily,
        FontVariantNumeric,
        LineHeight,
        LetterSpacing,
        LineClamp,
        TextOverflow,
        TextDecorationLine,
        TextWrapStyle,
        Appearance,
        // A frame has no pointer to show, and its text cannot be selected.
        Cursor,
        UserSelect,
        PointerEvents,
        ColorScheme,
        Mode,
    ]
};

/// Whether a frame shows what this property asks for, or has nothing to show for it.
fn shown(prop: PropId) -> bool {
    use PropId::*;
    prop.name().starts_with("accessibility")
        || matches!(
            prop,
            Text | ImageSource
                | Id
                | TestId
                | NativeId
                | Lang
                | Type
                | Disabled
                | DisabledStyled
                | Focusable
                | TabIndex
                | Inert
                | Href
                | SemanticTag
                | NavigationKey
                | NavigationBack
                | HeadTitle
                | HeadDescription
        )
}

pub(super) fn admit(plan: &Plan) -> Result<(), String> {
    if plan.root_settings_required() {
        return Err("remove persist and setLocale. Frames keep no settings".into());
    }
    if exact_core_plan::needs_dialogs(plan) {
        return Err(
            "replace the dialog or popover with a conditional box. Frames draw neither".into(),
        );
    }
    if !plan.modules.is_empty() || !plan.tools.is_empty() || !plan.surfaces.is_empty() {
        return Err(
            "remove native modules, tools and embedded surfaces from an app for frames".into(),
        );
    }
    let answered = |name| exact_plan::host_owned_source(name) && name != "exactViewport";
    let mut asked = plan.resources.iter().map(|row| plan.str(row.source));
    if let Some(name) = asked.find(|name| answered(name)) {
        return Err(format!(
            "remove {name}(). Frames cannot answer it. Pass the value to a root action"
        ));
    }
    if !plan.sounds.is_empty() {
        return Err("remove the sounds. Frames play none".into());
    }
    for row in plan.keyframes.iter() {
        let name = plan.str(row.name);
        let rule =
            Keyframes::parse(plan.str(row.css)).map_err(|e| format!("@keyframes {name}: {e:?}"))?;
        for stop in rule.0.iter() {
            let other = stop
                .values
                .iter()
                .find(|value| !super::motion::plays(value.0));
            let other = other.map(|value| value.0.name());
            if let Some(property) = other.or(stop.transform.as_ref().map(|_| "transform")) {
                return Err(format!(
                    "@keyframes {name} moves {property}. Frames animate opacity, translate and background-color"
                ));
            }
        }
    }
    for node in plan.nodes.iter() {
        let kind = NodeType::from_wire(node.node_type).ok_or("unknown node")?;
        use NodeType::{Control, Head, Image, Pressable, Text, View};
        if !matches!(kind, View | Text | Image | Pressable | Control | Head) {
            return Err(format!(
                "frames cannot draw {}. Use boxes, text, images and buttons",
                kind.name()
            ));
        }
        let bindings = || node.bindings.iter().map(|id| plan.binding(id));
        let control = bindings()
            .find(|b| kind == Control && b.id == PropId::Type as u16 && b.style_id().is_none());
        if kind == Control && control.and_then(|b| b.direct_text(plan)) != Some("button") {
            return Err("frames draw buttons and no other form control".into());
        }
    }
    for binding in plan.bindings.iter() {
        if let Some(style) = binding.style_id() {
            admit::style(
                plan,
                &binding,
                style,
                ("frames", "an app for frames"),
                &DRAWN,
            )?;
        } else if let Some(prop) = PropId::from_wire(binding.id).filter(|prop| !shown(*prop)) {
            return Err(format!("remove {} from an app for frames", prop.name()));
        }
    }
    let refused = admit::instruction(plan, |ins| match ins.op {
        Opcode::Command => {
            let name = plan.str(StrId(ins.args[0] as u32));
            (!matches!(
                name,
                "focus" | "blur" | "preventDefault" | "stopPropagation"
            ))
            .then_some(name)
        }
        Opcode::Call => match Stdlib::from_wire(ins.args[0] as u8)? {
            Stdlib::Frame => Some("frame"),
            Stdlib::Measure => Some("measure"),
            Stdlib::LangOf => Some("langOf"),
            _ => None,
        },
        _ => None,
    });
    refused.map_or(Ok(()), |name| {
        Err(format!("remove {name}(). Frames cannot answer it"))
    })
}
