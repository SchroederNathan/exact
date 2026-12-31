//! A navigation tab's panel. The current engine makes a panel's contents when its tab is
//! first selected; the core mounts every node at boot, so admission refuses a plan with
//! such a panel by `navigation.tab-panel`. Beside it, the navigation choices a product's
//! links hold: whether the plan declares a tab, and whether it sets a native bar.
use crate::{
    sites::{enclosing, node_bindings, BindingKey},
    vocab::PropId,
};
use exact_plan::{BindingKind, NodesId, Opcode, Plan, StrId};

/// Panels under a navigation root, in declaration order. The admission census
/// counts only direct literals. Tab selection also recognises a constant derive.
pub(super) fn sites<const DERIVED: bool>(p: &Plan) -> impl Iterator<Item = (NodesId, bool)> + '_ {
    let binds = |n, prop| node_bindings(p, &p.node(n)).any(|b| b.is_prop(prop));
    p.nodes.iter().enumerate().filter_map(move |(i, node)| {
        let binding = node_bindings(p, &node).rfind(|b| b.is_prop(PropId::AccessibilityRole))?;
        let code = p.code_at(binding.expr);
        let direct = crate::direct(&code, Opcode::Str);
        let role = direct.or_else(|| {
            if !DERIVED {
                return None;
            }
            let id = crate::direct(&code, Opcode::LoadDerive)?;
            let derive = p.derives.get(id as usize)?;
            crate::direct(&p.code_at(derive.body), Opcode::Str)
        })?;
        if p.str(StrId(role)) != "tabpanel" {
            return None;
        }
        let n = NodesId(i as u32);
        let mut at = enclosing(p, n);
        while let Some(a) = at {
            if binds(a, PropId::NavigationKey) {
                return binds(a, PropId::NavigationBack).then_some((n, direct.is_some()));
            }
            at = enclosing(p, a);
        }
        None
    })
}

/// [`crate::NATIVE_BAR`] where the plan sets a property a native host draws a bar from.
pub fn native_bar(p: &Plan) -> u32 {
    use crate::vocab::PropId::{NavigationBar, NavigationKey, NavigationScroll};
    let bar = [NavigationKey, NavigationBar, NavigationScroll].map(|id| id as u16);
    let sets = |b: exact_plan::BindingsRow| b.kind == BindingKind::Prop && bar.contains(&b.id);
    if p.bindings.unique_iter().any(sets) {
        crate::NATIVE_BAR
    } else {
        0
    }
}

/// [`crate::TABS`] where a route of the plan is a tab.
pub fn tabs(p: &Plan) -> u32 {
    if p.routes.iter().any(|r| r.tab) {
        crate::TABS
    } else {
        0
    }
}

/// Visits each tab list that can become a native bar, with whether it needs remote icons.
pub fn visit_native_tab_bars(
    p: &Plan,
    photos: bool,
    include: impl Fn(NodesId) -> bool,
    mut visit: impl FnMut(NodesId, bool),
) {
    use crate::native_tables::{bundled_tab_icon, remote_tab_icon};
    use crate::vocab::{NodeType, StyleId};
    use crate::{any_word, enclosing_row};
    use alloc::collections::BTreeMap;
    use exact_plan::NodesRow;
    if p.routes.iter().filter(|r| r.tab).nth(1).is_none() {
        return;
    }
    let role = |n: &NodesRow, word: &str| {
        node_bindings(p, n).any(|b| {
            // The compiler admits tabPlacement only on a search tab, including fallback roles.
            word == "tab" && b.is_prop(PropId::TabPlacement)
                || b.is_prop(PropId::AccessibilityRole)
                    && b.direct_text(p).is_none_or(|r| r == word)
        })
    };
    let drawn = |n: &NodesRow| {
        node_bindings(p, n).any(|b| {
            b.direct_text(p).is_some_and(|word| {
                b.is_style(StyleId::Appearance) && word == "none"
                    || b.is_prop(PropId::AccessibilityOrientation)
                        && word.eq_ignore_ascii_case("vertical")
            })
        })
    };
    let mut bars = BTreeMap::new();
    let images = NodeType::Image as u8;
    for image in p.nodes.iter().filter(|n| n.node_type == images) {
        // A for inside an if has no direct node parent until the enclosing arm.
        let row = |n: &NodesRow| enclosing_row(p, n).map(|id| (id, p.node(id)));
        let Some((id, tab)) = row(&image).filter(|(_, tab)| role(tab, "tab")) else {
            continue;
        };
        let Some((bar, _)) =
            row(&tab).filter(|(id, bar)| include(*id) && role(bar, "tablist") && !drawn(bar))
        else {
            continue;
        };
        for b in node_bindings(p, &image).filter(|b| b.is_prop(PropId::ImageSource)) {
            let local = any_word(p, &b, |s| s.starts_with("symbol:") || bundled_tab_icon(s));
            let remote = photos && any_word(p, &b, remote_tab_icon);
            if !local && !remote {
                continue;
            }
            let (first, many, photo) = bars.entry(bar).or_insert((id, false, false));
            *many |= id != *first || tab.parent.is_none() && tab.arm.is_some();
            *photo |= remote;
        }
    }
    for (bar, (_, many, remote)) in bars {
        if many {
            visit(bar, remote);
        }
    }
}
