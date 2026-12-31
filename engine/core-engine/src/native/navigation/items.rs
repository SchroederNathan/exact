use super::{encode_chrome_spec, fact, insert, side, ChromeItem, RouteTree, Sides};

const TOOL: u32 = 1 << 6;
const SPACE: u32 = 1 << 7;
const READOUT: u32 = 1 << 5;
const SELECTED: u32 = 1 << 9;
const SEGMENT: u32 = 1 << 17;
#[cfg(any(not(exact_core_product), exact_back_display))]
const BACK: u32 = 1 << 20;

impl RouteTree<'_> {
    pub(super) fn find_back_control(&self, route: u32, sides: &Sides) -> u32 {
        let Some(back_name) = self.back else { return 0 };
        if !self.nav.names.contains_key(back_name) {
            return 0;
        }
        let mut stack = vec![route];
        while let Some(cur) = stack.pop() {
            let Some(node) = self.nav.nodes.get(&cur) else {
                continue;
            };
            if cur != route
                && (self.nav.routes.contains_key(&cur) || node.facts & fact::HIDDEN != 0)
            {
                continue;
            }
            if node.name.as_deref() == Some(back_name)
                && (node.facts & fact::PRESS != 0
                    || (cfg!(exact_invokers)
                        && self.nav.modal_back
                        && super::modal_target(&sides.invocations, cur).is_some()))
            {
                return cur;
            }
            stack.extend(self.rows.children(cur).iter().rev().copied());
        }
        0
    }

    /// Give the Back control of each pushed route that says `navigationBackDisplay="text"` an item
    /// with its title. A route without the word follows the nearest element around it.
    #[cfg(any(not(exact_core_product), exact_back_display))]
    pub(super) fn publish_back_titles(
        &self,
        sides: &mut Sides,
        pushed: &std::collections::BTreeSet<u64>,
    ) {
        use exact_core::scene_delta::columns::Value;
        let super::BarRows {
            reader, numbers, ..
        } = self.rows;
        for route in self.nav.routes.values() {
            let bar = sides.chrome.get(&u64::from(route.node)).map(|(bar, _)| bar);
            let Some(back) = bar.filter(|b| b.bar != 2 && b.back != 0).map(|b| b.back) else {
                continue;
            };
            let above = |slot: &_| reader.get(*slot)?.layout?.parent;
            let text = std::iter::successors(numbers.resolve(reader, route.node), above)
                .find_map(|slot| {
                    let columns = reader.get(slot)?.properties.carried()?;
                    match columns.get(exact_schema::PropId::NavigationBackDisplay as u16) {
                        Some(Value::Str(word)) => Some(word.with_str(|word| word == "text")),
                        _ => None,
                    }
                })
                .unwrap_or(false);
            if !text || !route.key.is_some_and(|key| pushed.contains(&key)) {
                continue;
            }
            let (title, ..) = self.chrome_item_spec(back, sides);
            // Keep the row even for an empty title so BarReads tracks edits to text
            // inside a Back control outside the header.
            let item = ChromeItem::new(back, route.node, 0, 0, 0, 0);
            let row = (sides.chrome_items.entry(u64::from(back)))
                .or_insert_with(|| (item, encode_chrome_spec(&title, "", "")));
            row.0.flags |= BACK;
        }
    }

    #[cfg(all(exact_host_appkit, any(not(exact_core_product), exact_bar_placement)))]
    pub(super) fn publish_window_commands(&self, sides: &mut Sides, route: u32) {
        use exact_core::scene_delta::columns::Value;
        let super::BarRows {
            reader, numbers, ..
        } = self.rows;
        let Some(&bar) = self.rows.children(route).iter().find(|&&id| {
            let Some(row) = numbers
                .resolve(reader, id)
                .and_then(|slot| reader.get(slot))
            else {
                return false;
            };
            row.properties.carried().is_some_and(|c| {
                matches!(c.get(exact_schema::PropId::ToolbarPlacement as u16),
                    Some(Value::Str(word)) if *word == "window")
            })
        }) else {
            return;
        };
        let row = &self.nav.nodes[&bar];
        if row.facts & fact::HIDDEN != 0 {
            return;
        }
        let Some(name) = &row.name else { return };
        side(sides, exact_scene::Covered::new(bar, 1));
        let mode = numbers
            .resolve(reader, bar)
            .and_then(|slot| reader.get(slot))
            .and_then(|row| {
                row.properties
                    .string(exact_core::scene_delta::StringProperty::Value)
            })
            .map_or(0, |word| {
                word.with_str(|word| match word {
                    "both" => 1u32,
                    "icons" => 2,
                    "labels" => 3,
                    _ => 0,
                })
            });
        let mut needs_defaults = self
            .rows
            .children(bar)
            .iter()
            .any(|id| self.nav.nodes[id].facts & fact::HIDDEN != 0);
        for (ordinal, &id) in self.rows.children(bar).iter().enumerate() {
            let node = &self.nav.nodes[&id];
            if node.facts & fact::HIDDEN != 0 {
                continue;
            }
            let Some(command) = &node.name else {
                continue;
            };
            let (title, symbol, label) = self.chrome_item_spec(id, sides);
            let flags = TOOL | 1 | (mode << 26) | (u32::from(node.disabled) << 1) | node.bar_flags;
            let item = ChromeItem::new(id, route, bar, ordinal as u32, flags, 0);
            let mut identity = encode_chrome_spec(&label, name, command);
            // AppKit restores the whole arrangement even when this window opens
            // with some commands hidden. Send the declaration order once.
            if needs_defaults {
                use core::fmt::Write;
                for id in self.rows.children(bar) {
                    if let Some(key) = &self.nav.nodes[id].name {
                        write!(identity, "{}:{key}", key.len()).unwrap();
                    }
                }
                needs_defaults = false;
            }
            insert(sides, item, encode_chrome_spec(&title, &symbol, &identity));
        }
    }

    /// `search` says that the page's navigation item has room for a search controller.
    pub(super) fn publish_toolbar(
        &self,
        sides: &mut Sides,
        route: u32,
        page: u32,
        mut search: bool,
    ) {
        let Some(&bar) = self.rows.children(page).last() else {
            return;
        };
        let row = &self.nav.nodes[&bar];
        if !row.bottom_toolbar || row.facts & (fact::HIDDEN | fact::AUTHORED) != 0 {
            return;
        }
        // Cover the row only when UIKit can represent every visible child.
        let mut items = Vec::new();
        for (ordinal, &id) in self.rows.children(bar).iter().enumerate() {
            let props = &self.nav.nodes[&id];
            if props.facts & fact::HIDDEN != 0 {
                continue;
            }
            let item = if props.facts & fact::SEARCH != 0 {
                std::mem::take(&mut search).then(|| {
                    let (flags, ..) = self.search_item(id, page, bar);
                    let flags = TOOL | flags | (u32::from(props.disabled) << 1);
                    (
                        ChromeItem::new(id, route, bar, ordinal as u32, flags, 0),
                        encode_chrome_spec("", "", ""),
                    )
                })
            } else {
                self.bar_item(sides, id, route, bar, ordinal, TOOL)
            };
            let Some(item) = item else { return };
            items.push(item);
        }
        if items.iter().any(|(item, _)| item.flags & SPACE == 0) {
            side(sides, exact_scene::Covered::new(bar, 1));
            for (item, spec) in items {
                insert(sides, item, spec);
            }
        }
    }

    /// The tabs of the header's tab list, each with the list it belongs to.
    pub(super) fn publish_segments(&self, sides: &mut Sides, list: u32, route: u32, header: u32) {
        let mut ordinal = 0;
        let mut stack = vec![list];
        while let Some(id) = stack.pop() {
            let Some(node) = self.nav.nodes.get(&id) else {
                continue;
            };
            if node.facts & (fact::HIDDEN | fact::LAYER) != 0 {
                continue;
            }
            let item = (id != list)
                .then(|| self.bar_item(sides, id, route, header, ordinal, SEGMENT))
                .flatten()
                .filter(|(item, _)| item.flags & READOUT == 0);
            let Some((mut item, spec)) = item else {
                stack.extend(self.rows.children(id).iter().rev().copied());
                continue;
            };
            let selected = sides
                .roles
                .get(&u64::from(id))
                .is_some_and(|(a, _)| a.state & exact_scene::state::SELECTED != 0);
            item.flags |= if selected { SELECTED } else { 0 };
            item.results = list;
            insert(sides, item, spec);
            ordinal += 1;
        }
    }

    pub(super) fn bar_item(
        &self,
        sides: &Sides,
        id: u32,
        route: u32,
        bar: u32,
        ordinal: usize,
        flags: u32,
    ) -> Option<(ChromeItem, String)> {
        let node = self.nav.nodes.get(&id)?;
        let facts = node.facts;
        let item = |bits| ChromeItem::new(id, route, bar, ordinal as u32, flags | bits, 0);
        if facts & fact::SELECT != 0 {
            return (!self.nav.drawn_bars && flags <= 1).then(|| {
                let row = item(u32::from(node.disabled) << 1);
                (row, encode_chrome_spec("", "", ""))
            });
        }
        let action = facts & (fact::PRESS | fact::OPENS | fact::DISABLED | fact::LINK) != 0;
        let readout = flags != TOOL
            && node.readout_kind
            && self.rows.children(id).is_empty()
            && facts & fact::STATUS != 0
            && !action;
        if !action && !readout {
            return (flags == TOOL && facts == fact::BOX && self.rows.children(id).is_empty())
                .then(|| (item(SPACE), String::new()));
        }
        let (title, symbol, label) = self.chrome_item_spec(id, sides);
        let bar_flags = node.bar_flags;
        if !readout
            && !node.search_control
            && bar_flags & (3 << 13) == 0
            && title.is_empty()
            && symbol.is_empty()
            && label.is_empty()
        {
            return None;
        }
        let disabled = node.disabled
            || (!readout
                && facts & (fact::PRESS | fact::OPENS) == 0
                && !sides.hrefs.contains_key(&u64::from(id)));
        let mut row =
            item((u32::from(disabled) << 1) | if readout { READOUT } else { 0 } | bar_flags);
        if node.search_control {
            let pressed = sides
                .roles
                .get(&u64::from(id))
                .is_some_and(|(a, _)| a.state & exact_scene::state::PRESSED != 0);
            let selector = facts & fact::PRESS == 0;
            row.flags |= (1 << 11)
                | (u32::from(pressed) << 9)
                | (u32::from(selector) << 10)
                | (u32::from(node.scopes_on_entry) << 15);
        }
        Some((row, encode_chrome_spec(&title, &symbol, &label)))
    }
}
