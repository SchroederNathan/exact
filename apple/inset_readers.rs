//! One selection for a fixed plan at build time and a reusable host at load time.
use exact_core_plan::{node_bindings, BindingKey};
use exact_plan::bytecode::instructions_of;
use exact_schema::{PropId, StyleId};

#[repr(C)]
#[derive(Default)]
pub struct InsetReaders {
    pub routed: bool,
    pub controller: bool,
    pub regions: bool,
    pub padding: bool,
    pub scroll_credit: bool,
    pub dynamic_padding: bool,
    pub reserved: bool,
}

pub(crate) fn grouped_section_top(value: &str) -> bool {
    matches!(
        value,
        "-exact-grouped-section-top-first" | "-exact-grouped-section-top"
    )
}

pub fn inset_readers(plan: &exact_plan::Plan) -> InsetReaders {
    use StyleId::{PaddingBottom, PaddingLeft, PaddingRight, PaddingTop};
    let reserved = exact_core_plan::geometry_reserved(plan);
    let mut result = InsetReaders {
        reserved,
        controller: reserved || geometry_observations(plan, false),
        regions: geometry_observations(plan, true),
        ..Default::default()
    };
    for binding in plan.bindings.iter() {
        if binding.kind != exact_plan::BindingKind::Prop {
            continue;
        }
        result.routed |= plan.router.is_some() && binding.is_prop(PropId::NavigationBack);
        if exact_schema::safe_area::SCROLL_PROPERTIES
            .iter()
            .any(|&key| binding.is_prop(key))
        {
            result.controller = true;
            result.scroll_credit |= binding.is_prop(PropId::ScrollContentInset);
        }
    }
    // A transparent bar clears only its own named scroller, even without CSS padding.
    if result.routed
        && plan.nodes.iter().any(|node| {
            let mut clear = false;
            let mut scroll = false;
            for b in node_bindings(plan, &node) {
                if b.is_prop(PropId::NavigationBar) {
                    clear = b.direct_text(plan).is_none_or(|s| s == "transparent");
                }
                scroll |= b.is_prop(PropId::NavigationScroll);
            }
            clear && scroll
        })
    {
        result.controller = true;
        result.scroll_credit = true;
    }
    style_reads(plan, |id, code, text| {
        let region = exact_kernel_style::style::env::reads_local_region(text);
        let local =
            region || reads_local_safe_area(text) || text.contains("--exact-keyboard-inset-bottom");
        result.regions |= region;
        result.controller |= local
            || result.routed && (grouped_section_top(text) || text == "-exact-grouped-card-inset");
        if local || reads_window_safe_area(text) {
            result.padding = true;
            if matches!(
                StyleId::from_bit(id.into()),
                Some(PaddingTop | PaddingBottom | PaddingLeft | PaddingRight)
            ) {
                result.scroll_credit = true;
                result.dynamic_padding |=
                    exact_core_plan::native_tables::literal_string(plan, code).is_none();
            }
        }
        result.regions && result.dynamic_padding
    });
    result
}

pub(crate) fn geometry_observations(plan: &exact_plan::Plan, regions_only: bool) -> bool {
    plan.resources.iter().any(|row| {
        plan.str(row.source) == "exactGeometry"
            && plan.type_(row.ty).fields.iter().any(|field| {
                let field = plan.field(field);
                plan.str(field.name) == "observations"
                    && (!regions_only
                        || plan.type_(field.ty).elem.is_some_and(|ty| {
                            plan.type_(ty).fields.iter().any(|id| {
                                matches!(
                                    plan.str(plan.field(id).name),
                                    "safeAreaCorners"
                                        | "layoutMargins"
                                        | "layoutMarginsCorners"
                                        | "readableContent"
                                        | "readableContentCorners"
                                )
                            })
                        }))
            })
    })
}

pub(crate) fn reads_local_safe_area(text: &str) -> bool {
    text.contains(exact_kernel_style::style::env::LOCAL_PREFIX)
}

pub(crate) fn reads_window_safe_area(text: &str) -> bool {
    text.split("env(").skip(1).any(|body| {
        let name = body.trim_start();
        name.starts_with("safe-area-inset-")
            || exact_kernel_style::style::env::Region::ALL
                .iter()
                .any(|region| name.starts_with(region.prefix()))
    })
}

pub(crate) fn style_reads(
    plan: &exact_plan::Plan,
    mut reads: impl FnMut(u16, exact_plan::Code, &str) -> bool,
) -> bool {
    use exact_plan::{BindingKind, Operand, StrId};
    plan.bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Style)
        .any(|b| {
            instructions_of(plan.code_at(b.expr)).flatten().any(|i| {
                i.op.operands().iter().zip(i.args).any(|(kind, arg)| {
                    matches!(kind, Operand::Str) && reads(b.id, b.expr, plan.str(StrId(arg as u32)))
                })
            })
        })
}
