//! One Tab stop and arrow keys in each keyboard group (LLP 1172.011 E6).

use super::interaction::{END, HOME};
use super::*;
use std::collections::HashSet;

impl Model {
    /// The controls to search for groups. An app that can have none searches nothing.
    fn grouped(&self) -> Option<&[Control]> {
        let controls = self.frame.groups.then_some(&*self.frame.controls)?;
        #[cfg(test)]
        self.scans.set(self.scans.get() + 1);
        Some(controls)
    }

    /// The group with built-in keys around a control.
    pub(super) fn group_of(&self, member: Target) -> Option<&Control> {
        recovery::owner(self.grouped()?, member).filter(|owner| owner.keys.is_some())
    }

    /// Before a frame leaves, remember a neighbour of each last member of a group that goes.
    pub(super) fn keep_stops(&mut self, old: &[Control]) {
        let controls = &self.frame.controls;
        let at = |controls: &[Control], n| controls.iter().position(|c| node(c.target) == n);
        self.stops.retain(|group, stop| {
            if at(controls, *group).is_none() {
                return false;
            }
            if at(controls, *stop).is_some_and(|i| controls[i].enabled && !controls[i].hidden) {
                return true;
            }
            let gone = at(old, *stop).map(|i| old[i].target);
            let next = gone.and_then(|t| recovery::direct(old, t, controls));
            next.map(|next| *stop = node(next)).is_some()
        });
    }

    /// The group members that Tab passes over.
    pub(super) fn passed(&self) -> HashSet<Target> {
        let mut passed = HashSet::new();
        let Some(controls) = self.grouped() else {
            return passed;
        };
        for owner in controls.iter().filter(|c| c.keys.is_some()) {
            let group = recovery::read_direct(controls, owner);
            let focused = |t: &Target| self.focused == Some(Hit::Control(*t));
            let last = self.stops.get(&node(owner.target));
            let last = |t: &Target| Some(&node(*t)) == last;
            let stop = (group.stops.iter().position(focused))
                .or(group.entry())
                .or_else(|| group.stops.iter().position(last))
                .unwrap_or(0);
            let others = group.stops.iter().enumerate().filter(|(i, _)| *i != stop);
            passed.extend(others.map(|(_, t)| t).chain(&group.hidden));
        }
        passed
    }

    /// Whether the focused control is in a group that has the arrow keys.
    pub(super) fn in_group(&self) -> bool {
        matches!(self.focused, Some(Hit::Control(t)) if self.group_of(t).is_some())
    }

    /// Move the focus within its group. False leaves the key to the focused control.
    pub(super) fn move_in_group(&mut self, symbol: u32, control: bool) -> bool {
        use exact_core_engine::recovery::Step;
        let step = match symbol {
            HOME => Step::Home,
            0xff51 => Step::Left,
            0xff52 => Step::Up,
            0xff53 => Step::Right,
            0xff54 => Step::Down,
            END => Step::End,
            _ => return false,
        };
        let Some(Hit::Control(focused)) = self.focused else {
            return false;
        };
        let controls = &self.frame.controls;
        let moved = self.group_of(focused).and_then(|owner| {
            let group = recovery::read_direct(controls, owner);
            let at = group.stops.iter().position(|&t| t == focused)?;
            let order = group.order(at, owner.keys?, step, control, owner.rtl)?;
            Some((order.first().map(|&i| group.stops[i]), group.radio()))
        });
        let Some((next, radio)) = moved else {
            return false;
        };
        self.dirty |= !self.keyboard_focus;
        self.keyboard_focus = true;
        if let Some(target) = next {
            self.focus(Some(Hit::Control(target)));
            self.reveal(target);
            if radio {
                self.activate(Hit::Control(target));
            }
        }
        true
    }
}

pub(super) use crate::desktop::groups::{node, Node};
