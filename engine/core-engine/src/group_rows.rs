//! Keys that reach unmounted rows of a virtualized group (LLP 1172.015 E11).
use super::*;
#[cfg(exact_core_no_std)]
use alloc::collections::BTreeMap as HashMap;
use exact_core::scene_delta::{Properties, ReaderProjection, StringProperty};
use exact_core::style_ir::Display;
use exact_core_plan::{BOUNDARIES, OFF};
use exact_scene::choices::starts;
#[cfg(not(exact_core_no_std))]
use std::collections::HashMap;

/// The one virtualized list in a keyboard group.
pub struct GroupRows {
    pub list: u32,
    /// The element around each mounted row, and its index.
    pub mounted: HashMap<u32, usize>,
    pub count: usize,
}

/// Where an item stands to the rows of the virtualized list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPlace {
    Before,
    Row(usize),
    After,
}

/// An item that takes the focus, as the host shows it.
#[derive(Clone, Copy, Debug)]
pub struct Stop {
    pub node: u32,
    pub place: RowPlace,
    /// Whether the typed text starts its label.
    pub named: bool,
}

/// Where a key goes from the focused item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    First,
    Last,
    Next,
    /// The first item after the focused branch that no other item holds.
    Child,
    Previous,
    /// The next item whose label starts with what a person typed. A single letter starts after the
    /// focused item.
    Typed(String),
}

/// What the keys reach, in reading order.
#[derive(Clone, Copy)]
enum Spot {
    /// A mounted item, by its place in the stops of the host.
    Stop(usize),
    /// A half-open range without mounted stops. Seeking the last item
    /// of a long menu needs only the last row of this range.
    Rows(usize, usize),
    /// One of the items of such a row, if the row had the focus.
    Item(usize, usize),
}

/// Whether the keys of a listbox or a tree reach a list in it.
#[cfg(all(exact_choice_keys, not(exact_android_canvas)))]
pub(super) fn in_choices(reader: &ReaderProjection, list: SlotId) -> bool {
    let owner = reader.ancestor(list, |id| {
        id != list && reader.get(id).is_some_and(|row| boundary(&row.properties))
    });
    owner.and_then(|id| reader.get(id)).is_some_and(|row| {
        row.properties.has_role_token("listbox") || row.properties.has_role_token("tree")
    })
}

fn boundary(row: &Properties) -> bool {
    row.string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "dialog")
        || BOUNDARIES.iter().any(|word| row.has_role_token(word))
}

/// The item of a mounted row at a place that `exact_core_plan::RowItem` gives.
fn item_at(
    reader: &ReaderProjection,
    node: SlotId,
    role: &str,
    left: &mut usize,
) -> Option<SlotId> {
    let row = reader.get(node)?.properties;
    if boundary(&row) {
        return None;
    }
    if row.has_role_token(role)
        || role == "menuitem"
            && (row.has_role_token("menuitemcheckbox") || row.has_role_token("menuitemradio"))
    {
        if *left == 0 {
            return Some(node);
        }
        *left -= 1;
    }
    let mut children = Vec::new();
    let children = reader.append_children(node, &mut children);
    let mut children = children.iter();
    children.find_map(|&child| item_at(reader, child, role, left))
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The only virtualized list among the items of a group, or the group itself. None if the group
    /// is off, or stands in something that is.
    fn group_list(&self, group: u32) -> Option<SlotId> {
        if const { SELECT & exact_core_plan::WINDOWS == 0 } {
            return None;
        }
        let (session, group) = self.mounted_node(group)?;
        let reader = session.reader();
        let inside = |list: &SlotId| {
            let mut off = publication::visibility::hidden(&reader, *list);
            let mut around = None;
            reader.ancestor(*list, |id| {
                let Some(row) = reader.get(id) else {
                    return true;
                };
                // The keys still move in a group that only a screen reader passes over.
                let heard = |flag| around.is_some() && flag == PropId::AccessibilityElementsHidden;
                off |= OFF
                    .iter()
                    .any(|&flag| !heard(flag) && row.properties.flag(flag as u16) == Some(true))
                    || row.layout.is_some_and(|l| l.display == Display::None);
                if around.is_none() && (id == group || boundary(&row.properties)) {
                    around = Some(id);
                }
                false
            });
            around == Some(group) && !off
        };
        let mut lists = session.virtualized_list_slots().into_iter().filter(inside);
        lists.next().filter(|_| lists.next().is_none())
    }

    /// None if the keys of the group need only its mounted items.
    pub fn group_rows(&self, group: u32) -> Option<GroupRows> {
        let rows = self.indexed_group(group)?;
        (rows.mounted.len() != rows.count).then_some(rows)
    }

    fn indexed_group(&self, group: u32) -> Option<GroupRows> {
        let list = self.group_list(group)?;
        let session = self.session.as_ref()?;
        let (rows, count) = session.list_rows_mounted(list)?;
        let reader = session.reader();
        let mounted = rows
            .into_iter()
            .filter_map(|(slot, row)| Some((reader.number(slot)?, row)));
        Some(GroupRows {
            list: reader.number(list)?,
            mounted: mounted.collect(),
            count,
        })
    }

    /// The item that a key reaches, and its list. The row is mounted then. `stops` are in
    /// reading order. `focused` is no stop when Tab enters the group. None keeps the focus.
    pub fn reach_item(
        &mut self,
        group: u32,
        focused: u32,
        stops: &[Stop],
        reach: &Reach,
    ) -> Option<(u32, u32)> {
        let list = self.group_list(group)?;
        let session = self.session.as_ref()?;
        let (rows, count) = session.list_rows_mounted(list)?;
        let reader = session.reader();
        let number = reader.number(list)?;
        let rows: HashMap<_, _> = rows.into_iter().collect();
        // The list can have moved since the host read its stops.
        let mounted = |stop: &Stop, row| {
            let id = self.view.numbers.resolve(&reader, stop.node);
            let held = id.and_then(|id| reader.ancestor(id, |id| rows.contains_key(&id)));
            held.is_some_and(|held| rows[&held] == row)
        };
        let (_, group) = self.mounted_node(group)?;
        let owner = reader.get(group)?.properties;
        let (role, wraps) = if owner.has_role_token("menu") {
            ("menuitem", true)
        } else if owner.has_role_token("tablist") {
            ("tab", true)
        } else if owner.has_role_token("tree") {
            ("treeitem", false)
        } else {
            ("option", false)
        };
        let from = stops.iter().position(|stop| stop.node == focused);
        let first = stops
            .iter()
            .take_while(|stop| stop.place == RowPlace::Before)
            .count();
        let mut order: Vec<_> = (0..first).map(Spot::Stop).collect();
        let mut next = first;
        let mut row = 0;
        while row < count {
            let end = match stops.get(next).map(|stop| stop.place) {
                Some(RowPlace::Row(at)) => at.min(count),
                _ => count,
            };
            if row < end {
                order.push(Spot::Rows(row, end));
                row = end;
                continue;
            }
            let start = next;
            while stops
                .get(next)
                .is_some_and(|stop| stop.place == RowPlace::Row(row))
            {
                next += 1;
            }
            if start < next && stops[start..next].iter().all(|stop| mounted(stop, row)) {
                order.extend((start..next).map(Spot::Stop));
            } else if from.is_some_and(|from| (start..next).contains(&from)) {
                let items = session.row_items(list, row, role)?;
                order.extend((0..items.len()).map(|item| Spot::Item(row, item)));
            } else {
                order.push(Spot::Rows(row, row + 1));
            }
            row += 1;
        }
        order.extend((next..stops.len()).map(Spot::Stop));
        let at = from.and_then(|from| {
            let before = stops[..from].iter().rev();
            let nth = before
                .take_while(|stop| stop.place == stops[from].place)
                .count();
            order.iter().position(|spot| match *spot {
                Spot::Stop(i) => i == from,
                Spot::Rows(..) => false,
                Spot::Item(_, item) => item == nth,
            })
        });
        let (backward, typed) = match reach {
            Reach::First => (false, ""),
            Reach::Last => (true, ""),
            Reach::Next if wraps => {
                order.rotate_left(at? + 1);
                (false, "")
            }
            Reach::Previous if wraps => {
                order.rotate_left(at?);
                (true, "")
            }
            Reach::Next | Reach::Child => {
                order.drain(..=at?);
                (false, "")
            }
            Reach::Previous => {
                order.truncate(at?);
                (true, "")
            }
            Reach::Typed(text) => {
                let single = usize::from(text.chars().count() == 1);
                order.rotate_left(at? + single);
                (false, text.as_str())
            }
        };
        let fits = |item: &exact_core_plan::RowItem| {
            starts(&item.label, typed) && !(item.nested && matches!(reach, Reach::Child))
        };
        enum Destination {
            Mounted(u32),
            InRow(usize, usize),
        }
        let find = |spot: Spot| match spot {
            Spot::Stop(i) => {
                // The list can have lost the last rows of that frame.
                let lost = matches!(stops[i].place, RowPlace::Row(row) if row >= count);
                (!lost && (typed.is_empty() || stops[i].named))
                    .then_some(Destination::Mounted(stops[i].node))
            }
            Spot::Rows(start, end) => {
                let in_row = |row| {
                    let items = session.row_items(list, row, role)?;
                    let mut items = items.iter().filter(|item| fits(item));
                    let item = if backward {
                        items.next_back()
                    } else {
                        items.next()
                    }?;
                    Some(Destination::InRow(row, item.at))
                };
                if backward {
                    (start..end).rev().find_map(in_row)
                } else {
                    (start..end).find_map(in_row)
                }
            }
            Spot::Item(row, item) => {
                let items = session.row_items(list, row, role)?;
                let item = items.get(item).filter(|item| fits(item))?;
                Some(Destination::InRow(row, item.at))
            }
        };
        let destination = if backward {
            order.into_iter().rev().find_map(find)
        } else {
            order.into_iter().find_map(find)
        }?;
        let (row, mut item) = match destination {
            Destination::Mounted(node) => return Some((node, number)),
            Destination::InRow(row, item) => (row, item),
        };
        let session = self.session.as_mut()?;
        let row = session.reveal_position(list, row).ok()??;
        self.view.forget_frames();
        self.view.status.changed(false);
        let reader = self.session.as_ref()?.reader();
        let item = item_at(&reader, row, role, &mut item)?;
        Some((reader.number(item)?, number))
    }
}

#[cfg(all(exact_choice_keys, not(exact_android_canvas)))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Apple sends the focused node from the applied scene. Read the stops of
    /// that group here so an item can share a row with other stops.
    pub(super) fn seek_group_item(
        &mut self,
        group: u32,
        focused: u32,
        key: &str,
        typing: bool,
    ) -> Option<u32> {
        use exact_scene::{flag, state, Authored, Kind, Role};
        let reach = match key {
            _ if typing => Reach::Typed(key.to_owned()),
            "Home" => Reach::First,
            "End" => Reach::Last,
            "Next" => Reach::Next,
            "Child" => Reach::Child,
            "Previous" => Reach::Previous,
            _ => return None,
        };
        let rows = self.indexed_group(group)?;
        let scene = self.view.scene.snapshot();
        let owner = scene.role(group)?;
        let mut stops = Vec::new();
        let mut stack = vec![(group, RowPlace::Before)];
        let mut after = false;
        while let Some((node, place)) = stack.pop() {
            let item = scene.item(node)?;
            let role = scene.role(node)?;
            if node != group
                && matches!(
                    role,
                    Role::Tree
                        | Role::Listbox
                        | Role::Tablist
                        | Role::Menu
                        | Role::Toolbar
                        | Role::Grid
                        | Role::Radiogroup
                        | Role::Dialog
                )
            {
                continue;
            }
            if item.node.flags & flag::DISABLED != 0
                || scene.inert(node)
                || scene.display_none(node)
                || scene
                    .row::<Authored>(node)
                    .is_some_and(|(a, _)| a.state & (state::HIDDEN | state::ARIADISABLED) != 0)
            {
                continue;
            }
            after |= node == rows.list;
            let place = if let Some(&at) = rows.mounted.get(&node) {
                RowPlace::Row(at)
            } else if after && place == RowPlace::Before {
                RowPlace::After
            } else {
                place
            };
            let member = match owner {
                Role::Tree => role == Role::Treeitem,
                Role::Listbox => role == Role::Option,
                Role::Tablist => role == Role::Tab,
                Role::Menu => matches!(
                    role,
                    Role::Menuitem | Role::Menuitemradio | Role::Menuitemcheckbox
                ),
                _ => return None,
            };
            if member
                && (item.node.flags & flag::PRESSABLE != 0
                    || matches!(
                        Kind::of(item.node.kind),
                        Some(Kind::Checkbox | Kind::Switch)
                    ))
            {
                stops.push(Stop {
                    node,
                    place,
                    named: typing && scene.name(node).is_some_and(|name| starts(&name, key)),
                });
            }
            stack.extend(item.children.iter().rev().map(|&child| (child, place)));
        }
        if !typing && key == "Child" {
            if owner != Role::Tree || scene.row::<Authored>(focused)?.0.state & state::EXPANDED == 0
            {
                return None;
            }
            let child = |id| exact_scene::choices::branch(&*scene, group, id) == Some(focused);
            // Each row wrapper has the branch of the virtual list's children.
            // A list in a different branch leaves this one in mounted order.
            if !scene
                .item(rows.list)?
                .children
                .first()
                .copied()
                .is_some_and(child)
            {
                return stops
                    .iter()
                    .find(|stop| child(stop.node))
                    .map(|stop| stop.node);
            }
            stops.retain(|stop| stop.node == focused || child(stop.node));
        }
        #[cfg(not(exact_native))]
        drop(scene);
        let (item, _) = self.reach_item(group, focused, &stops, &reach)?;
        (item != focused).then_some(item)
    }
}
