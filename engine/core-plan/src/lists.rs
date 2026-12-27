//! List constructs selected by the product mask.
use crate::sites::BindingKey;
use crate::style_selection::unthemed_literal;
use alloc::{format, string::String, vec, vec::Vec};
pub(crate) mod cells;
#[cfg(not(exact_core_no_std))]
pub mod program;
use super::support::{Lower, LIST_SUPPORT};

#[inline(never)]
pub(super) fn lookup(key: &str) -> Option<Lower> {
    LIST_SUPPORT
        .iter()
        .find(|row| row.0 == key)
        .map(|row| row.1)
}

use crate::code::{Scan, Value as Literal};
use crate::vocab::{NodeType, PropId, StyleId};
use crate::{AdmissionHost, AdmissionSite};
use alloc::{collections::BTreeSet, rc::Rc};
use exact_plan::{ArmsId, BindingKind, BindingsRow, EventKind, NodesId, Plan, RegionKind, Value};
mod margin;
use margin::Margin;
mod geometry;
use geometry::{box_shape, row_geometry, single_row_template};

// Check even the arms that have not mounted. A component can supply
// another photo outside the row declarations, so leave those rows alone.
pub(crate) fn allows_nearby_images(p: &Plan, region: u32) -> bool {
    let in_row = |arm| {
        core::iter::successors(arm, |&a| p.region(p.arm(a).region).arm)
            .any(|a| p.arm(a).region.0 == region)
    };
    let displayed = |id| {
        style_bindings(p, id).all(|(key, b)| match key {
            StyleId::Display => matches!(b.direct_text(p), Some("flex" | "block")),
            StyleId::Opacity => false,
            _ => true,
        })
    };
    !p.component_uses.iter().any(|u| in_row(u.arm))
        && !p.component_slots.iter().any(|s| in_row(s.arm))
        && p.nodes.iter().enumerate().all(|(i, n)| {
            if n.node_type != NodeType::Image as u8 || !in_row(n.arm) {
                return true;
            }
            let id = NodesId(i as u32);
            n.handlers.is_empty()
                && !bindings(p, id).any(|b| b.is_prop(PropId::Loading))
                && displayed(id)
                && ancestors(p, id).all(displayed)
        })
}

pub(crate) const JUMP_THRESHOLD: f64 = 0.45;
pub(crate) const QUIET_MARGIN: f64 = 0.65;
const RAMP_LIMIT: f64 = 1.5;
const FAST_LEAD: f64 = 1.35;

pub(crate) fn jumps_window(step: f64, height: f64) -> bool {
    step.abs() > height * 3.
}

// A coalesced report just over the threshold grows the forward buffer
// continuously from one viewport before switching to the fling lead.
pub(crate) fn directional_lead(step: f64, height: f64) -> Option<[f64; 2]> {
    let threshold = height * JUMP_THRESHOLD;
    if step.abs() < threshold {
        return None;
    }
    let ramp = (step.abs() / threshold).min(RAMP_LIMIT);
    let lead = (step.abs() / height * FAST_LEAD).clamp(ramp, 3.2);
    Some(if step > 0. { [1., lead] } else { [lead, 1.] })
}

// Limit the next step so a coast can shed its fling lead. For a large
// buffer, wait until the usual refill can reach its far edge again.
// A fast step d covers d + max(RAMP_LIMIT, FAST_LEAD * d) viewports.
pub(crate) fn quiet_fling_travel(lead: f64) -> f64 {
    let to_edge = (lead - RAMP_LIMIT).min(lead / (1. + FAST_LEAD));
    (lead * (1. - QUIET_MARGIN)).max(to_edge)
}

/// Predict the next refill interval for uniform rows without insets,
/// edge listeners or end following. A jump requires another observation.
#[cfg(not(exact_core_no_std))]
pub fn fixed_row_interval(
    previous: f64,
    offset: f64,
    page: f64,
    extent: f64,
    row: f64,
) -> Option<(f64, f64)> {
    let step = offset - previous;
    if page <= 0. || row <= 0. || jumps_window(step, page) {
        return None;
    }
    let [above, below] = directional_lead(step, page).unwrap_or([1., 1.]);
    let start = ((offset - above * page) / row).floor() * row;
    let end = ((offset + page + below * page) / row).ceil() * row;
    let guard = page * QUIET_MARGIN;
    let lo = if start <= 0. {
        f64::NEG_INFINITY
    } else {
        start + guard
    };
    let hi = if end >= extent {
        f64::INFINITY
    } else {
        end - page - guard
    };
    (lo < hi).then_some((lo, hi))
}

#[derive(Clone, Copy)]
pub enum WindowTarget {
    Prepare(Option<f64>),
    /// The end, measured before publication without consuming an edge report.
    PrepareEnd,
    Anchor,
    End,
    NativeClip,
    /// A jump to the native limit holds the clip until release, then follows the measured end.
    NativeEnd {
        completed: bool,
    },
}

#[cfg(not(test))]
pub(crate) use exact_list_index as index;
// Compile the same index with its entry counters for the window work tests.
#[cfg(test)]
#[path = "../../list-index/src/lib.rs"]
pub(crate) mod index;

pub const EXTENT: &str = "list.extent-range. Reduce the number or height of list rows so their total fits the signed 1/64-point layout range.";

/// Synthetic view declaration shared by the row wrappers and unmounted spacers.
pub const VIEW: u32 = u32::MAX;

pub fn scroll_offset(props: &exact_core::scene_delta::Properties, prop: PropId) -> Option<f32> {
    match props.carried()?.get(prop as u16)? {
        exact_core::scene_delta::columns::Value::Float(bits) => Some(f64::from_bits(*bits) as f32),
        _ => None,
    }
}

/// Whether a plan has an ordinary scroll that opens at its trailing edge.
pub fn has_scroll_from_end(p: &Plan) -> bool {
    p.nodes.iter().any(|node| {
        node.node_type == NodeType::ScrollView as u8
            && node.bindings.iter().map(|id| p.binding(id)).any(|b| {
                option(&b, PropId::ScrollStart)
                    && crate::literal_value(p, &b).is_some_and(|v| v.as_str() == Some("end"))
            })
    })
}

/// Whether the content of a horizontal scroll can continue to the left of its start: a table or a
/// style sets the direction, or a column wraps back.
pub fn scrolls_left(p: &Plan) -> bool {
    use exact_schema::StyleId::{Direction, FlexWrap};
    let turns = |b: BindingsRow| {
        (b.is_style(Direction) && !every_value(p, &b, |v| v.as_str() == Some("ltr")))
            || (b.is_style(FlexWrap) && !every_value(p, &b, |v| v.as_str() != Some("wrap-reverse")))
    };
    p.locales.iter().any(|table| table.rtl) || p.bindings.iter().any(turns)
}

/// Whether an ordinary horizontal scroll opens at its trailing edge.
pub fn scroll_opens_at_end(props: &exact_core::scene_delta::Properties) -> bool {
    use exact_core::scene_delta::columns::Value;
    props.carried().is_some_and(|props| {
        matches!(props.get(PropId::ScrollStart as u16), Some(Value::Str(word)) if word.with_str(|s| s == "end"))
    })
}

pub fn uses_selection(p: &Plan) -> bool {
    p.nodes.iter().any(|n| selection(p, &n).is_some())
}

pub fn selection(p: &Plan, node: &exact_plan::NodesRow) -> Option<exact_plan::ActionsId> {
    if node.node_type != NodeType::List as u8 {
        return None;
    }
    let h = node
        .handlers
        .iter()
        .map(|i| p.handler(i))
        .find(|h| h.event == EventKind::Change)?;
    let action = p.action(h.action);
    (p.str(action.name).starts_with("@__bind_list_") && action.writes.len == 2).then_some(h.action)
}

/// Whether the state of this list's `selection` holds one optional key and not a list of keys.
pub fn selects_one(p: &Plan, selection: exact_plan::ActionsId) -> bool {
    use exact_plan::TypeKind::{List, Option};
    let slot = p.action(selection).writes.iter().next();
    let ty = slot.map(|write| p.type_(p.slot(p.write(write).slot).ty));
    ty.filter(|ty| ty.kind == Option)
        .and_then(|ty| ty.elem)
        .is_some_and(|elem| p.type_(elem).kind != List)
}

/// Whether a grip of a selected row takes the other selected rows along: the list can select
/// several, and its `reorderdrop` takes a list of keys.
pub fn lifts_selection(p: &Plan, node: &exact_plan::NodesRow) -> bool {
    drops_several(p, node) && selection(p, node).is_some_and(|bind| !selects_one(p, bind))
}

pub fn lifts_selections(p: &Plan) -> bool {
    p.nodes.iter().any(|node| lifts_selection(p, &node))
}

/// Whether the action of this list's `reorderdrop` takes `string[]`, and not the key of one row.
/// The place and perhaps a `ReorderEvent` follow the keys.
pub fn drops_several(p: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_plan::TypeKind::{List, Record};
    let kinds = |action| {
        let params = p.action(action).params;
        let kind = move |id| p.type_(p.param(id).ty).kind;
        (params.len as usize, move |i| params.iter().nth(i).map(kind))
    };
    let keys = |action| {
        let (len, kind) = kinds(action);
        let last = len.checked_sub(1).and_then(&kind);
        let after = 2 + usize::from(last == Some(Record));
        len.checked_sub(after).and_then(kind) == Some(List)
    };
    let mut drops = (node.handlers.iter().map(|id| p.handler(id)))
        .filter(|h| h.event == EventKind::Reorderdrop);
    drops.any(|h| p.takes_record(core::iter::once(h), 0, keys))
}

/// Whether the row element of this loop can be disabled.
#[cfg(exact_list_selection)]
pub(crate) fn refuses_rows(p: &Plan, region: u32) -> bool {
    let list = p.regions[region as usize].parent;
    let refuses =
        |(_, b): (_, BindingsRow)| option(&b, PropId::Disabled) || option(&b, PropId::Inert);
    (0..p.nodes.len() as u32)
        .map(NodesId)
        .any(|id| crate::sites::enclosing(p, id) == list && binding_sites(p, id).any(refuses))
}

pub fn uses_window(p: &Plan) -> bool {
    p.bindings.iter().any(|b| sets_virtualized(p, &b, true))
}

fn sets_virtualized(p: &Plan, b: &BindingsRow, value: bool) -> bool {
    option(b, PropId::Virtualized) && crate::literal_value(p, b) == Some(Value::Bool(value))
}

/// Every windowed list can move its visible key when rows are edited or measured
/// (LLP 1172.002.001 D1).
pub use uses_window as places;

/// Whether a windowed list opens at its end.
pub fn starts_at_end(p: &Plan) -> bool {
    (0..p.nodes.len()).map(|i| NodesId(i as u32)).any(|id| {
        let follow = Follow::Check(crate::code::boolean_choice::<true>, exact_core_eval::lower);
        enabled(p, id)
            && Options::read(p, id, AdmissionHost::CURRENT, follow).is_ok_and(|o| o.start_end)
    })
}

fn option(b: &BindingsRow, id: PropId) -> bool {
    b.is_prop(id)
}

/// An ordinary vertical scroll can follow its measured end on the desktop display.
pub fn plain_follow_end(p: &Plan, node: &exact_plan::NodesRow) -> Result<bool, &'static str> {
    if node.node_type == NodeType::ScrollView as u8 {
        for id in node.bindings.iter() {
            let binding = p.binding(id);
            if option(&binding, PropId::ScrollFollowEnd) {
                return match crate::literal_value(p, &binding) {
                    Some(Value::Bool(value)) => Ok(value),
                    _ => Err("Use a literal boolean for scrollFollowEnd on a desktop scroll."),
                };
            }
        }
    }
    Ok(false)
}

/// Only a host with a placement consumer can open a list at its end (LLP 1172.002.001).
/// UIKit and AppKit also check that the selected product links the consumer.
pub(crate) fn places_end(host: AdmissionHost) -> bool {
    match host {
        AdmissionHost::UIKit | AdmissionHost::AppKit => true,
        #[cfg(any(not(exact_core_product), exact_android_placement))]
        AdmissionHost::AndroidHybrid => true,
        _ => false,
    }
}

#[inline(always)]
fn window_policy_gap(p: &Plan, b: &BindingsRow, end: bool) -> Option<&'static str> {
    let word = || match Scan::default().literal(&p.code_at(b.expr)) {
        Ok(Literal::Str(id)) => Some(p.str(id)),
        _ => None,
    };
    if b.is_style(StyleId::Display) {
        return (word() != Some("block")).then_some("list.window-axis");
    }
    if option(b, PropId::ScrollStart) {
        let allowed = matches!(word(), Some(s) if s == "start" || (end && s == "end"));
        return (!allowed).then_some("list.window-policy");
    }
    (option(b, PropId::ScrollRestoration)
        || option(b, PropId::KeepMounted)
        || option(b, PropId::EstimatedItemWidth))
    .then_some("list.window-policy")
}

fn window_option(b: &BindingsRow) -> Option<&'static str> {
    (b.kind == BindingKind::Prop)
        .then(|| match PropId::from_wire(b.id) {
            Some(PropId::Virtualized) => Some("virtualized"),
            Some(PropId::InitialItemCount) => Some("initialItemCount"),
            Some(PropId::ReachMargin) => Some("reachMargin"),
            _ => None,
        })
        .flatten()
}

pub(crate) fn owned_option(b: &BindingsRow) -> bool {
    option(b, PropId::ScrollFollowEnd) || window_option(b).is_some()
}

fn bindings(p: &Plan, id: NodesId) -> impl Iterator<Item = BindingsRow> + '_ {
    binding_sites(p, id).map(|(_, binding)| binding)
}

fn binding_sites(p: &Plan, id: NodesId) -> impl Iterator<Item = (AdmissionSite, BindingsRow)> + '_ {
    p.node(id)
        .bindings
        .iter()
        .map(|id| (AdmissionSite::Binding(id), p.binding(id)))
}

fn ancestors(p: &Plan, id: NodesId) -> impl Iterator<Item = NodesId> + '_ {
    core::iter::successors(crate::sites::enclosing(p, id), |&n| {
        crate::sites::enclosing(p, n)
    })
}

fn written_styles(
    p: &Plan,
    id: NodesId,
) -> impl Iterator<Item = (AdmissionSite, StyleId, BindingsRow)> + '_ {
    binding_sites(p, id)
        .filter(|(_, b)| b.written)
        .filter_map(|(site, b)| Some((site, b.style_id()?, b)))
}

fn style_bindings(p: &Plan, id: NodesId) -> impl Iterator<Item = (StyleId, BindingsRow)> + '_ {
    bindings(p, id).filter_map(|b| Some((b.style_id()?, b)))
}

// Keep the inset test inside the selected list paths in release products.
#[inline(always)]
fn unsupported_window_inset(p: &Plan, b: &BindingsRow, vertical: bool) -> bool {
    use StyleId::{
        ColumnGap, PaddingBottom, PaddingInlineEnd, PaddingInlineStart, PaddingLeft, PaddingRight,
        PaddingTop, RowGap,
    };
    if b.kind != BindingKind::Style || !b.written {
        return false;
    }
    let horizontal_padding = match StyleId::from_bit(u32::from(b.id)) {
        Some(PaddingLeft | PaddingRight | PaddingInlineStart | PaddingInlineEnd) => true,
        Some(PaddingTop | PaddingBottom) if vertical => return false,
        Some(PaddingTop | PaddingBottom | RowGap | ColumnGap) => false,
        _ => return false,
    };
    match Scan::default().literal(&p.code_at(b.expr)) {
        Ok(Literal::Number(n)) => n != 0.,
        Ok(Literal::Str(id)) => match p.str(id) {
            "0" | "0px" | "normal" => false,
            "0%" => !horizontal_padding,
            _ => true,
        },
        _ => true,
    }
}

/// Whether the host reports the padding above and below its rows to the window.
fn places_vertical_padding(host: AdmissionHost, links: &crate::Links) -> bool {
    use AdmissionHost::{AndroidCanvas, AppKit};
    matches!(host.presenter(), AppKit | AndroidCanvas) || host.uikit_viewport(links.style_column)
}

/// Whether a virtualized list uses container insets, a non-block axis, or a window policy
/// outside the windowed fast path (rendered eagerly on contextual hosts).
pub(crate) fn fallback_eager(p: &Plan, id: NodesId, links: &crate::Links) -> bool {
    let hostless = links.regions.is_some_and(|r| r.hostless_lists());
    let host = links.admission_host();
    let end = hostless || places_end(host);
    let vertical = places_vertical_padding(host, links);
    bindings(p, id).any(|b| {
        window_policy_gap(p, &b, end).is_some() || unsupported_window_inset(p, &b, vertical)
    })
}

pub const SECTION_REORDER: bool = cfg!(any(not(exact_core_product), exact_section_reorder));

/// A grouped list that takes a drop has a single reorderable card. Any other eager
/// list that takes one is a grid of tiles.
pub fn uses_section_reorder(plan: &Plan) -> bool {
    crate::native_tables::listeners(plan, EventKind::Reorderdrop)
        .any(|(id, _)| is_grouped(plan, &plan.node(id)))
}

/// Whether a build links the lists that drag their mounted tiles.
pub const TILE_REORDER: bool = cfg!(any(not(exact_core_product), exact_tile_reorder));

/// A list that takes a drop, keeps every row mounted and has no sections is a grid of tiles.
pub(crate) fn is_tile_grid(plan: &Plan, id: NodesId) -> bool {
    crate::handles(plan, &plan.node(id), EventKind::Reorderdrop)
        && !enabled(plan, id)
        && !is_grouped(plan, &plan.node(id))
}

pub fn uses_tile_reorder(plan: &Plan) -> bool {
    (0..plan.nodes.len() as u32).any(|id| is_tile_grid(plan, NodesId(id)))
}

pub fn is_grouped(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    matches!(
        crate::sites::literal_text(plan, node, PropId::ListStyle),
        Some("grouped" | "inset-grouped")
    )
}

/// Whether the list declares a style, so that its rows can be sections.
pub(crate) fn has_style(p: &Plan, list: NodesId) -> bool {
    matches!(
        crate::sites::literal_text(p, &p.node(list), PropId::ListStyle),
        Some("plain" | "grouped" | "inset-grouped")
    )
}

/// The region of the list and the card around `region`, when it repeats the rows of a section.
pub(crate) fn section_rows(p: &Plan, region: u32) -> Option<(u32, u32)> {
    let region = &p.regions[region as usize];
    let card = region.parent.filter(|_| region.kind == RegionKind::Each)?;
    let root = p.node(p.node(card).parent?);
    let arm = root.arm.filter(|_| root.parent.is_none())?;
    Some((p.arm(arm).region.0, card.0))
}

/// Whether `region` repeats the rows of a section and its list windows them.
pub(crate) fn windows_section(p: &Plan, region: u32) -> bool {
    section_rows(p, region)
        .and_then(|(list, _)| p.regions[list as usize].parent)
        .is_some_and(|list| enabled(p, list) && has_style(p, list))
}

/// Whether a list of the plan windows the rows inside its sections.
pub fn windows_sections(p: &Plan) -> bool {
    (0..p.regions.len() as u32).any(|region| windows_section(p, region))
}

/// Whether each row of a list is one box with a computed style, which a render can refresh in
/// place while the keys stand.
pub fn refreshes_rows(p: &Plan) -> bool {
    let node = |id| p.node(NodesId(id));
    let lists = p.regions.iter().filter(|r| r.kind == RegionKind::Each);
    lists.map(|list| list.arms.start).any(|arm| {
        let mut roots = (0..p.nodes.len() as u32).filter(|&id| {
            let row = node(id);
            row.parent.is_none() && row.arm.is_some_and(|a| a.0 == arm)
        });
        let (Some(root), None) = (roots.next(), roots.next()) else {
            return false;
        };
        let within = |parent: Option<NodesId>| parent.is_some_and(|id| id.0 == root);
        node(root).handlers.is_empty()
            && !(0..p.nodes.len() as u32).any(|id| within(node(id).parent))
            && !p.regions.iter().any(|r| within(r.parent))
            && bindings(p, NodesId(root))
                .any(|b| b.kind == BindingKind::Style && crate::literal_value(p, &b).is_none())
    })
}

/// Whether a page of the plan has a scroller that builds every row of a loop.
#[cfg(not(exact_core_no_std))]
pub fn opens_long_pages(p: &Plan) -> bool {
    let whole = |id| {
        let node = p.node(id);
        node.node_type == NodeType::List as u8 && !enabled(p, id)
            || node.node_type == NodeType::ScrollView as u8
            || crate::sites::authored_scroller(p, &node)
    };
    let loops = p.regions.iter().filter(|r| r.kind == RegionKind::Each);
    let mut parents = loops.filter_map(|r| crate::sites::enclosing_site(p, r.parent, r.arm));
    !p.routes.is_empty() && parents.any(|id| whole(id) || ancestors(p, id).any(whole))
}

/// Whether this node is a list that declares `virtualized=true`.
pub fn enabled(p: &Plan, id: NodesId) -> bool {
    p.node(id).node_type == NodeType::List as u8
        && bindings(p, id).any(|b| sets_virtualized(p, &b, true))
}

pub(crate) struct FollowReader {
    pub body: Rc<[exact_core_eval::Step]>,
    pub reads: BTreeSet<usize>,
}

/// Admission proves the expression in the list's scope. A mounted window
/// shares the admitted body with other occurrences in the same session.
pub(crate) enum Follow<'a> {
    Check(
        fn(&Plan, Option<ArmsId>, &BindingsRow) -> bool,
        crate::BodyLink,
    ),
    Mount(&'a exact_core_regions::mounted::Bodies),
}

#[derive(Clone)]
pub(crate) struct Options {
    pub estimate: f64,
    pub initial: usize,
    pub margin: Margin,
    pub follow_end: bool,
    pub follow_reader: Option<Rc<FollowReader>>,
    /// `scroll-start="end"`, admitted only where a host places the list.
    pub start_end: bool,
}

fn estimate_expr(p: &Plan, expr: exact_plan::Code) -> Result<exact_plan::Code, &'static str> {
    let Some(id) = crate::direct(&p.code_at(expr), exact_plan::Opcode::LoadDerive) else {
        return Ok(expr);
    };
    let row = p.derives.get(id as usize).ok_or("list.estimate")?;
    // A component argument can override the body of an at-read derive.
    if row.unsettled || p.type_(row.ty).kind != exact_plan::TypeKind::Number {
        return Err("list.estimate");
    }
    Ok(row.body)
}

impl Options {
    pub fn read(
        p: &Plan,
        id: NodesId,
        host: AdmissionHost,
        follow: Follow<'_>,
    ) -> Result<Self, &'static str> {
        use PropId::{
            EstimatedItemHeight, InitialItemCount, ReachMargin, ScrollFollowEnd, ScrollStart,
        };

        let mut opt = Self {
            estimate: 32.0,
            initial: 0,
            margin: Margin::default(),
            follow_end: false,
            follow_reader: None,
            start_end: false,
        };
        let mut initial = None;
        for b in bindings(p, id).filter(|b| b.kind == BindingKind::Prop) {
            let Some(prop) = PropId::from_wire(b.id) else {
                continue;
            };
            let expr = match prop {
                EstimatedItemHeight => estimate_expr(p, b.expr)?,
                InitialItemCount | ReachMargin | ScrollFollowEnd | ScrollStart => b.expr,
                _ => continue,
            };
            let bytes = p.code_at(expr);
            match (prop, Scan::default().literal(&bytes)) {
                (EstimatedItemHeight, Ok(Literal::Number(n))) if n.is_finite() && n > 0.0 => {
                    let units = n * 64.;
                    if !crate::vocab::f64_fract_is_zero(units) || units > f64::from(i32::MAX) {
                        return Err("list.estimate-precision");
                    }
                    opt.estimate = n;
                }
                (EstimatedItemHeight, _) => return Err("list.estimate"),
                (InitialItemCount, Ok(Literal::Number(n)))
                    if crate::vocab::f64_fract_is_zero(n) && (1.0..=64.0).contains(&n) =>
                {
                    initial = Some(n as usize);
                }
                (InitialItemCount, _) => return Err("list.initial-count"),
                (ReachMargin, Ok(Literal::Str(s))) => {
                    opt.margin = Margin::parse(p.str(s)).ok_or("list.reach-margin")?;
                }
                (ReachMargin, _) => return Err("list.reach-margin"),
                (ScrollFollowEnd, Ok(Literal::Bool(flag))) => opt.follow_end = flag,
                (ScrollFollowEnd, Err(_))
                    if host == AdmissionHost::AppKit
                        || host == AdmissionHost::Portable && !cfg!(target_family = "wasm") =>
                {
                    opt.follow_reader = match follow {
                        Follow::Check(prove, lower) => {
                            if !prove(p, p.node(id).arm, &b) || lower(&bytes).is_err() {
                                return Err("list.follow-end");
                            }
                            None
                        }
                        Follow::Mount(bodies) => Some(Rc::new(FollowReader {
                            body: bodies.resolve(p, expr).map_err(|_| "list.follow-end")?,
                            reads: BTreeSet::new(),
                        })),
                    };
                }
                (ScrollFollowEnd, _) => return Err("list.follow-end"),
                (ScrollStart, Ok(Literal::Str(s))) => opt.start_end = p.str(s) == "end",
                _ => {}
            }
        }
        opt.initial = initial.unwrap_or_else(|| {
            crate::vocab::float::ceil(512.0 / opt.estimate).clamp(1.0, 16.0) as usize
        });
        Ok(opt)
    }
}

pub(crate) fn every_value(p: &Plan, b: &BindingsRow, allows: impl Fn(&Value) -> bool) -> bool {
    match crate::literal_value(p, b) {
        Some(v) => allows(&v),
        None => crate::code::closed_values(p, b, |v| allows(&v).then_some(())).is_some(),
    }
}

fn style(p: &Plan, id: NodesId, key: StyleId) -> Option<BindingsRow> {
    bindings(p, id).find(|b| b.is_style(key))
}

fn fixed(v: &Value) -> Option<f64> {
    v.as_number()
        .or_else(|| v.as_str()?.strip_suffix("px")?.parse().ok())
}

fn horizontal_direction(p: &Plan, id: NodesId) -> bool {
    !style(p, id, StyleId::FlexDirection).is_some_and(|b| {
        every_value(p, &b, |v| {
            matches!(v.as_str(), Some("column" | "column-reverse"))
        })
    })
}

fn unique_style_binding(p: &Plan, id: NodesId, key: StyleId) -> Option<BindingsRow> {
    let mut values = bindings(p, id).filter(|b| b.is_style(key));
    values.next().filter(|_| values.next().is_none())
}

/// The keyed regions for which mount installs a window renderer.
pub(crate) fn window_regions<'a>(
    p: &'a Plan,
    links: &'a crate::Links,
) -> impl Iterator<Item = (u32, NodesId)> + 'a {
    let contextual = crate::theme::contextual(*links);
    p.regions.iter().enumerate().filter_map(move |(i, row)| {
        let id = row.parent?;
        (enabled(p, id) && !(contextual && fallback_eager(p, id, links))).then_some((i as u32, id))
    })
}

// Rows replay their nested arms and any fills supplied there. A component
// called in a row starts a new call, so its own outlets have a live slot link.
pub(super) fn window_arms(
    p: &Plan,
    links: &crate::Links,
    filled: &mut alloc::collections::BTreeSet<exact_plan::ComponentDefsId>,
) -> Vec<Option<NodesId>> {
    let mut pending: Vec<_> = window_regions(p, links)
        .flat_map(|(i, list)| p.regions[i as usize].arms.iter().map(move |a| (a, list)))
        .collect();
    if pending.is_empty() {
        return Vec::new();
    }
    let mut children = vec![Vec::new(); p.arms.len()];
    for r in p.regions.iter() {
        if let Some(parent) = r.arm {
            children[parent.0 as usize].extend(r.arms.iter());
        }
    }
    for (caller, fill) in exact_core_regions::template::component_fills(p) {
        filled.insert(caller.def);
        if let Some(parent) = caller.arm {
            children[parent.0 as usize].push(fill);
        }
    }
    let mut windows = vec![None; p.arms.len()];
    while let Some((arm, list)) = pending.pop() {
        let i = arm.0 as usize;
        if windows[i].is_none() {
            windows[i] = Some(list);
            pending.extend(children[i].iter().map(|&a| (a, list)));
        }
    }
    windows
}

pub(super) fn inspect<const SELECT: u32>(
    p: &Plan,
    id: NodesId,
    links: crate::Links,
    host: AdmissionHost,
    fixed_children: &impl Fn(usize, usize) -> bool,
    count: &mut impl FnMut(String, AdmissionSite),
) {
    let n = p.node(id);
    let list = n.node_type == NodeType::List as u8;
    let virtualized = list && enabled(p, id);
    if virtualized && SELECT & links.property_mask & crate::WINDOWS == 0 {
        count("list.window-unlinked".into(), AdmissionSite::Node(id));
        return;
    }
    if virtualized
        && selection(p, &n).is_some()
        && (!matches!(
            host,
            AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::Portable
        ) || cfg!(not(exact_list_selection)))
    {
        count(
            crate::support::LIST_SELECTION.into(),
            AdmissionSite::Node(id),
        );
    }
    if !virtualized {
        for (site, b) in binding_sites(p, id) {
            if !(list && sets_virtualized(p, &b, false)) {
                if let Some(name) = window_option(&b) {
                    count(format!("value.prop.{name}"), site);
                }
            }
        }
        let web =
            host == AdmissionHost::Portable && links.style_column == Some(crate::StyleColumn::Web);
        let section = || host.uikit_viewport(links.style_column) && is_grouped(p, &n);
        let tiles = || host.presenter() == AdmissionHost::AndroidCanvas && is_tile_grid(p, id);
        if crate::handles(p, &n, EventKind::Reorderdrop)
            && !(SECTION_REORDER && (web || section()) || TILE_REORDER && tiles())
        {
            count("list.section-reorder".into(), AdmissionSite::Node(id));
        }
        use EventKind::{Reachend, Reachstart};
        if n.handlers
            .iter()
            .any(|h| matches!(p.handler(h).event, Reachstart | Reachend))
        {
            count("list.edge-without-window".into(), AdmissionSite::Node(id));
        }
    }
    if !list {
        return;
    }
    let img = crate::IMAGE_NODES || (SELECT & links.property_mask & crate::IMAGES != 0);
    let (s, fc) = (links.styles, fixed_children);
    let prove = if const { SELECT & crate::COMPONENTS != 0 } {
        box_shape::<true>(p, id, virtualized, count);
        row_geometry::<true>(p, id, virtualized, img, s, fc, count);
        crate::code::boolean_choice::<true>
    } else {
        box_shape::<false>(p, id, virtualized, count);
        row_geometry::<false>(p, id, virtualized, img, s, fc, count);
        crate::code::boolean_choice::<false>
    };
    if !virtualized {
        return;
    }
    if let Err(r) = Options::read(p, id, host, Follow::Check(prove, links.body.lower)) {
        count(r.into(), AdmissionSite::Node(id));
    }
    let row_err = if links.regions.is_none_or(|r| r.kept.is_none()) {
        Some("list.window-content")
    } else {
        single_row_template(p, id).err()
    };
    if let Some(r) = row_err {
        count(r.into(), AdmissionSite::Node(id));
    }
    if ancestors(p, id).any(|n| enabled(p, n)) {
        count("list.nested-window".into(), AdmissionSite::Node(id));
    }
    if !crate::theme::contextual(links) {
        let vertical = places_vertical_padding(host, &links);
        for (site, b) in binding_sites(p, id) {
            if unsupported_window_inset(p, &b, vertical) {
                count("list.window-insets".into(), site);
            }
            if let Some(r) = window_policy_gap(p, &b, places_end(host)) {
                count(r.into(), site);
            }
        }
    }
}

pub fn repair<const SELECT: u32>(missing: &crate::Counts, reason: &mut String) {
    if SELECT & crate::WINDOWS != 0
        && SELECT & crate::COMPONENTS != 0
        && missing.contains_key("list.window-slot")
    {
        reason
            .push_str(". Use an eager list when a row renders the enclosing component’s children");
    }
    for (key, repair) in repairs() {
        if missing.contains_key(key) {
            reason.push_str(". ");
            reason.push_str(repair);
        }
    }
}

/// Return the same advice for one ranged diagnostic as for a refused plan.
pub fn repair_for(key: &str) -> Option<&'static str> {
    repairs().find_map(|(name, fix)| (name == key).then_some(fix))
}

fn repairs() -> impl Iterator<Item = (&'static str, &'static str)> {
    const REPAIRS: &[(&str, &str)] = &[
        ("list.section-reorder", "Use a flat virtualized list, or remove reorderdrop and reorderFor"),
        #[cfg(not(exact_core_product))]
        ("resources.repeated-stream", "Only the web can open a module stream for each row, or for each visit to a screen in an `outlet`. Declare this resource in the root component, without `pages`. `provide` its value there and `inject` it in the screen, or pass it to the row as a prop"),
        #[cfg(not(exact_core_product))]
        ("prop.typeSelect", "Remove `-exact-type-select` and use visible search text outside macOS workspace tables"),
        #[cfg(not(exact_core_product))]
        ("prop.writingSuggestions", "Only the web, iOS and macOS read `writingsuggestions`. Omit it from this entry. `spellcheck` and `autocorrect` work here."),
        #[cfg(not(exact_core_product))]
        ("handlers.file-error", "Remove `error` from the `input type=\"file\"`. Only Linux reports a failed import to the app so far. iOS and macOS tell the person that the files could not be copied"),
        #[cfg(not(exact_core_product))]
        ("prop.textAxis", "Only Android wraps the text of an `input` so far. Omit `-exact-text-axis` and `field-sizing` from this entry. To show the whole value, put a `text` with the same value, `width=\"100%\"` and `overflow-wrap=\"break-word\"` below the input."),
        #[cfg(not(exact_core_product))]
        ("handlers.event.pointercancel", "The web and Windows report `pointercancel`, and Linux on an `input` with `type=\"range\"`. On macOS a cancelled press ends with `pointerup`. To show a preview while a person drags a range on this host, compare the value from its `input` with the value from its last `change`"),
        #[cfg(not(exact_core_product))]
        ("handlers.pointer-target", "Linux reports `pointerdown`, `pointerup` and `pointercancel` only on an `input` with `type=\"range\"`. For a tap on another element use `press`, and for a hold use `longpress`"),
        #[cfg(not(exact_core_product))]
        (crate::support::LIST_SELECTION, "Remove `bind` and toggle selected IDs in app state, or build a virtualized list for iOS or macOS"),
        ("list.window-unlinked", "Regenerate the product links with the virtual-window entry"),
        ("list.window-content", "Give the virtualized list one keyed loop as its only content"),
        ("list.row-root", "Give each windowed row one flow root and put its conditional content inside it"),
        ("list.nested-window", "Use an eager list inside a windowed row"),
        ("list.intrinsic-row-height", "Give the measured text or its enclosing row a definite row height"),
        ("list.grouped-cells", "Use an ungrouped list or select the grouped-cell host"),
        ("list.scroll-overflow", "Use auto, scroll or hidden vertical overflow on the eager list so the layout supplies its scroll extent"),
        ("list.eager-cross-size", "Give the list a positive fixed width, let it fill a root flex row with `flex=1` or `width=\"100%\"`, or give its keyed block row a positive minimum width without horizontal margins, translation or scaling"),
        ("list.content-alignment", "Start the list content at its block start instead of aligning overflowing rows to the center or end"),
        ("list.collapsing-margin", "Put the vertical spacing inside the row or use a flex parent to contain the list margin"),
        ("list.window-flex-percentage-height", "Give the flex row a fixed height or its descendants fixed height bounds"),
        ("list.row-percentage-height", "Use fixed heights and limits. A single leaf can fill a fixed-height column in block flow with height 100% and no padding or borders. For a block view, use a fixed block parent without vertical padding or borders and a percentage that lands on the 1/64-point grid in every branch. Omit min-height and max-height on the parent or column, or set each to the same literal length as height. A horizontal flex strip allows 100% through definite boxes"),
        ("list.row-percentage-inset", "Give vertical padding and margins inside the row fixed point lengths"),
        ("list.row-image", "Use a row with supported content until image layout and publication are available"),
        ("list.row-margin", "Give the outer row nonnegative fixed vertical margins"),
        ("list.row-flex-basis", "Give the outer row a fixed height and leave its flex basis automatic"),
        ("list.row-position", "Keep the outer row in normal flow and position content inside it"),
        ("list.root-inset", "Place the list inside a positioned container and move that container"),
        ("list.root-direction", "Put the right-to-left list inside a full-width container"),
        ("list.percentage-box", "Give the list fixed lengths for percentage flex basis, horizontal flex padding and rounded corners"),
        ("list.window-axis", "Use a vertical block list"),
        ("list.window-insets", "Put padding and spacing inside each row"),
        ("list.window-policy", "Use `scroll-start=\"start\"`, or `\"end\"` on iOS or in standalone macOS and Android apps, and omit `scroll-restoration`, `keep-mounted` and `estimated-item-width`. `scrollFollowEnd` controls later updates separately."),
        ("list.edge-without-window", "Attach reachend to a virtualized list"),
        ("list.estimate", "Give the row estimate a positive literal height"),
        ("list.estimate-precision", "Give the estimate in 1/64-point steps within the signed layout range"),
        ("list.initial-count", "Use a literal initial row count from 1 through 64"),
        ("list.reach-margin", "Use one or two nonnegative px or percent lengths"),
        ("list.follow-end", "Use a boolean expression on AppKit or a literal boolean on any virtualized list"),
        ("value.prop.virtualized", "Set virtualized to a literal boolean on a list"),
        ("value.prop.initialItemCount", "Set initialItemCount on a virtualized list"),
        ("value.prop.reachMargin", "Set reachMargin on a virtualized list"),
    ];
    REPAIRS.iter().copied()
}
