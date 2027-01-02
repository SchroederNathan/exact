//! The neutral destructive ink for buttons with no authored or grouped ink.
use super::{binding, literal};
use crate::plan::Plan;
use exact_kernel_style::{style::roles, PropId, StyleId};
use exact_plan::{BindingKind, NodesId};
use std::collections::BTreeSet;

pub(crate) fn has_local_color(plan: &Plan, site: usize) -> bool {
    let node = plan.node(NodesId(site as u32));
    crate::plan::bindings(plan, &node).any(|row| {
        row.kind == BindingKind::Style && row.id == StyleId::TextColor as u16
            || row.kind == BindingKind::Prop && row.id == PropId::GroupedAction as u16
    }) || crate::mode::ancestry(plan, crate::mode::parent(plan, &node)).any(|id| {
        literal(plan, id.0 as usize, PropId::ListStyle)
            .is_some_and(|style| matches!(style.as_str(), "grouped" | "inset-grouped"))
    })
}

#[derive(Default)]
pub(crate) struct Ink {
    system: bool,
    own: bool,
    menu: bool,
}

impl Ink {
    pub(crate) fn include(&mut self, plan: &Plan, site: usize) {
        let own = has_local_color(plan, site);
        if own {
            self.own = true;
        } else if super::menu_row(plan, site) {
            self.menu = true;
        } else {
            self.system = true;
        }
    }

    pub(crate) fn append_css(&self, css: &mut String, scheme: Option<&str>, inherited_alert: bool) {
        const ROW: &str =
            ":is([popover][role=menu],[popover][role=menu]>[role=group]:not([popover]))>button";
        if self.menu {
            css.push_str("@layer exact-host{");
            css.push_str(ROW);
            css.push_str("[data-destructive=true]:enabled:not([aria-disabled=true]){");
            Self::red(css, scheme);
            css.push_str("}}");
        }
        if !self.system {
            return;
        }
        let mut selector = String::from("button[data-destructive=true]:enabled");
        if self.own {
            selector.push_str(":not([data-exact-own-ink])");
        }
        if self.menu {
            selector.push_str(&format!(":not({ROW})"));
        }
        css.push_str(&selector);
        css.push('{');
        Self::red(css, scheme.filter(|_| !inherited_alert));
        // An ordinary pressable has an inline reset.
        css.push_str("!important}");
        if let Some(scheme) = scheme.filter(|_| inherited_alert) {
            css.push_str(":where(");
            css.push_str(&selector);
            css.push_str(":not([data-exact-inherit] *)){color-scheme:");
            css.push_str(scheme);
            css.push('}');
        }
    }

    fn red(css: &mut String, scheme: Option<&str>) {
        let id = roles::role("-exact-system-red").expect("the kernel declares the system red role");
        if let Some(scheme) = scheme {
            css.push_str("color-scheme:");
            css.push_str(scheme);
            css.push(';');
        }
        css.push_str("color:var(--exact-system-red,");
        exact_kernel_style::gradient::color_css(css, roles::role_pair(id, roles::Column::Neutral));
        css.push(')');
    }
}

pub(crate) fn live(
    plan: &Plan,
    runner: &exact_core_engine::DevStyleSnapshot,
    ink: &mut Ink,
) -> BTreeSet<NodesId> {
    if !crate::plan::has_prop(plan.bindings.iter(), PropId::Destructive) {
        return BTreeSet::new();
    }
    let fixed_route = !plan.facts.development
        && plan.router.is_some_and(|router| {
            !crate::routes::input(plan)
                && !crate::routes::joined(plan)
                && !crate::active::writable(plan).contains(&router.0)
                && !plan.any_instruction(
                    plan.timers
                        .iter()
                        .map(|timer| timer.action)
                        .chain(plan.eventless_actions())
                        .map(|id| plan.action(id).body)
                        .collect(),
                    |op| {
                        op.op == exact_plan::Opcode::StoreSlot && op.args[0] == u64::from(router.0)
                    },
                )
        });
    let mut selected = plan.unselected();
    let mut arms = if fixed_route {
        crate::regions::selection(plan, runner)
    } else {
        Default::default()
    };
    arms.extend(crate::expr::constant_guards(plan).iter().copied());
    selected.facts.route_arms = Some(arms).into();
    let plan = &selected;
    let mut unreachable = BTreeSet::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        let Some(binding) = binding(plan, site, PropId::Destructive) else {
            continue;
        };
        if !crate::regions::included(plan, node.parent, node.arm) {
            unreachable.insert(NodesId(site as u32));
        } else if !(ink.system && ink.own && ink.menu) {
            let scope = crate::expr::Scope::at_arm(plan, node.arm);
            if !matches!(
                crate::expr::constant(plan, binding.expr, &scope),
                Some(exact_plan::Value::Bool(false))
            ) {
                ink.include(plan, site);
            }
        }
    }
    unreachable
}
