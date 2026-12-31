//! The window runs a nested message loop while a menu or a dialog is open.
use crate::tree::Id;
use display::host::choosing::Choices;
use std::sync::atomic::Ordering;

pub(crate) enum Request<F, M> {
    Files(F),
    Colour(Id, String),
    Select(u64, Id, M),
}

/// The list of a select, where the frame shows it.
pub(crate) struct Menu {
    pub list: Choices,
    /// The select's box in client pixels.
    pub under: display::Rect,
    /// The menu lines up with the right edge of the select, and its rows start there.
    pub rtl: bool,
}

impl Menu {
    pub fn of<C: crate::Sources>(display: &crate::Display<C>, node: u32) -> Option<(Id, Self)> {
        let host = &display.host;
        if !host.usable(node) {
            return None;
        }
        let shown = host.presented().into_iter().flat_map(|p| &p.controls);
        let place = shown.filter(|c| c.node == node).next_back()?;
        let grid = display::frame::Grid::new(host.size(), display.view.shown);
        let menu = Self {
            list: host.choices(node)?,
            under: grid.rect(place.rect.intersect(place.clip)),
            rtl: host.reads_leftward(node),
        };
        (!menu.under.is_empty()).then_some((Id::of(host, node)?, menu))
    }
}

#[derive(Default)]
pub(crate) enum Pending<F, M> {
    #[default]
    Idle,
    Queued(Request<F, M>),
    Dialog,
    Menu(Id),
}

impl<F, M> Pending<F, M> {
    pub fn post(&mut self, request: Request<F, M>) -> bool {
        // A newer press can replace a queued menu, but cannot displace a dialog.
        if !matches!(self, Self::Idle | Self::Queued(Request::Select(..))) {
            return false;
        }
        *self = Self::Queued(request);
        true
    }

    pub fn begin(&mut self, version: u64) -> Option<Request<F, M>> {
        // Only the menu has to line up with a box in the frame. A menu of an earlier frame waits
        // for `follow_frame`.
        let next = match self {
            Self::Queued(Request::Files(_) | Request::Colour(..)) => Self::Dialog,
            Self::Queued(Request::Select(at, id, _)) if *at == version => Self::Menu(*id),
            _ => return None,
        };
        match std::mem::replace(self, next) {
            Self::Queued(request) => Some(request),
            _ => None,
        }
    }

    /// Whether the window can take what a press opened. `away` is a hidden or minimized window.
    /// `returns` keeps the picker for a window that the same turn asked to come back.
    pub fn follow<C: crate::Sources>(
        &mut self,
        host: &mut crate::Host<C>,
        away: bool,
        returns: &mut bool,
    ) -> bool {
        *returns &= away;
        if away && !*returns {
            self.hide(host);
        }
        !away
    }

    pub fn hide<C: crate::Sources>(&mut self, host: &mut crate::Host<C>) {
        host.take_opened();
        if matches!(self, Self::Queued(_)) {
            *self = Self::Idle;
        }
    }

    pub fn lists(&self, id: Id) -> bool {
        matches!(self, Self::Menu(open) if *open == id)
    }
}

impl<F> Pending<F, Menu> {
    /// Move a queued menu to where this frame shows its select, or drop it when a person cannot use
    /// the select any more.
    /// Returns whether the window has to be asked for it again.
    pub fn follow_frame<C: crate::Sources>(&mut self, display: &crate::Display<C>) -> bool {
        let version = display.view.targets.version.load(Ordering::Acquire);
        let id = match self {
            Self::Queued(Request::Select(at, id, _)) if *at != version => *id,
            _ => return false,
        };
        let next = Menu::of(display, id.node).filter(|(now, _)| *now == id);
        let moved = next.is_some();
        *self = next.map_or(Self::Idle, |(id, menu)| {
            Self::Queued(Request::Select(version, id, menu))
        });
        moved
    }
}

#[cfg(test)]
const SELECT: Id = Id {
    session: 1,
    node: 2,
    generation: 3,
    opening: 0,
};

#[test]
fn a_menu_opens_only_over_the_frame_that_it_was_placed_in() {
    let mut pending = Pending::default();
    assert!(pending.post(Request::Select(3, SELECT, ())));
    assert!(pending.begin(4).is_none());
    assert!(pending.begin(3).is_some());
    pending = Pending::Idle;
    assert!(pending.post(Request::Select(4, SELECT, ())));
    assert!(pending.post(Request::Files(())));
    assert!(!pending.post(Request::Select(5, SELECT, ())));
    assert!(matches!(pending.begin(5), Some(Request::Files(_))));
}

#[test]
fn a_queued_menu_follows_its_select_through_a_repaint() {
    use crate::{Display, Input};
    let plan = contract::compile(
        r#"component App:
  state now = "start"
  action change(next: string):
    now = next
  action ask:
    showModal("ask")
  view:
    column:
      button "Move" press=change("moved") testId="moved"
      button "Remove" press=change("removed") testId="removed"
      button "Disable" press=change("disabled") testId="disabled"
      button "Inert" press=change("inert") testId="inert"
      button "Ask" press=ask testId="ask-first"
      if now == "moved":
        text "More" height=40
      if now != "removed":
        column inert=(now == "inert"):
          select value="tea" aria-label="Kind" disabled=(now == "disabled") testId="kind":
            option "Tea" value="tea"
            option "Rice" value="rice"
      dialog id="ask" aria-label="Sure?" width=20 height=20:
        text "?"
"#,
    )
    .unwrap();
    let changes = ["moved", "removed", "disabled", "inert", "ask-first"];
    let opens = changes.map(|change| {
        let mut display = Display::with_calls(plan.clone(), (), (320, 400), 96, || {}).unwrap();
        let show = |display: &mut Display| {
            display
                .dispatch(Input::Expose, |frame, _| Ok(frame))
                .unwrap();
            display.view.targets.version.load(Ordering::Acquire)
        };
        let before = show(&mut display);
        let node = display.host.find("kind").unwrap();
        let (id, menu) = Menu::of(&display, node).unwrap();
        let top = menu.under.y;
        let mut pending = Pending::<(), Menu>::default();
        assert!(pending.post(Request::Select(before, id, menu)));
        assert!(!pending.follow_frame(&display), "the same frame");

        let button = display.host.find(change).unwrap();
        display.host.press(button).unwrap();
        let version = show(&mut display);
        assert_ne!(version, before, "{change}");
        assert!(pending.begin(version).is_none(), "{change}: the old place");
        let asks = pending.follow_frame(&display);
        let menu = match pending.begin(version) {
            Some(Request::Select(_, _, menu)) => Some(menu),
            _ => None,
        };
        assert_eq!(asks, menu.is_some(), "{change}");
        menu.map(|menu| menu.under.y > top)
    });
    // Only a select that a person can still use keeps its list, below the text that came in.
    assert_eq!(opens, [Some(true), None, None, None, None]);
}

#[test]
fn an_open_dialog_excludes_a_menu_until_it_returns() {
    let mut pending = Pending::default();
    assert!(pending.post(Request::Files(())));
    assert!(pending.begin(4).is_some());
    assert!(!pending.post(Request::Select(4, SELECT, ())));
    assert!(!pending.lists(SELECT));
    pending = Pending::Idle;
    assert!(pending.post(Request::Select(4, SELECT, ())));
    assert!(pending.begin(4).is_some());
    assert!(pending.lists(SELECT));
    assert!(!pending.post(Request::Files(())));
    pending = Pending::Idle;
    assert!(pending.post(Request::Colour(SELECT, String::new())));
    assert!(pending.begin(5).is_some());
    assert!(!pending.post(Request::Select(5, SELECT, ())));
}

#[test]
fn a_dropped_dialog_leaves_the_next_press_free() {
    use crate::{files::Files, Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let host = &mut display.host;
    let node = host.find("pick").unwrap();
    let mut files = Files::default();
    let mut pending = Pending::Idle;
    let mut press = || {
        host.press(node).unwrap();
        Request::Files(files.take(host).unwrap().expect("ready for a new choice"))
    };
    assert!(pending.post(Request::Select(1, SELECT, ())));
    assert!(pending.begin(1).is_some());
    assert!(!pending.post(press()));
    assert!(pending.lists(SELECT));
    pending = Pending::Idle;

    // The window lost focus before showing the dialog.
    assert!(pending.post(press()));
    drop(pending.begin(1).unwrap());
    pending = Pending::Idle;

    // Posting the window message failed.
    assert!(pending.post(press()));
    pending = Pending::Idle;
    assert!(pending.post(press()));

    // Minimize with one request posted and another press still on the host.
    host.press(node).unwrap();
    pending.hide(host);
    assert!(host.take_opened().is_none());
    assert!(pending.begin(1).is_none());
    host.press(node).unwrap();
    assert!(files.take(host).unwrap().is_ok());
}

#[test]
fn a_picker_waits_for_the_window_that_it_brings_back() {
    use crate::{Display, Input};
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"file\" aria-label=\"Open\" testId=\"pick\"\n",
    )
    .unwrap();
    let mut display = Display::with_calls(plan, (), (320, 200), 96, || {}).unwrap();
    display
        .dispatch(Input::Expose, |frame, _| Ok(frame))
        .unwrap();
    let host = &mut display.host;
    let node = host.find("pick").unwrap();
    let mut pending = Pending::<(), ()>::default();
    let mut returns = true;
    host.press(node).unwrap();
    for _ in 0..2 {
        assert!(!pending.follow(host, true, &mut returns));
    }
    assert!(pending.follow(host, false, &mut returns));
    assert!(host.take_file().is_some());
    // The window has returned once. Minimized again, it drops a press.
    host.press(node).unwrap();
    assert!(!pending.follow(host, true, &mut returns));
    assert!(pending.follow(host, false, &mut returns));
    assert!(host.take_file().is_none());
}
