//! Resolve plan admission failures to the declarations that supplied them.
use super::SourceMap;
use crate::{CompileError, RelatedLocation};
use contract_syntax::Span;
use exact_core_plan::AdmissionSite;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{
    bytecode::Instruction, ActionsId, BindingKind, BindingsId, EventKind, HandlersId, NodesId,
    Opcode, Plan, StrId,
};
use exact_plan_analysis::page;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Each message of `uses` once, with every place that it is about.
pub fn by_message(uses: Vec<(AdmissionSite, String)>) -> Vec<(BTreeSet<AdmissionSite>, String)> {
    let mut messages: Vec<(BTreeSet<_>, String)> = Vec::new();
    for (site, message) in uses {
        match messages.iter_mut().find(|(_, known)| *known == message) {
            Some((sites, _)) => _ = sites.insert(site),
            None => messages.push(([site].into(), message)),
        }
    }
    messages
}

/// What `target` accepts and does nothing with, and rows its window cannot reach.
pub fn unheeded_uses(plan: &Plan, target: &str) -> Vec<(AdmissionSite, String)> {
    use exact_core_plan::{presentation, BindingKey as _, Declaration};
    let native = matches!(target, "android" | "ios" | "macos");
    let rows = native.then(|| crate::page_growth::unscrolled_rows(plan));
    let mut uses = Vec::from_iter(rows.flatten());
    if matches!(target, "ios" | "macos") {
        for (index, node) in plan.nodes.iter().enumerate() {
            let shared = |id: &BindingsId| plan.binding(*id).is_prop(PropId::SharedElement);
            let Some(id) = node.bindings.iter().find(shared) else {
                continue;
            };
            let text = node.node_type == NodeType::Text as u8;
            let message = if target == "ios" {
                let page = |parent| {
                    exact_core_plan::node_bindings(plan, &plan.node(parent))
                        .any(|b| b.is_prop(PropId::NavigationKey))
                };
                if plan.router.is_some()
                    && exact_core_plan::ancestor_nodes(plan, node.parent, node.arm)
                        .into_iter()
                        .any(page)
                {
                    continue;
                }
                "iOS moves a `sharedElement` only between two screens of a stack. On one screen the element shows in its new place at once."
            } else {
                "macOS shows a `sharedElement` in its new place at once."
            };
            let site = AdmissionSite::NodeBinding(NodesId(index as u32), id);
            let mut message = message.to_string();
            if text {
                message.push_str(" To move a label on one screen, keep it mounted in one row with `-exact-layout-transition`, and put only what appears beside it in an `if`.");
            }
            uses.push((site, message));
        }
    }
    let reader = match target {
        "ios" => "iOS",
        "macos" => "macOS",
        "android" => "Android",
        "linux" => "Linux",
        _ => return uses,
    };
    let silent = |prop| match target {
        // Android has no field for it.
        "android" => prop == PropId::AccessibilityReadOnly,
        // Neither GTK nor AccessKit passes these numbers to AT-SPI.
        "linux" => matches!(
            prop,
            PropId::AccessibilityRowCount
                | PropId::AccessibilityColCount
                | PropId::AccessibilityRowIndex
                | PropId::AccessibilityColIndex
        ),
        _ => true,
    };
    for (index, node) in plan.nodes.iter().enumerate() {
        for id in node.bindings.iter() {
            let binding = plan.binding(id);
            let Some(prop) = PropId::from_wire(binding.id).filter(|&prop| binding.is_prop(prop))
            else {
                continue;
            };
            if let Some(attr) = prop.widget_aria().filter(|_| silent(prop)) {
                let site = AdmissionSite::NodeBinding(NodesId(index as u32), id);
                uses.push((site, format!("{reader} does not tell its screen reader about `{}`. What people need to know there belongs in the `aria-label` of the element.", attr.name)));
            }
        }
    }
    if target != "android" {
        return uses;
    }
    let photos: BTreeSet<_> = (0..plan.nodes.len() as u32)
        .filter_map(|id| presentation::drag(plan, NodesId(id), true))
        .map(|(target, _)| target)
        .collect();
    let heard = heard_keys(plan);
    for (index, node) in plan.nodes.iter().enumerate() {
        for id in node.handlers.iter() {
            let sends = match plan.handler(id).event {
                EventKind::Key | EventKind::Keycapture if heard.contains(&id) => continue,
                // TalkBack sends it the arrow keys.
                EventKind::Key if exact_core_plan::is_own_spinbutton(plan, &node) => continue,
                EventKind::Key => "sends `keydown` only to a `canvas` or `view` with `tabindex`, and to what is around it",
                EventKind::Keycapture => "sends `keycapture` only around a `canvas` or `view` with `tabindex` and `keydown`",
                EventKind::Keyup => "does not send `keyup`",
                _ => continue,
            };
            let site = AdmissionSite::Handler(NodesId(index as u32), id);
            uses.push((site, format!("Android {sends}, so this action never runs, even with a hardware keyboard. Offer the same action as a button, or as `submit` on a field.")));
        }
        for id in node.bindings.iter() {
            let binding = plan.binding(id);
            let style = [StyleId::Animation, StyleId::ExitAnimation]
                .into_iter()
                .find(|&style| binding.is_style(style));
            let Some(style) = style else { continue };
            let exit = style == StyleId::ExitAnimation;
            let (mut plays, mut paints) = (false, false);
            let known = exact_core_plan::binding_closed_values(plan, &binding, |value| {
                let list = exact_core_plan::parse_keyframe_animation(plan, exit, &value)?;
                if let Declaration::KeyframeAnims(list) = list {
                    plays = true;
                    let mut stops = list.entries().iter().flat_map(|a| a.stops.iter());
                    paints |= stops.any(|stop| stop.background.is_some());
                }
                Some(())
            });
            let owner = NodesId(index as u32);
            let message = if !plays && known.is_some() {
                continue;
            } else if !exit
                && (presentation::may_have_gesture(plan, &node) || photos.contains(&owner))
            {
                "Android does not play `animation` on a box that a `gesture` or `transformDragFor` moves. Put the animation on a box around it or inside it."
            } else if paints {
                "Android does not play `background-color` keyframes. The view keeps its resting background."
            } else {
                continue;
            };
            uses.push((AdmissionSite::NodeBinding(owner, id), message.into()));
        }
    }
    uses
}

/// The `keydown` and `keycapture` handlers on the way of a key to a canvas or box that takes it.
fn heard_keys(plan: &Plan) -> BTreeSet<HandlersId> {
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    let bubbling = exact_core_plan::bubbling_keys(plan);
    let mut heard = BTreeSet::new();
    for surface in exact_core_plan::key_surfaces(plan, &[EventKind::Key]) {
        let around = mounts.ancestors(&surface);
        let mut bubbles = true;
        for node in [surface]
            .into_iter()
            .chain(around.iter().map(|&id| plan.node(id)))
        {
            for id in node.handlers.iter() {
                let handler = plan.handler(id);
                if handler.event == EventKind::Keycapture {
                    heard.insert(id);
                } else if handler.event == EventKind::Key && bubbles {
                    heard.insert(id);
                    bubbles = bubbling.contains(&handler.action);
                }
            }
        }
    }
    heard
}

/// Expand shared declarations in plan order. A node-specific refusal stays
/// on its owner. An unattached binding still needs a plan-level diagnostic.
pub fn binding_declarations(
    plan: &Plan,
    mut sites: BTreeSet<AdmissionSite>,
) -> Vec<(Option<NodesId>, BindingsId)> {
    use AdmissionSite::{Binding, NodeBinding};
    let mut uses = Vec::new();
    if sites.is_empty() {
        return uses;
    }
    for (index, node) in plan.nodes.iter().enumerate() {
        let owner = NodesId(index as u32);
        for id in node.bindings.iter() {
            if sites.contains(&Binding(id)) || sites.contains(&NodeBinding(owner, id)) {
                uses.push((Some(owner), id));
            }
        }
    }
    for &(_, id) in &uses {
        sites.remove(&Binding(id));
    }
    uses.extend(sites.into_iter().filter_map(|s| match s {
        Binding(id) => Some((None, id)),
        _ => None,
    }));
    uses
}

#[path = "press_detail.rs"]
mod press_detail;

/// The first image that can request a cache-only read, including an inactive choice.
pub fn cache_only_image(plan: &Plan) -> Option<usize> {
    cache_only_images(plan).next()
}

fn cache_only_images(plan: &Plan) -> impl Iterator<Item = usize> + '_ {
    use exact_core_plan::{closed_string_words, node_bindings, BindingKey};
    plan.nodes.iter().enumerate().filter_map(|(index, node)| {
        let cached = node.node_type == NodeType::Image as u8
            && node_bindings(plan, &node).any(|b| {
                if !b.is_prop(PropId::Loading) {
                    return false;
                }
                let mut found = false;
                !closed_string_words(plan, &b, |v| {
                    found |= v.eq_ignore_ascii_case("only-if-cached")
                }) || found
            });
        cached.then_some(index)
    })
}

/// A cut in the middle needs one plain line, and a host that draws it.
fn middle_ellipsis_refusals(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Vec<CompileError> {
    use exact_core_plan::{cuts_middle, leaf_test, node_bindings, plain_line};
    let draws = matches!(target, "ios" | "macos" | "android" | "linux");
    let leaf = leaf_test(plan);
    let mut errors = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let asks = node_bindings(plan, &node).any(|b| cuts_middle(plan, &b));
        if !asks || draws && plain_line(plan, NodesId(index as u32), &leaf) {
            continue;
        }
        let message = if draws {
            "`text-overflow=\"-exact-middle\"` shortens one line of plain text. Put it on a `text` that has a literal `white-space=\"nowrap\"` and no elements inside it. Write `text-overflow=\"ellipsis\"` for any other text and for the title of a `button`.".into()
        } else {
            crate::terminal::no_middle_ellipsis(target)
        };
        let source = map.and_then(|m| {
            m.binding_source(index, BindingKind::Style, StyleId::TextOverflow as u16)
        });
        let span = source.map_or(Span::default(), |(_, span)| span);
        errors.push(
            contract_lower::LowerError {
                id: "lower-attr-value",
                span,
                message,
            }
            .into(),
        );
    }
    errors
}

/// The values that a target has no way to draw. The engine gives a corner that follows the box
/// around its radius, but a browser has no such value, and a terminal draws no arc. The room between
/// the lines of a font is the paragraph's own setting on Apple's platforms.
fn value_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use exact_core_plan::{follows_box_around, gaps_lines, node_bindings};
    let corners = matches!(target, "web" | "terminal");
    let lines = !matches!(target, "ios" | "macos" | "terminal");
    let refusal = |(index, node)| {
        let (value, message) = node_bindings(plan, &node).find_map(|b| {
            if corners && follows_box_around(plan, &b) {
                return Some((b, crate::terminal::no_concentric_corner(target)));
            }
            (lines && gaps_lines(plan, &b)).then(|| (b, crate::terminal::no_line_gap(target)))
        })?;
        let source = map.and_then(|m| m.binding_source(index, BindingKind::Style, value.id));
        let refusal = contract_lower::LowerError {
            id: "lower-attr-value",
            span: source.map_or(Span::default(), |(_, span)| span),
            message,
        };
        Some(refusal.into())
    };
    plan.nodes.iter().enumerate().filter_map(refusal).collect()
}

/// A button in the menu bar or the tray has no place in a window that these rows could change.
fn status_place_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use exact_core_plan::{native_tables::binding_uses_menu_placement, node_bindings, BindingKey};
    const MOVES: [(StyleId, &str); 9] = [
        (StyleId::PositionType, "position"),
        (StyleId::Top, "top"),
        (StyleId::Right, "right"),
        (StyleId::Bottom, "bottom"),
        (StyleId::Left, "left"),
        (StyleId::InsetBlockStart, "inset-block-start"),
        (StyleId::InsetBlockEnd, "inset-block-end"),
        (StyleId::InsetInlineStart, "inset-inline-start"),
        (StyleId::InsetInlineEnd, "inset-inline-end"),
    ];
    let place = match target {
        "macos" => "the menu bar",
        "linux" | "windows" => "the tray",
        _ => return Vec::new(),
    };
    let mut errors = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let mut bindings = node_bindings(plan, &node);
        if !bindings.any(|b| binding_uses_menu_placement(plan, &b, "status")) {
            continue;
        }
        let mut places: Vec<(Option<Span>, &str)> = Vec::new();
        for (row, name) in MOVES {
            if !node_bindings(plan, &node).any(|b| b.is_style(row)) {
                continue;
            }
            let source = map.and_then(|m| m.binding_source(index, BindingKind::Style, row as u16));
            let span = source.map(|(_, span)| span);
            match places.last_mut() {
                // One `inset` sets all four sides.
                Some((at, said)) if span.is_some() && *at == span => *said = "inset",
                _ => places.push((span, name)),
            }
        }
        errors.extend(places.into_iter().map(|(span, name)| {
            CompileError::from(contract_lower::LowerError {
                id: "lower-attr-value",
                span: span.unwrap_or_default(),
                message: format!("`{target}` shows a button with `-exact-menu=\"status\"` in {place}, and it takes no room in a window. Remove `{name}`, or remove `-exact-menu` to place the button in the window."),
            })
        }));
    }
    errors
}

/// The iOS and web tools name these with their own keys.
fn drag_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    if target != "android" {
        return Vec::new();
    }
    let refusals = crate::drags::refusals(plan).into_iter();
    refusals
        .map(|r| {
            let site = map.and_then(|m| m.sites.nodes.get(r.node.0 as usize));
            CompileError::from(contract_lower::LowerError {
                id: "lower-attr-value",
                span: site.map_or(Span::default(), |site| site.span),
                message: format!("{}. {}", r.message, r.hint),
            })
        })
        .collect()
}

fn alert_checkbox_refusal(target: &str, span: Span) -> CompileError {
    let remedy = if target == "ios" {
        "Use a plain `dialog` without `role=\"alertdialog\"` and add `switch` to the checkbox."
    } else {
        "Keep the checkbox in a plain `dialog` by removing `role=\"alertdialog\"`."
    };
    contract_lower::LowerError {
        id: "lower-alertdialog",
        span,
        message: format!("`{target}` cannot show a checkbox in a native alert. {remedy}"),
    }
    .into()
}

fn writing_mode_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    let rows = [StyleId::WritingMode];
    if target == "web"
        || !sets_style(plan, &rows)
        || crate::target_links(target, plan)
            .0
            .native
            .is_some_and(|n| n.vertical_text)
    {
        return Vec::new();
    }
    let message = format!("`{target}` does not support `writing-mode`. Remove `writing-mode` for horizontal text or target web.");
    style_refusals(plan, map, &rows, message, "This `text` uses the style.")
}

/// The core lays out no columns, so it has no use for the rules that break boxes across them.
fn column_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    use StyleId::*;
    if target == "web" {
        return Vec::new();
    }
    let columns = [
        ColumnCount,
        ColumnWidth,
        ColumnFill,
        ColumnRuleWidth,
        ColumnRuleStyle,
        ColumnRuleColor,
    ];
    let message = format!("`{target}` does not support multi-column layout. Use `display=\"grid\"` with `grid-template-columns` or a row of boxes, or target web.");
    let note = "This view uses the style.";
    let mut errors = style_refusals(plan, map, &columns, message, note);
    for row in [BreakBefore, BreakAfter, BreakInside, Orphans, Widows] {
        let name = row.name().replace('_', "-");
        let message = format!("`{target}` does not support `{name}`, because it has no multi-column layout. Remove `{name}` or target web.");
        errors.extend(style_refusals(plan, map, &[row], message, note));
    }
    errors
}

/// What a press gives a named child. macOS shows the resting style, as it does for the press of an
/// element itself.
fn pressed_child_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    let some = matches!(target, "ios" | "android" | "macos");
    let kept = |name: &str| {
        target == "web" || some && matches!(name, "background-color" | "opacity" | "scale")
    };
    let mut looks = plan.looks.iter().filter(|look| look.held() == 3);
    let refused = |id| {
        let row = StyleId::from_bit(plan.binding(id).id.into());
        row.is_some_and(|row| !kept(&row.name().replace('_', "-")))
    };
    if !looks.any(|look| look.bindings.iter().any(refused)) {
        return None;
    }
    let message = if some {
        format!("`{target}` accepts only `background-color`, `opacity` and `scale` for a child that `:active` names. Remove the other rows or target web.")
    } else {
        format!("`{target}` does not yet restyle a child that `:active` names. The web, iOS and Android do. Here, put the rows in the `:active` block of the element itself, or choose the child's style from state.")
    };
    let mut rows = map.iter().flat_map(|m| &m.sites.pressed_children);
    let refusal = contract_lower::LowerError {
        id: "lower-state-target",
        span: rows
            .find(|(_, name)| !kept(name))
            .map_or(Span::default(), |(span, _)| *span),
        message,
    };
    Some(refusal.into())
}

/// iOS and Android show one press on an element, and give a child one factor for both axes.
fn second_press_refusal(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
) -> Option<CompileError> {
    use exact_core_plan::{literal_value, node_bindings, BindingKey as _};
    use StyleId::{PressBackgroundColor, PressOpacity, PressOpacityTo, PressScale};
    if !matches!(target, "ios" | "android") {
        return None;
    }
    let of_press = |b: exact_plan::BindingsRow| {
        let row = b.style_id();
        matches!(
            row,
            Some(PressBackgroundColor | PressOpacity | PressOpacityTo | PressScale)
        )
    };
    let pairs = |b: &exact_plan::BindingsRow| {
        let number = literal_value(plan, b).and_then(|v| v.as_number());
        b.is_style(StyleId::Scale) && number.is_none_or(|factor| factor < 0.0)
    };
    let pressed = || plan.looks.iter().filter(|look| look.held() == 3);
    let (node, message) = pressed().find_map(|look| {
        let named = pressed().filter(|other| other.node == look.node).count();
        let message = if named > 1 || node_bindings(plan, &plan.node(look.node)).any(of_press) {
            format!("`{target}` shows one press on an element: remove this one's own `:active` rows, or name it in the `:active` block of one element only.")
        } else if look.bindings.iter().any(|id| pairs(&plan.binding(id))) {
            format!("`{target}` scales a child that `:active` names by one number from 0 up, such as `scale=0.9`.")
        } else {
            return None;
        };
        Some((look.node, message))
    })?;
    let site = map.and_then(|m| m.sites.nodes.get(node.0 as usize));
    let refusal = contract_lower::LowerError {
        id: "lower-state-target",
        span: site.map_or(Span::default(), |site| site.span),
        message,
    };
    Some(refusal.into())
}

fn sets_style(plan: &Plan, rows: &[StyleId]) -> bool {
    use exact_core_plan::BindingKey as _;
    plan.bindings
        .iter()
        .any(|b| rows.iter().any(|&row| b.is_style(row)))
}

/// One refusal for each declaration that sets one of `rows`. `note` marks the views that take it
/// from a class.
fn style_refusals(
    plan: &Plan,
    map: Option<&SourceMap>,
    rows: &[StyleId],
    message: String,
    note: &str,
) -> Vec<CompileError> {
    if !sets_style(plan, rows) {
        return Vec::new();
    }
    let mut uses = BTreeMap::<Span, BTreeSet<Span>>::new();
    if let Some(map) = map {
        let choices: BTreeMap<_, _> = map
            .sites
            .selections
            .iter()
            .map(|s| (((s.key >> 32) as usize, s.key as u32), &s.candidates))
            .collect();
        for (index, site) in map.sites.nodes.iter().enumerate() {
            for &row in rows {
                let Some(origin) = map.style_origin(index, row) else {
                    continue;
                };
                if let Some(spans) = choices.get(&(index, row as u32)) {
                    for &span in spans.iter() {
                        uses.entry(span).or_default().insert(site.span);
                    }
                } else {
                    let span = map.authored_style(origin).map_or(site.span, |w| w.span);
                    let related = uses.entry(span).or_default();
                    if matches!(origin, contract_lower::Origin::Class(..)) && span != site.span {
                        related.insert(site.span);
                    }
                }
            }
        }
    }
    if uses.is_empty() {
        uses.entry(Span::default()).or_default();
    }
    uses.into_iter()
        .map(|(span, nodes)| {
            let mut error = CompileError::from(contract_lower::LowerError {
                id: "lower-attr-tag",
                span,
                message: message.clone(),
            });
            error.related = nodes
                .into_iter()
                .map(|span| RelatedLocation {
                    span,
                    file: None,
                    note: note.into(),
                })
                .collect();
            error
        })
        .collect()
}

// Source and saved plans report reminders and route results at different positions.
// Keep the checks on either side in the same order in both callers.
fn check_layout_and_press(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    errors.extend(writing_mode_refusals(plan, target, map));
    errors.extend(column_refusals(plan, target, map));
    errors.extend(pressed_child_refusal(plan, target, map));
    errors.extend(second_press_refusal(plan, target, map));
}

fn check_node_features(
    plan: &Plan,
    target: &str,
    map: Option<&SourceMap>,
    errors: &mut Vec<CompileError>,
) {
    errors.extend(value_refusals(plan, target, map));
    errors.extend(group_drop_refusals(plan, target, map));
    errors.extend(status_place_refusals(plan, target, map));
    errors.extend(drag_refusals(plan, target, map));
}

pub(crate) fn check_saved_host_support(
    plan: &Plan,
    target: &str,
    input: &Path,
    target_result: Result<(), Vec<CompileError>>,
) -> Result<(), Vec<CompileError>> {
    let mut errors = image_refusals(plan, target, None);
    errors.extend(crate::dials::refusals(plan, target, None));
    check_layout_and_press(plan, target, None, &mut errors);
    errors.extend(middle_ellipsis_refusals(plan, target, None));
    errors.extend(crate::share::refusals(plan, target, None));
    errors.extend(route_result_refusal(plan, target, None));
    check_node_features(plan, target, None, &mut errors);
    if exact_core_plan::lists::uses_section_reorder(plan) {
        errors.extend(section_reorder_error(target, Span::default()));
    }
    // Only the rows that Contract writes name a look: an app's own text can hold any words. A list
    // that takes no row from its word, as `readable` never does, leaves no trace.
    let sheet: BTreeSet<_> = (plan.bindings.iter())
        .filter(|b| b.kind == BindingKind::Style && !b.written)
        .flat_map(|b| exact_plan::bytecode::instructions_of(plan.read_code_at(b.expr).0).flatten())
        .filter(|op| op.op == Opcode::Str)
        .map(|op| plan.str(StrId(op.args[0] as u32)))
        .collect();
    for (word, metric) in [
        ("compact", "-exact-grouped-compact-"),
        ("strong", "-exact-grouped-heading-"),
    ] {
        if sheet.iter().any(|s| s.starts_with(metric)) {
            errors.extend(list_look_error(target, word, Span::default()));
        }
    }
    if !crate::collection::drags_tiles(target) && crate::has_mounted_reorder(plan) {
        errors.push(crate::collection::grid_refusal(target, Span::default()).into());
    }
    if !matches!(target, "macos" | "web") && exact_core_plan::alert_checkboxes(plan) {
        errors.push(alert_checkbox_refusal(target, Span::default()));
    }
    // A plan without its sources holds a padding as the number.
    if exact_core_plan::writes_system_spacing(plan) {
        errors.extend(system_spacing_error(target, Span::default()));
    }
    if let Err(other) = target_result {
        errors.extend(other);
    }
    for error in &mut errors {
        error.file.get_or_insert_with(|| input.into());
    }
    errors.is_empty().then_some(()).ok_or(errors)
}

fn route_result_refusal(
    plan: &Plan,
    target: &str,
    sites: Option<&contract_lower::Sites>,
) -> Option<CompileError> {
    let row = plan.route_results.first()?;
    (!matches!(target, "ios" | "macos" | "android" | "linux" | "windows" | "web")).then(|| contract_lower::LowerError {
        id: "route-result-target",
        message: format!("`{target}` cannot deliver `result=` on push or back. Open a visit-local `dialog` and pass the action directly."),
        span: sites.and_then(|s| s.actions.get(row.action.0 as usize)).map_or(Span::default(), |a| a.span),
    }.into())
}

/// Only the lists of iOS and macOS lift their selected rows together.
fn group_drop_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    let refusal = |(index, node): (usize, exact_plan::NodesRow)| {
        let drops = |id: &_| plan.handler(*id).event == exact_plan::EventKind::Reorderdrop;
        let id = node.handlers.iter().find(drops)?;
        if !exact_core_plan::lists::drops_several(plan, &node) {
            return None;
        }
        let name = plan.str(plan.action(plan.handler(id).action).name);
        let site = exact_core_plan::AdmissionSite::Handler(NodesId(index as u32), id);
        let source = map.and_then(|m| m.admission_source(plan, site));
        let refusal = contract_lower::LowerError {
            id: "lower-handler-type",
            span: source.map_or(Span::default(), |(_, span)| span),
            message: format!("`{target}` moves one row at a time, so `reorderdrop={name}` cannot take `string[]`. Take the key of the row, `action {name}(key: string, before: string?)`, or target iOS or macOS."),
        };
        Some(refusal.into())
    };
    if matches!(target, "ios" | "macos") {
        return Vec::new();
    }
    plan.nodes.iter().enumerate().filter_map(refusal).collect()
}

fn system_spacing_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "macos")).then(|| contract_lower::LowerError {
        id: "lower-attr-value",
        message: format!("`-exact-system` is the distance that SwiftUI puts between views, and `{target}` has none. Write a number or a token of the app's design: `gap=\"space.sm\" padding=\"space.md\"`."),
        span,
    }.into())
}

/// A look of a grouped list that the platform has and Exact does not draw there.
fn list_look_error(target: &str, word: &str, span: Span) -> Option<CompileError> {
    let (look, remedy) = match (word, target) {
        ("compact", "ios") => ("the `compact` spacing of a `listStyle`", "Remove `compact`. For less space now, set `margin-top` and `margin-bottom` on the sections."),
        ("readable", "ios") => ("the `readable` margins of a `listStyle`", "Remove `readable`. For those margins now, pad each row and header by the `readableContentGuide` of `exactGeometry`."),
        ("strong", "ios" | "macos") => ("the prominent heading of a section, a `strong` in its `header`,", "Write a `text` there. For a larger one now, set `font-size=\"-exact-title3\"` on the `header`."),
        _ => return None,
    };
    let error = contract_lower::LowerError {
        id: "lower-grouped-list",
        message: format!("`{target}` does not draw {look} yet. {remedy}"),
        span,
    };
    Some(error.into())
}

fn section_reorder_error(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "web")).then(|| contract_lower::LowerError {
        id: "lower-reorder-collection",
        message: format!("`{target}` cannot reorder a grouped section. Remove `reorderdrop` and `reorderFor` or target iOS or web."),
        span,
    }.into())
}

fn image_refusals(plan: &Plan, target: &str, map: Option<&SourceMap>) -> Vec<CompileError> {
    if matches!(target, "ios" | "macos") {
        return Vec::new();
    }
    cache_only_images(plan).map(|node| {
        let at = map.and_then(|m| m.named_binding_source(node, "loading"));
        let mut error = CompileError::from(contract_lower::LowerError {
            id: "lower-attr-value",
            message: format!(
                r#"`{target}` cannot read an image with `loading="only-if-cached"`. Target iOS or macOS, or omit `loading` to allow a download."#
            ),
            span: at.map_or_else(Span::default, |(_, span)| span),
        });
        error.file = at.map(|(file, _)| file.into());
        error
    }).collect()
}

impl SourceMap {
    pub(crate) fn return_default_error(target: &str, span: Span) -> CompileError {
        contract_lower::LowerError {
            id: "lower-attr-value",
            span,
            message: format!(
                r#"`{target}` does not support `-exact-return-presses="default"`. Remove it or use an explicit confirmation control."#
            ),
        }.into()
    }

    /// Reads in the actions that survived publication pruning.
    pub fn event_fields(&self) -> &contract_lower::EventFields {
        &self.sites.event_fields
    }

    /// What the source says about the files that links drag.
    pub fn drag_paths(&self) -> &[contract_lower::DragPath] {
        &self.sites.drag_paths
    }

    /// The `fn` bodies that the plan holds in place of calls.
    pub fn expansions(&self) -> &contract_lower::Expansions {
        &self.sites.expansions
    }

    /// Name each authored construct that `target` cannot run.
    pub(crate) fn check_host_support(
        &self,
        target: &str,
        plan: &Plan,
    ) -> Result<(), Vec<CompileError>> {
        let (full, map) = self.unpruned().map_or((plan, self), |(p, m)| (p, m));
        let sites = &map.sites;
        let mut errors = image_refusals(full, target, Some(map));
        errors.extend(crate::dials::refusals(full, target, Some(map)));
        errors.extend(crate::module_targets::reminder_refusal(full, target));
        check_layout_and_press(full, target, Some(map), &mut errors);
        errors.extend(route_result_refusal(full, target, Some(sites)));
        errors.extend(middle_ellipsis_refusals(full, target, Some(map)));
        errors.extend(crate::share::refusals(full, target, Some(map)));
        check_node_features(full, target, Some(map), &mut errors);
        let refusal = |id, span, message| {
            CompileError::from(contract_lower::LowerError { id, message, span })
        };
        for (name, message) in crate::module_targets::clipboard_option_refusals(full, target) {
            let span = crate::module_targets::import(map.parts().1, name).unwrap_or_default();
            errors.push(refusal("contract-module-target-unsupported", span, message));
        }
        if let Some(span) = sites
            .return_default
            .filter(|_| !matches!(target, "ios" | "macos"))
        {
            errors.push(Self::return_default_error(target, span));
        }
        if let Some(error) = sites
            .form_width
            .and_then(|span| crate::module_targets::form_width_refusal(target, span))
        {
            errors.push(error);
        }
        let split = sites.split_read;
        if let Some(span) = split.filter(|_| !crate::module_targets::can_read_split(target)) {
            errors.push(refusal(
                "route-split-target",
                span,
                Plan::SPLIT_REMEDY.into(),
            ));
        }
        if let Some((name, span)) = &sites.pane_choice {
            let name = format!("`{name}`");
            errors.extend(crate::module_targets::pane_choice_refusal(
                target, &name, *span,
            ));
        }
        if let Some(span) = sites
            .list_selection
            .filter(|_| !crate::module_targets::can_select_rows(target))
        {
            errors.push(crate::module_targets::list_selection_refusal(target, span));
        }
        for (word, &span) in &sites.list_looks {
            errors.extend(list_look_error(target, word, span));
        }
        for only in &crate::module_targets::APPLE_ONLY {
            errors.extend((only.site)(sites).and_then(|span| only.refusal(target, span)));
        }
        if let Some(span) = sites
            .dialog_bind
            .filter(|_| !crate::module_targets::can_bind_dialog(target))
        {
            errors.push(crate::module_targets::dialog_bind_refusal(target, span));
        }
        if let Some(error) = sites
            .access_actions
            .and_then(|span| crate::module_targets::access_actions_refusal(target, span))
        {
            errors.push(error);
        }
        for (site, range) in [(sites.slider_marks, true), (sites.text_suggestions, false)] {
            errors.extend(
                site.and_then(|span| {
                    crate::module_targets::suggestions_refusal(target, range, span)
                }),
            );
        }
        if let Some(error) = sites
            .text_language
            .and_then(|span| crate::module_targets::text_language_refusal(target, span))
        {
            errors.push(error);
        }
        if let Some(error) = sites
            .scroll_clip_margin
            .and_then(|span| crate::module_targets::scroll_clip_margin_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(crate::module_targets::drag_file_refusals(target, sites));
        // A browser moves its own keyboard, so a shared editor needs no change there.
        if let Some(span) = sites
            .textarea_dismissal
            .filter(|_| !matches!(target, "ios" | "web"))
        {
            errors.push(refusal(
                "lower-attr-tag", span,
                format!("`{target}` cannot dismiss the keyboard by dragging a `textarea`. Omit `keyboardDismissMode`. To dismiss explicitly, call `blur()` from a Done button."),
            ));
        }
        if let Some(error) = sites
            .list_action
            .and_then(|span| crate::module_targets::list_action_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(
            sites
                .system_spacing
                .and_then(|span| system_spacing_error(target, span)),
        );
        if target == "web" {
            return self.resolve_refusals(errors);
        }
        if matches!(target, "ios" | "macos" | "android") {
            let mut found = BTreeSet::new();
            for (&(id, pc), (list, paths)) in &sites.share_files {
                let body = full.code_at(full.action(id).body);
                let ops: Vec<_> = exact_plan::bytecode::instructions_of(body)
                    .flatten()
                    .collect();
                let at = ops.iter().position(|op| op.pc == pc);
                if !at.is_some_and(|at| page::skips_command(full, &ops, at, target)) {
                    let refused = match target {
                        "android" => std::slice::from_ref(list),
                        _ => &paths[..],
                    };
                    found.extend(refused);
                }
            }
            let message = if target == "android" {
                "`android` cannot share pictures or files yet. \
                 Share text with `text=` or a link with `url=`, or share pictures only \
                 where the `canSharePictures` field of `exactPage()` is true and files only \
                 where `canShareFiles` is."
                    .to_owned()
            } else {
                format!(
                    "`{target}` cannot share files yet. Share them only where the `canShareFiles` \
                     field of `exactPage()` is true. It is false here, even with `fs.read`. \
                     Share text with `text=` or a picture with `files=[\"#id\"]`."
                )
            };
            for &span in found {
                errors.push(refusal("share-file-target", span, message.clone()));
            }
        }
        let handles = sites.block_handles;
        if let Some(span) = handles.filter(|_| !matches!(target, "ios" | "macos")) {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot draw Markdown block handles. Remove `-exact-block-handles` or target web, iOS or macOS."),
            ));
        }
        if let Some(span) = sites.pan_start {
            let instead = if matches!(target, "ios" | "macos" | "android") {
                " and put `pan` on a narrow box along that side"
            } else {
                ""
            };
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot limit where a `pan` starts. Remove `-exact-pan-start`{instead}, or target web."),
            ));
        }
        // The other hosts refuse every `pan`.
        let switches = matches!(target, "ios" | "macos" | "android");
        if let Some(span) = sites.pan_switch.filter(|_| switches) {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot turn a `pan` off with a condition. Name one action in `pan=`, and draw the content in a box without `pan` while the pan is off, or target web."),
            ));
        }
        let apple_atoms = sites.apple_atoms.filter(|_| target == "android");
        if let Some(span) = apple_atoms {
            errors.push(refusal(
                "lower-atom-field",
                span,
                "`android` draws inline atoms in a `text` that is not inside another, and not in a `textarea`. Move the `text` out, or remove `atoms` and `atomFaces` to show the source.".into(),
            ));
        }
        if matches!(target, "ios" | "macos" | "android") {
            let undrawn = sites
                .undrawn_atoms
                .filter(|_| sites.undrawn_atoms != apple_atoms);
            errors.extend(undrawn.map(|span| {
                refusal(
                    "lower-atom-field",
                    span,
                    format!("`{target}` draws inline atoms only with `atomFaces`. Add it, with `[]` for no faces, or remove `atoms` to show the source."),
                )
            }));
        } else if let Some(span) = sites.atoms {
            errors.push(refusal(
                "lower-atom-field", span,
                format!("`{target}` cannot draw inline atoms. Remove `atoms` and `atomFaces` to show the source, or target web, iOS, macOS or Android."),
            ));
        }
        if let Some(span) = sites.input_decorations.filter(|_| target == "ios") {
            errors.push(refusal(
                "lower-decoration-field",
                span,
                "`ios` paints `decorations` in a plain `textarea`, not in an `input`. Use a `textarea`, or remove `decorations` to keep the plain field. The web and Android paint both.".into(),
            ));
        }
        for (tag, uses) in &sites.svg_filters {
            let mut uses = uses.iter().copied();
            let Some(span) = uses.next() else { continue };
            let message = format!(
                "`{target}` cannot draw SVG `{tag}`. Remove the inline filter and its references or target web."
            );
            let mut error = refusal("lower-svg-content", span, message);
            error.related = uses
                .map(|span| RelatedLocation {
                    span,
                    file: None,
                    note: format!("Another use of `{tag}`."),
                })
                .collect();
            errors.push(error);
        }
        let grids = (sites.grid_reorder.iter()).filter(|_| !crate::collection::drags_tiles(target));
        for &span in grids {
            errors.push(crate::collection::grid_refusal(target, span).into());
        }
        let unfitted = sites.frame_sizing.iter().filter(|_| target != "android");
        for &span in unfitted {
            let own = if matches!(target, "macos" | "linux" | "windows") {
                " Without `height`, a document of the app already sets the height of its `iframe` there."
            } else {
                ""
            };
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!(
                    "`{target}` does not support `frame-sizing`. Omit `frame-sizing` or target web or Android.{own}"
                ),
            ));
        }
        if !matches!(target, "ios" | "macos") {
            for &span in &sites.button_subtitles {
                errors.push(refusal(
                    "lower-button-style-attr",
                    span,
                    format!("`{target}` shows the two `text`s of a native button on one line and cannot stack them. Write one `text`, or a custom button (`appearance=\"none\"`) with both, or target web, iOS or macOS."),
                ));
            }
        }
        let plays_axes = matches!(target, "android" | "ios" | "macos" | "linux");
        if let Some(span) = sites.scale_pair.filter(|_| !plays_axes) {
            errors.push(refusal(
                "lower-keyframes",
                span,
                format!("`{target}` cannot play two-factor `scale` keyframes. Use one factor for both axes or target web, iOS, macOS, Android or Linux."),
            ));
        }
        if let Some((span, name)) = sites.transform.as_ref().filter(|_| target != "web") {
            let drawn = match name {
                Some(name) => format!("`{name}()` in `transform`"),
                None => "this `transform` list".into(),
            };
            errors.push(refusal(
                "lower-attr-tag",
                *span,
                format!("{drawn} is drawn on the web only. For `{target}`, use the `translate`, `rotate` and `scale` properties, which `transition` and `keyframes` take by name, or target web."),
            ));
        }
        if let Some(span) = sites.backdrop {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!(
                    "`{target}` cannot paint a dialog's `::backdrop`. Omit the part or target web."
                ),
            ));
        }
        if target != "macos" {
            for &span in &sites.alert_checkboxes {
                errors.push(alert_checkbox_refusal(target, span));
            }
        }
        let detail = sites.event_fields.get("MouseEvent.detail");
        if let Some(read) = detail.filter(|_| matches!(target, "ios" | "android")) {
            let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
            if let Some((node, kind)) = press_detail::unsupported(plan, &read.actions, target) {
                errors.push(refusal(
                    "mouse-detail-target", sites.nodes[node].span,
                    format!("On `{target}` a native {kind} supplies no pointer count for `press`. Omit `MouseEvent.detail` here or use an ordinary button in the page."),
                ));
            }
        }
        let counts = matches!(target, "macos" | "ios" | "android" | "linux" | "windows");
        if let Some(read) = detail.filter(|_| !counts) {
            errors.push(refusal(
                "mouse-detail-target", read.first,
                format!("`{target}` cannot distinguish clicks from keyboard or assistive presses. Omit `MouseEvent.detail` or use a web or native window target."),
            ));
        }
        for field in ["MouseEvent.offsetX", "MouseEvent.offsetY"] {
            let Some(read) = sites.event_fields.get(field) else {
                continue;
            };
            if matches!(target, "ios" | "android") {
                let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
                if let Some((node, kind)) = press_detail::unsupported(plan, &read.actions, target) {
                    errors.push(refusal(
                        "mouse-offset-target", sites.nodes[node].span,
                        format!("On `{target}` a native {kind} supplies no press point. Omit `{field}` here or use an ordinary button in the page."),
                    ));
                }
            } else if !counts {
                errors.push(refusal(
                    "mouse-offset-target", read.first,
                    format!("`{target}` cannot locate a press within its element. Omit `{field}` or use a web or native window target."),
                ));
            }
        }
        let character = sites.event_fields.get("PointerEvent.characterRange");
        if let Some(read) = character.filter(|_| !matches!(target, "macos" | "ios")) {
            errors.push(refusal(
                "character-range-target", read.first,
                format!("`{target}` does not report the character under the pointer. Omit `characterRange` or target web, macOS or iOS."),
            ));
        }
        for (at, node) in plan.nodes.iter().enumerate() {
            let image = node.node_type == NodeType::Image as u8;
            let sized = image
                && node.handlers.iter().any(|id| {
                    let h = plan.handler(id);
                    h.event == exact_plan::EventKind::Load
                        && plan.takes_record(core::iter::once(h), 0, |_| true)
                });
            if sized {
                errors.push(refusal(
                    "image-load-target", sites.nodes[at].span,
                    format!("`{target}` does not report the size of a loaded image. Omit the `ImageLoadEvent` parameter of its `load` action or target web."),
                ));
            }
        }
        let within = sites.event_fields.get("FocusEvent.within");
        if let Some(read) = within.filter(|_| !matches!(target, "android" | "linux")) {
            errors.push(refusal(
                "focus-within-target", read.first,
                format!("`{target}` does not say whether the other element of a focus move is inside the listener. Comparing whole events also reads `FocusEvent.within`. Target web, Android or Linux. On macOS you can compare the `relatedTarget` of `blur` or `focusout`, and on every host the `target` of `focus`."),
            ));
        }
        if let Some(span) = sites.section_reorder {
            errors.extend(section_reorder_error(target, span));
        }
        if let Some(span) = sites
            .interest
            .filter(|_| !matches!(target, "macos" | "linux" | "windows"))
        {
            errors.push(refusal(
                "lower-attr-tag", span,
                format!("`interestfor` needs hover and keyboard tooltip presentation on `{target}`. Use `aria-describedby` for help text or an explicit `showPopover` on hosts with popovers."),
            ));
        }
        use exact_plan::EventKind::{Focusin, Focusout, Press};
        if target != "macos"
            && plan
                .handlers
                .iter()
                .any(|h| matches!(h.event, Focusin | Focusout))
        {
            let mut cache = Default::default();
            let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut cache);
            let mut owners = BTreeSet::new();
            let mut forms = BTreeSet::new();
            for (index, node) in plan.nodes.iter().enumerate() {
                // A form can observe its fields even when it also has a submit button.
                if node.node_type == NodeType::TextInput as u8 {
                    forms.extend(mounts.ancestors(&node));
                    continue;
                }
                if !(matches!(
                    NodeType::from_wire(node.node_type),
                    Some(NodeType::Control | NodeType::Pressable)
                ) || exact_core_plan::binds_focus_or_link(plan, &node)
                    || node.handlers.iter().any(|h| plan.handler(h).event == Press))
                {
                    continue;
                }
                // A shared child can bubble to each call site, including slot fills.
                owners.insert(NodesId(index as u32));
                owners.extend(mounts.ancestors(&node));
            }
            for &owner in owners.difference(&forms) {
                for id in plan.node(owner).handlers.iter() {
                    let event = plan.handler(id).event;
                    let name = match event {
                        Focusin => "focusin",
                        Focusout => "focusout",
                        _ => continue,
                    };
                    let index = owner.0 as usize;
                    if let Some(span) = self
                        .handler_source(index, event)
                        .map(|(_, s)| s)
                        .or_else(|| self.node(index).map(|(_, (s, _))| s))
                    {
                        errors.push(refusal("lower-attr-tag", span, format!(
                                "`{target}` cannot deliver `{name}` from a non-field control. Select the pane explicitly with `press` or target macOS or web."
                            )));
                    }
                }
            }
        }
        self.resolve_refusals(errors)
    }

    fn resolve_refusals(&self, errors: Vec<CompileError>) -> Result<(), Vec<CompileError>> {
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors
                .into_iter()
                .map(|e| self.sources.resolve(e))
                .collect())
        }
    }

    /// Resolve a host style key that already names the node that rejected it.
    pub fn named_binding_source(&self, index: usize, name: &str) -> Option<(&Path, Span)> {
        let (kind, id) = style_id_by_key(name)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| prop_id_by_key(name).map(|id| (BindingKind::Prop, id)))?;
        self.binding_source(index, kind, id)
            .or_else(|| self.node(index).map(|(file, (start, _))| (file, start)))
    }

    /// Locate a refusal reported only by its admission key. A specific site
    /// takes precedence even when it has no corresponding source declaration.
    pub fn admission_key_ranges(
        &self,
        plan: &Plan,
        host: &str,
        key: &str,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, Handler, Node};
        if let Some(name) = key.strip_prefix("command.") {
            return self.command_ranges(plan, host, name);
        }
        let attribute = key.strip_prefix("value.").unwrap_or(key);
        let binding = attribute
            .strip_prefix("style.")
            .and_then(style_id_by_key)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| {
                let name = attribute.strip_prefix("prop.")?;
                prop_id_by_key(name).map(|id| (BindingKind::Prop, id))
            });
        let mut sites = BTreeSet::new();
        if let Some((kind, wire)) = binding {
            for (idx, b) in plan.bindings.iter().enumerate() {
                if b.kind == kind && b.id == wire {
                    sites.insert(Binding(BindingsId(idx as u32)));
                }
            }
        } else if let Some(name) = key.strip_prefix("handlers.event.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                for id in node.handlers.iter() {
                    let event = plan.handler(id).event;
                    if format!("{event:?}").eq_ignore_ascii_case(name) {
                        sites.insert(Handler(NodesId(idx as u32), id));
                    }
                }
            }
        } else if let Some(name) = key.strip_prefix("node.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                let audio =
                    name == "video" && exact_core_plan::native_tables::is_audio(plan, &node);
                if !audio
                    && NodeType::from_wire(node.node_type)
                        .is_some_and(|ty| ty.name().eq_ignore_ascii_case(name))
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        } else if key == "regions.container" {
            // A direct conditional can lift the root SVG into one drawing per arm.
            for (idx, node) in plan.nodes.iter().enumerate() {
                if node.parent.is_none()
                    && node.node_type == NodeType::Svg as u8
                    && node
                        .arm
                        .is_some_and(|arm| plan.region(plan.arm(arm).region).parent.is_none())
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        }
        self.admission_ranges(plan, &sites)
    }

    /// Each authored call once, including uses of an imported alias.
    pub(crate) fn call_sites(
        &self,
        plan: &Plan,
        actions: impl Iterator<Item = ActionsId>,
        matches: impl Fn(Instruction, StrId) -> bool,
    ) -> BTreeSet<(&Path, Span)> {
        let mut sites = BTreeSet::new();
        for id in actions {
            let body = plan.code_at(plan.action(id).body);
            for op in exact_plan::bytecode::instructions_of(body).flatten() {
                let name = match op.op {
                    Opcode::Command => op.args[0],
                    Opcode::Send => op.args[1],
                    _ => continue,
                };
                if matches(op, StrId(name as u32)) {
                    sites.extend(self.command(id, op.pc));
                }
            }
        }
        sites
    }

    /// An unsupported overload shares its spelling with calls the host can run.
    fn command_ranges(&self, plan: &Plan, host: &str, name: &str) -> Vec<exact_diag::Range> {
        use exact_core_plan::{native_action_entries, AdmissionHost::AppKit};
        let clipboard = exact_core_plan::builtin_clipboard_command(plan) == Some(name);
        let command = |ins: Instruction, id| {
            let called = plan.str(id);
            let arity = ins.args[1];
            ins.op == Opcode::Command
                && match name {
                    _ if clipboard => exact_core_plan::clipboard_command(plan, called),
                    "scrollBy.page" => called == "scrollBy" && arity == 2,
                    "requestFullscreen.window" => called == "requestFullscreen" && arity == 0,
                    "scrollIntoView.then" => called.starts_with(exact_plan::REVEAL_THEN),
                    "setSelectionRange.then" => called.starts_with(exact_plan::SELECTION_THEN),
                    "motion.then" => called.starts_with(exact_plan::MOTION_THEN),
                    "openURL.reply" => called == "openURL" && arity == 2,
                    "setSelectionRange.direction" => called == "setSelectionRange" && arity == 4,
                    _ if host == "macos" && AppKit.is_text_export(plan, called, arity) => {
                        name == "saveFile.text"
                    }
                    _ => called == name,
                }
        };
        let sites = if clipboard || name == "saveFile.text" {
            self.call_sites(plan, native_action_entries(plan), command)
        } else {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            self.call_sites(plan, actions, command)
        };
        self.site_ranges(sites)
    }

    /// A module refusal names the source shared by calls and resources.
    /// A send refusal covers only the matching `send` calls.
    pub fn admission_ranges(
        &self,
        plan: &Plan,
        ids: &BTreeSet<AdmissionSite>,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, ModuleSource, NodeBinding, Send};
        let locate = |site| self.admission_source(plan, site);
        let mut sites: BTreeSet<_> = ids.iter().copied().filter_map(locate).collect();
        if ids.iter().any(|s| matches!(s, ModuleSource(_) | Send(_))) {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            sites.extend(self.call_sites(plan, actions, |op, name| {
                ids.contains(&ModuleSource(name))
                    || (op.op == Opcode::Send && ids.contains(&Send(name)))
            }));
            for (index, resource) in plan.resources.iter().enumerate() {
                if ids.contains(&ModuleSource(resource.source)) {
                    sites.extend(self.resource_source(exact_plan::ResourcesId(index as u32)));
                }
            }
        }
        let shared = ids.iter().copied().filter(|s| matches!(s, Binding(_)));
        for (node, id) in binding_declarations(plan, shared.collect()) {
            sites.extend(node.and_then(|n| locate(NodeBinding(n, id))));
        }
        self.site_ranges(sites)
    }

    fn site_ranges(&self, sites: BTreeSet<(&Path, Span)>) -> Vec<exact_diag::Range> {
        sites
            .into_iter()
            .filter_map(|(file, span)| {
                let (_, text, _) = self.source_at(span)?;
                let (start, end) = crate::edits::span_byte_range(text, span)?;
                Some(exact_diag::Range::in_text(
                    file.to_string_lossy(),
                    text,
                    start,
                    end,
                ))
            })
            .collect()
    }
}

fn style_id_by_key(name: &str) -> Option<StyleId> {
    let kebab = name.replace('_', "-");
    StyleId::ALL.iter().copied().find(|id| {
        let s = id.name();
        s == name || s == kebab || s.trim_start_matches('-') == kebab
    })
}

fn prop_id_by_key(name: &str) -> Option<u16> {
    PropId::ALL
        .iter()
        .find(|id| id.name().eq_ignore_ascii_case(name))
        .map(|&id| id as u16)
}
