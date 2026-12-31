//! The menu that a button of the page opens, and where it stands (LLP 1271.005 D13).
//!
//! The window's half, which shows it, is `win32/popover.rs`.
use super::*;
use display::{frame::Grid, host::menus::Opened, paint::Control, Rect};

/// The part of a menu that stands at a coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// The left or the upper one.
    Near,
    Middle,
    /// The right or the lower one.
    Far,
}

/// A menu to show. The numbers count pixels of the window's client area.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub menu: Opened,
    pub opener: Rect,
    /// The box to leave uncovered, if the menu does not lie over it.
    pub beside: Option<Rect>,
    pub across: (i32, Edge),
    pub down: (i32, Edge),
    /// The menu is to the left or the right of its box.
    pub sideways: bool,
}

impl Shown {
    /// Publishing a move can race with Escape. Resume only if the host ended tracking.
    pub fn resumes(&self, shown: &Self, ended_by_host: bool) -> bool {
        ended_by_host && self.menu.serial == shown.menu.serial
    }
}

impl<C: Sources> Display<C> {
    /// The menu to show at its button, or at the box that it names while that shows. None when it
    /// has only lines, or when neither shows, as with a button that is scrolled away.
    pub fn popover(&self) -> Option<Shown> {
        let host = &self.host;
        let menu = host.opened_menu()?;
        menu.rows.iter().flatten().next()?;
        let frame = host.presented()?;
        let grid = Grid::new(host.size(), self.view.shown);
        let opener = menu.binding.opener.node;
        let opener = frame.controls.iter().rfind(|c| c.node == opener)?;
        let shows = |c: &&Control| !c.rect.intersect(c.clip).is_empty();
        let named = host.menu_anchor().and_then(|node| {
            let mut places = frame.places.iter();
            places.rfind(|c| c.node == node && shows(c))
        });
        let at = grid.rect(named.or(Some(opener).filter(shows))?.rect);
        let opener = grid.rect(opener.rect.intersect(opener.clip));
        Some(place(menu, at, opener))
    }

    /// The menu to show in the window. One that cannot show closes, so that it does not open later.
    pub fn settle_popover(&mut self, minimized: bool) -> Result<Option<Shown>, String> {
        let shown = self.popover().filter(|_| !minimized);
        if shown.is_none() {
            if let Some(menu) = self.host.opened_menu() {
                self.host.close_menu(menu.serial, None)?;
                // No other input has to follow, and a reader heard that the button expanded.
                if let Some(frame) = self.host.presented() {
                    self.view.publish_tree(&self.host, &frame.places);
                }
            }
        }
        Ok(shown)
    }
}

fn place(menu: Opened, at: Rect, opener: Rect) -> Shown {
    // From 1, the top, the bottom, the left and the right.
    let [side, cross] = menu.binding.sides();
    let sideways = matches!(side, 3 | 4);
    // Beside the box.
    let next = |start, length, before| match before {
        true => (start, Edge::Far),
        false => (start + length, Edge::Near),
    };
    // Along the box: level with one of its edges, in a corner next to it, or in the middle.
    let level = |start, length, [low, high]: [u32; 2]| match cross {
        c if c == low => (start + length, Edge::Far),
        c if c == high => (start, Edge::Near),
        c if c == low + 4 => next(start, length, true),
        c if c == high + 4 => next(start, length, false),
        _ => (start + length / 2, Edge::Middle),
    };
    let over = menu.binding.area == exact_schema::PositionArea::Center;
    let (across, down) = match side {
        3 | 4 => (next(at.x, at.w, side == 3), level(at.y, at.h, [1, 2])),
        1 | 2 => (level(at.x, at.w, [3, 4]), next(at.y, at.h, side == 1)),
        _ if over => (level(at.x, at.w, [3, 4]), level(at.y, at.h, [1, 2])),
        // Without a side it stands below, level with the edge where a line starts.
        _ if menu.binding.rtl => ((at.x + at.w, Edge::Far), next(at.y, at.h, false)),
        _ => ((at.x, Edge::Near), next(at.y, at.h, false)),
    };
    Shown {
        menu,
        opener,
        beside: (!over).then_some(at),
        across,
        down,
        sideways,
    }
}
