//! Build-time font-stack inspection and shared `font-stacks.json` serialization (`LLP 1019`, `P9`, `P11`).
use exact_plan::value::quote_json;
use exact_plan::Plan;

/// Whether `p` declares any custom font stack (`stacks.len() > 8`), declared font family
/// (`!families.is_empty()`), or bundled font face (`!faces.is_empty()`).
/// Generic-only `font-family` (`system-ui`, `ui-monospace`, `serif`, etc.) uses platform
/// generic font descriptors without linking bundled font discovery (`P9`, `LLP 1019`).
pub fn plan_uses_custom_fonts(p: &Plan) -> bool {
    !p.faces.is_empty() || !p.families.is_empty() || p.stacks.len() > 8
}

/// Whether `p` binds `font-family` (including built-in generic families like `monospace`/`serif`)
/// or `font-style` (`italic`), used by Apple builds to enable `exact_typography` projection.
pub fn plan_uses_font_typography(p: &Plan) -> bool {
    use exact_kernel_style::StyleId::{FontFamily, FontStyle};
    plan_uses_custom_fonts(p) || binds_style(p, &[FontFamily, FontStyle])
}

fn binds_style(p: &Plan, styles: &[exact_kernel_style::StyleId]) -> bool {
    p.bindings.iter().any(|b| {
        b.kind == exact_plan::BindingKind::Style && styles.iter().any(|&id| b.id == id as u16)
    })
}

/// The canvas needs the paragraph's line limit and white space even with the default font.
pub fn plan_uses_android_typography(p: &Plan) -> bool {
    use exact_kernel_style::StyleId::{
        FontVariantNumeric, LetterSpacing, LineClamp, LineHeight, WhiteSpace,
    };
    plan_uses_font_typography(p)
        || crate::plan_uses_paragraphs(p)
        || binds_style(
            p,
            &[
                FontVariantNumeric,
                LetterSpacing,
                LineHeight,
                LineClamp,
                WhiteSpace,
            ],
        )
}

/// Serialize custom font stacks (`index >= 8`) and declared family face records from `plan`
/// into a deterministic JSON document (`{"stacks":{...},"faces":{...}}`) for mobile runtime
/// resolution (`LLP 1019`, `P11`).
pub fn serialize_custom_font_stacks(plan: &Plan) -> Option<Vec<u8>> {
    use exact_plan::StackMemberKind as K;
    fn quoted(text: &str) -> String {
        let mut out = String::new();
        quote_json(text, &mut out);
        out
    }

    let mut stacks = Vec::new();
    for (index, stack) in plan.stacks.iter().enumerate().skip(8) {
        let members = stack
            .members
            .iter()
            .filter_map(|id| {
                let member = plan.stack_member(id);
                match member.kind {
                    K::Family => {
                        let name = plan.str(plan.familie(member.family?).name);
                        (!name.is_empty()).then(|| quoted(name))
                    }
                    generic => Some(quoted(generic.name())),
                }
            })
            .collect::<Vec<_>>();
        if !members.is_empty() {
            stacks.push(format!(r#""{index}":[{}]"#, members.join(",")));
        }
    }
    let mut faces = Vec::new();
    for family in &plan.families {
        if family.faces.len == 0 {
            continue;
        }
        let name = plan.str(family.name);
        if name.is_empty() {
            continue;
        }
        let mut entries = Vec::new();
        for id in family.faces.iter() {
            let face = plan.face(id);
            let source = plan.str(face.source);
            if !source.is_empty() {
                entries.push(format!(
                    r#"{{"source":{},"weight":{},"weightMax":{},"italic":{}}}"#,
                    quoted(source),
                    face.weight,
                    face.weight_max,
                    face.italic
                ));
            }
        }
        if !entries.is_empty() {
            faces.push(format!("{}:[{}]", quoted(name), entries.join(",")));
        }
    }
    if stacks.is_empty() && faces.is_empty() {
        return None;
    }
    let json = format!(
        r#"{{"stacks":{{{}}},"faces":{{{}}}}}"#,
        stacks.join(","),
        faces.join(",")
    );
    Some(json.into_bytes())
}
