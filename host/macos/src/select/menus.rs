//! Whether a plan has groups in its toolbar or menus, submenus, or menus on paragraphs.

use super::*;

// A permanent non-button rules out the whole row. An optional one can disappear.
pub(super) fn toolbar_groups(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    use exact_core_plan::{
        button, button_box, literal_text, native_bars, node_bindings, ComponentCache, Mounts,
    };
    use std::collections::BTreeSet;
    if plan.router.is_none() {
        return false;
    }
    let mut index = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut index);
    let bars = native_bars(plan, &mounts);
    let mut actions = BTreeSet::new();
    let mut mixed = BTreeSet::new();
    mounts.visit_child_sites(|id, parent, _| {
        let row = plan.node(parent);
        if !can_have_role(plan, &row, "group") {
            return;
        }
        let child = plan.node(id);
        let display = node_bindings(plan, &child)
            .filter(|b| b.is_style(StyleId::Display))
            .last();
        if display.is_some_and(|b| b.direct_text(plan) == Some("none")) {
            return;
        }
        if (button(plan, &child) || button_box(plan, &child))
            && !matches!(
                literal_text(plan, &child, PropId::AccessibilityRole),
                Some("menuitemradio" | "menuitemcheckbox" | "link")
            )
        {
            actions.insert(parent);
        } else if child.arm == row.arm && display.is_none_or(|b| b.direct_text(plan).is_some()) {
            mixed.insert(parent);
        }
    });
    actions.difference(&mixed).any(|&id| {
        let row = plan.node(id);
        let style = |key| {
            node_bindings(plan, &row)
                .filter(|b| b.is_style(key))
                .last()
                .and_then(|b| b.direct_text(plan))
        };
        last_prop(plan, &row, PropId::AccessibilityLabel)
            .is_some_and(|b| b.direct_text(plan).is_none_or(|s| !s.trim().is_empty()))
            && style(StyleId::Display).is_none_or(|s| s == "flex")
            && style(StyleId::FlexDirection).is_none_or(|s| s == "row")
            && mounts.ancestors(&row).iter().any(|id| bars.contains(id))
    })
}

pub(super) fn menu_groups(plan: &Plan, page: bool) -> bool {
    (page
        || selection::menu_commands(plan)
        || plan_uses_menu_placement(plan, "status")
        || selection::native_property(plan, &[PropId::ContextPopover]))
        && role_inside(plan, "group", "menu")
}

pub(super) fn can_have_role(plan: &Plan, node: &exact_plan::NodesRow, role: &str) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    last_prop(plan, node, PropId::AccessibilityRole).is_some_and(|binding| {
        let mut found = false;
        let closed = exact_core_plan::closed_string_words(plan, &binding, |name| {
            found |= matches!(Role::authored(name), Ok(Some(r)) if r.name() == role);
        });
        found || !closed
    })
}

pub(super) fn role_inside(plan: &Plan, child: &str, parent: &str) -> bool {
    if !selection::has_role(plan, &[child]) || !selection::has_role(plan, &[parent]) {
        return false;
    }
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    plan.nodes.iter().any(|node| {
        can_have_role(plan, &node, child)
            && mounts
                .ancestors(&node)
                .into_iter()
                .any(|id| can_have_role(plan, &plan.node(id), parent))
    })
}

pub(super) enum Placement {
    Bar,
    Status,
    Page,
}

// Match literal targets at build time. A computed id can name any mounted menu.
pub(super) fn menu_popovers(plan: &Plan, placement: Placement) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    use PropId::*;
    let status = matches!(placement, Placement::Status);
    if (matches!(placement, Placement::Bar) && !selection::menu_commands(plan))
        || (!status && !selection::has_role(plan, &["menu"]))
    {
        return false;
    }
    plan.nodes.iter().any(|node| {
        let prop = |id| last_prop(plan, &node, id);
        let place = prop(MenuPlacement)
            .and_then(|b| b.direct_text(plan))
            .unwrap_or_default();
        if matches!(placement, Placement::Page) {
            if !exact_core_plan::button(plan, &node) && !exact_core_plan::button_box(plan, &node) {
                return false;
            }
        } else if status {
            if place.trim() != "status" {
                return false;
            }
        } else if !place.split_whitespace().any(|word| {
            !matches!(
                word,
                "none" | "status" | "dock" | "search" | "separator" | "selection" | "only"
            )
        }) {
            return false;
        }
        let target = if let Some(target) = prop(Popovertarget) {
            if prop(Popovertargetaction).is_some_and(|b| {
                b.direct_text(plan)
                    .is_some_and(exact_core_plan::native_tables::is_popover_hide_action)
            }) {
                return false;
            }
            target
        } else if let Some(target) = prop(Commandfor) {
            if prop(Command).is_none_or(|b| {
                b.direct_text(plan).is_some_and(|cmd| {
                    !cmd.eq_ignore_ascii_case("show-popover")
                        && !cmd.eq_ignore_ascii_case("toggle-popover")
                })
            }) {
                return false;
            }
            target
        } else {
            return false;
        };
        plan.nodes.iter().any(|candidate| {
            let prop = |id| last_prop(plan, &candidate, id);
            let Some(mode) = prop(Popover) else {
                return false;
            };
            // An explicit closedby overrides the mode's default in the scene.
            if matches!(placement, Placement::Page) {
                let dismissible = match prop(Closedby) {
                    Some(by) => by.direct_text(plan).is_none_or(|value| value == "any"),
                    None => mode.direct_text(plan).is_none_or(|value| {
                        value.is_empty()
                            || value.eq_ignore_ascii_case("auto")
                            || value.eq_ignore_ascii_case("hint")
                    }),
                };
                if !dismissible {
                    return false;
                }
            }
            let role = if status {
                !prop(AccessibilityRole)
                    .and_then(|role| role.direct_text(plan))
                    .is_some_and(|role| role.eq_ignore_ascii_case("menu"))
            } else {
                can_have_role(plan, &candidate, "menu")
            };
            role && prop(Id).is_some_and(|b| {
                b.direct_text(plan)
                    .zip(target.direct_text(plan))
                    .is_none_or(|(a, b)| a == b)
            })
        })
    })
}

pub(super) fn paragraph_menus(plan: &Plan) -> bool {
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    plan.nodes.iter().enumerate().any(|(i, node)| {
        let id = exact_plan::NodesId(i as u32);
        exact_core_plan::selectable_text::<{ u32::MAX }>(plan, id, AdmissionHost::AppKit)
            && (exact_core_plan::text_context_menu(plan, &node)
                || mounts.ancestors(&node).into_iter().any(|id| {
                    let parent = plan.node(id);
                    exact_core_plan::handles(plan, &parent, EventKind::Contextmenu)
                        || exact_core_plan::node_bindings(plan, &parent)
                            .any(|b| b.is_prop(PropId::ContextPopover))
                }))
    })
}

impl SelectedPlan {
    /// Whether a button of the page can open a pull-down menu.
    pub(crate) fn opens_page_menus(&self) -> bool {
        self.page_menus && self.dialogs && self.native_hints
    }

    pub(crate) fn collects_menu_rows(&self) -> bool {
        self.native_hints
            && (self.context_menus
                || self.page_menus
                || self.menu_submenus
                || (self.status_items && self.dialogs))
    }
}

pub(super) fn command_arrow(keys: &str) -> bool {
    let keys = keys.to_ascii_lowercase();
    let modifiers = ["meta+", "cmd+", "command+"];
    let arrow =
        keys.contains("arrow") || keys.contains(['\u{f700}', '\u{f701}', '\u{f702}', '\u{f703}']);
    arrow && modifiers.iter().any(|m| keys.contains(m))
}
