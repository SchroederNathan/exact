//! Keeps the elements that leave in the document until the whole patch is written.
//!
//! A turn that is refused while it writes must leave a draft, the focus, a scroll position and an
//! open popover as they were, and a browser discards them when it takes the element out. So the
//! walk steps over an element that leaves, and the outermost patch removes them all at its end. A
//! turn that moves to another address removes them once the browser has taken the address.
use crate::control_emission::{pick, RowHooks};
use crate::events::Template;
use crate::plan::Plan;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{BindingKind, NodesRow, RegionKind, RegionsId};

/// Only inspect a region when a control can leave with it. Sibling controls share the answer.
pub(crate) fn changing<'a>(plan: &'a Plan) -> impl FnMut(RegionsId) -> bool + 'a {
    let mut known = vec![None; plan.regions.len()];
    move |id| {
        *known[id.0 as usize].get_or_insert_with(|| {
            let region = plan.region(id);
            plan.route_arm(id.0).is_none()
                && crate::bindings::constant_condition(plan, &region).is_none()
                && crate::active::inputs_change(plan, vec![region.subject, region.key])
        })
    }
}

/// Which elements that can leave hold state that no row describes.
#[derive(Clone, Copy, Default)]
pub(crate) struct Held {
    pub any: bool,
    /// One is in a row of a windowed list, which patches its slots on its own.
    pub rows: bool,
    /// A step after the walk reads the elements of the page.
    pub steps: bool,
    /// The hold can last through the whole commit of a route.
    pub routed: bool,
    /// A form can own a row or surround an embedded app.
    forms: bool,
}

fn holds_state(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    use NodeType::*;
    matches!(
        NodeType::from_wire(node.node_type),
        Some(TextInput | Video | WebView | NativeView)
    ) || crate::projection::props::has_prop(plan, site, PropId::Popover)
        || crate::projection::props::dialog(plan, node)
        || crate::projection::nodes::plan_element(plan, node).is_ok_and(|(tag, _)| tag == "select")
        || crate::route_scroll::is_scroller(plan, site, node)
}

fn moves_state(plan: &Plan, site: usize, node: &NodesRow) -> bool {
    use crate::projection::styles;
    let native_press = matches!(
        NodeType::from_wire(node.node_type),
        Some(NodeType::Pressable | NodeType::Control)
    ) && crate::mode::style(plan, node, StyleId::Appearance)
        .and_then(|b| crate::mode::literal(plan, b.expr))
        .as_deref()
        != Some("none");
    native_press
        || holds_state(plan, site, node)
        || crate::projection::props::has_prop(plan, site, PropId::Href)
        || styles::press_styles(plan, site).next().is_some()
        || crate::plan::bindings(plan, node)
            .filter(|b| b.kind == BindingKind::Style)
            .any(|b| match StyleId::from_bit(b.id.into()) {
                Some(
                    StyleId::Transition
                    | StyleId::Animation
                    | StyleId::LayoutTransition
                    | StyleId::ContentTransition,
                ) => crate::mode::literal(plan, b.expr).as_deref() != Some("none"),
                Some(id) => matches!(styles::part(id), Some((":active", _))),
                None => false,
            })
}

/// A shared component can be inside a changing list at just one of its calls.
pub(crate) fn preserve_moves(plan: &Plan, dom: &mut String) {
    if !plan.regions.iter().any(|r| r.kind == RegionKind::Each) {
        return;
    }
    // Tabs and visits can appear or leave, but surviving keys stay in order.
    let mut changes = changing(plan);
    let mut movable = |id| {
        !crate::route_scroll::router_tabs(plan, id)
            && crate::route_scroll::entry_tabs(plan, id).is_none()
            && plan.presenting_stack(id).is_none()
            && changes(id)
    };
    let sites: Vec<_> = plan
        .view_nodes()
        .filter(|(site, node)| {
            node.arm.is_some()
                && crate::regions::emitted_node(plan, node)
                && moves_state(plan, *site, node)
        })
        .map(|(site, _)| site)
        .collect();
    let (places, _) = plan.places_of(&sites);
    if places
        .into_iter()
        .any(|(_, arm)| plan.repeat_regions(arm).any(&mut movable))
    {
        // A range forwards insertion to its physical parent.
        *dom = dom
            .replace(
                "parent.insertBefore(node,cursor)",
                "placeRow(parent,node,cursor)",
            )
            .replace(
                "physical.insertBefore(node,before||end)",
                "placeRow(physical,node,before||end)",
            );
        dom.insert_str(0, "function placeRow(p,n,b){if(p.isConnected&&n.parentNode===p&&typeof p.moveBefore==='function')p.moveBefore(n,b);else p.insertBefore(n,b);}");
    }
}

pub(crate) fn held(plan: &Plan, media: bool) -> Held {
    let mut changes = changing(plan);
    let windows = crate::list_window::enabled(plan);
    let mut held = Held {
        steps: media || crate::head::enabled(plan) || crate::routes::split::selected(plan),
        routed: plan.router.is_some(),
        forms: plan.facts.route_options.hosted
            || plan.facts.mounted_refs
            || plan.facts.modules.has_views()
            || plan
                .handlers
                .iter()
                .any(|h| h.event == exact_plan::EventKind::Submit),
        ..Held::default()
    };
    for (site, node) in plan.view_nodes() {
        if held.any && (held.rows || !windows) {
            break;
        }
        let holds = node.arm.is_some()
            && crate::regions::emitted_node(plan, &node)
            && holds_state(plan, site, &node);
        if !holds {
            continue;
        }
        // An element of a shared component leaves with any arm around one of its calls.
        // The arm that changes can be in its body and the list around a call, at another place.
        let (places, _) = plan.places_of(&[site]);
        let mut arms = places.iter().flat_map(|&(_, arm)| plan.arm_path(arm));
        if arms.any(|(_, region)| changes(region)) {
            held.any = true;
            let mut parents = places.iter().map(|&(parent, _)| parent);
            held.rows |= parents.any(|parent| crate::list_window::contains(plan, parent));
        }
    }
    held
}

/// During a patch, `gone` maps each element that leaves to its parent. A patch that throws forgets
/// them, and drops the row identities above each, so that the next patch compares those rows again.
const HOLD: &str =
    "let gone;const stay=n=>{while(gone.has(n))n=n.nextElementSibling;return n;}/*steps*/;\
function dropGone(){for(const [node,parent]of gone??[])/*remove*/gone?.clear();}\
function holdGone(run){const held=gone;gone=new Map();try{run();dropGone();}\
/*refused*/\
finally{gone=held;}}\
function patch(...args){/*join*/holdGone(()=>patchHeld(...args));}function patchHeld(";

/// Only a patcher that compares a row with the last one it wrote has these identities. A page with
/// list regions forgets them in `viewportReset`, which also finds the elements of a range.
const FORGET: &str = "catch(error){for(let [node,parent]of gone){node._row=null;for(;parent;parent=parent.parentNode)parent._rows=parent._row=null;}/*rows*/throw error;}";

/// Whether an element or one around it leaves. The browser's getter finds the parent of a form,
/// because a field named `parentNode` hides the form's own.
const STEPS: &str =
    ",isLeaving=n=>{if(!gone?.size)return;const up=Node.prototype.__lookupGetter__('parentNode');\
for(;n;n=up.call(n))if(gone.has(n))return true;}";

/// A windowed list patches its slots inside the patch of the page, and drops none before its end.
/// The list shows its last rows again in the next frame, when the state of the turn is undone too.
const HOLD_ROWS: &str = "function patchSlots(parent,rows){(gone?patchHeld:patch)(parent,rows);}";
const UNDO_ROWS: &str = "for(const [state,row]of gone.lists??[]){state.refused=row;state.queue();}";

/// A list region is a range of nodes. `gone` maps the range to its parent, and each node inside a
/// range that leaves to nothing.
const HOLD_RANGE: &str = "function viewportLeave(parent,node){if(!node.nodeType)viewportNodes(node,n=>gone.set(n));gone.set(node,parent);}";

/// A loop with one selected row draws its rows from its own script, inside the patch of the page.
/// It remembers its nodes only when none leaves, so it compares every row after a refusal.
pub(crate) fn selection(source: &mut String) -> Result<(), String> {
    source.patch("patch(parent,rows,true)", "patchHeld(parent,rows,true)")?;
    source.patch("={nodes:", "=gone.size?undefined:{nodes:")
}

/// Turns the complete patcher into one that steps over the elements that leave. Runs after every
/// other rewrite of the walk, whose anchors it changes.
pub(crate) fn wire(
    dom: &mut String,
    hooks: &RowHooks,
    lists: bool,
    compares: bool,
    held: Held,
) -> Result<(), String> {
    // A held removal detaches nothing during the walk, so the live children need no copy. A leaf
    // update patches one element through a parent that lists only it, so the walk reads `children`
    // and not the sibling links. A new parent has no keys to claim.
    *dom = dom.replace(
        &format!("{}gone.set(node,parent);", crate::control_emission::CLAIM_ROWS),
        "const old=new Map;if(parent.firstElementChild){\
         for(const row of rows)old.set(row.key,0);\
         for(const node of parent.children){\
         const key=node.dataset.k;if(old.get(key)===0)old.set(key,node);else gone.set(node,parent);}}",
    );
    // With exits, the function that owns the live children has another name.
    let entry = if dom.contains("function patchContent(") {
        "patchContent("
    } else {
        "patch("
    };
    for (from, to) in [
        (
            "cursor=parent.firstElementChild;",
            "cursor=stay(parent.firstElementChild);",
        ),
        (
            "cursor=parent.firstElementChild,focus;",
            "cursor=stay(parent.firstElementChild),focus;",
        ),
        (
            "cursor=node.nextElementSibling",
            "cursor=stay(node.nextElementSibling)",
        ),
        (
            "cursor=cursor.nextElementSibling",
            "cursor=stay(cursor.nextElementSibling)",
        ),
        (
            "cursor=sheet.nextElementSibling",
            "cursor=stay(sheet.nextElementSibling)",
        ),
        (
            "node===cursor?.nextElementSibling",
            "node===stay(cursor?.nextElementSibling)",
        ),
        ("patch(node,row.children", "patchHeld(node,row.children"),
    ] {
        *dom = dom.replace(from, to);
    }
    let retire = hooks.remove_now();
    // A list window that holds a leaving element always compares rows.
    let refused = match lists {
        true => pick(held.rows, "catch(error){/*rows*/throw error;}"),
        false => pick(compares || held.rows, FORGET),
    };
    let mut hold = HOLD.replace("/*refused*/", refused);
    hold = hold.replace("function patch(", &format!("function {entry}"));
    if lists {
        *dom = dom
            .replace("patch(unit,row.children", "patchHeld(unit,row.children")
            .replace("patch(edge,added", "patchHeld(edge,added");
        dom.patch(
            "node!==parent.end&&!node._viewportEdge&&!node.dataset?.k",
            "node!==parent.end&&(gone.has(node)||!node._viewportEdge&&!node.dataset?.k)",
        )?;
        // The patch stays open until its elements are gone. The work of a route in between can fail.
        hold.patch(
            "run();dropGone();",
            "viewportOpen++;run();dropGone();viewportOpen--;",
        )?;
        hold.insert_str(0, HOLD_RANGE);
        hold.patch("/*remove*/", &format!("if(parent){retire}"))?;
    } else {
        hold.patch("/*remove*/", &retire)?;
    }
    // With exits, the copies take their places after the walk, so the elements leave before that.
    let join = held.routed && !hooks.exits;
    hold.patch(
        "/*join*/",
        pick(join, "if(args[0]===r&&gone)return patchHeld(...args);"),
    )?;
    hold.patch("/*steps*/", pick(held.steps, STEPS))?;
    if refused == FORGET && held.forms {
        hold.patch(
            "parent=parent.parentNode",
            "parent=Reflect.get(Node.prototype,'parentNode',parent)",
        )?;
    }
    if !refused.is_empty() {
        hold.patch("/*rows*/", pick(held.rows, UNDO_ROWS))?;
    }
    if held.rows {
        hold.insert_str(0, HOLD_ROWS);
        let leave = if lists {
            "viewportLeave(slot.parentElement,slot)"
        } else {
            "gone.set(slot,slot.parentElement)"
        };
        hold.insert_str(0, &format!("function windowLeave(slot){{{leave};}}"));
    }
    dom.patch(&format!("function {entry}"), &hold)
}

#[cfg(test)]
#[path = "leaving_tests.rs"]
mod tests;
