//! What a page shows otherwise while the pointer is over an element, the keyboard's focus is on it, or it
//! is pressed. A page holds both, so that such a change needs no turn of the engine.
use crate::{Item, Page};
use std::ops::Range;

// A scene has the table of what `:hover` changes under this condition (`scene/src/lib.rs`).
#[cfg(any(
    exact_hover_look,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours)),
))]
mod rows;
#[cfg(not(any(
    exact_hover_look,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours)),
)))]
mod rows {
    pub fn hovered(_: &exact_scene::Snapshot, _: crate::Colours) -> Vec<super::Look> {
        vec![]
    }
}
pub use rows::hovered;

/// A state of an element. What a later one changes covers what an earlier one does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// None that a person brings about: the host says what the node itself shows, as an animation and a
    /// transition do.
    Played,
    /// CSS's `:hover`.
    Over,
    /// `:focus-visible`.
    Keyed,
    /// `:active`.
    Held,
}

/// One thing that a node shows otherwise while `element`, which is the node or around it, is in a state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub node: u32,
    pub state: State,
    pub element: u32,
    pub other: Other,
}

/// Colours are in the scene's light and dark column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Other {
    Background([u32; 2]),
    /// The colour of some sides of the border: a bit for each, from the top one round to the left.
    Border(u8, [u32; 2]),
    Ink([u32; 2]),
    /// The tint of a picture.
    Tint([u32; 2]),
    Opacity(f32),
    /// Its `scale` in each direction, in place of its own. A page does not have it: a host that can shows
    /// it by where it draws the element.
    Scale([f32; 2]),
    /// How far an image's own picture has come over the one that stood in for it. It has the time of
    /// `fadeDuration` for that when it comes late.
    Arrival(f32),
}

impl Look {
    /// What a node shows from now on, whatever the states of its elements say.
    pub fn played(node: u32, other: Other) -> Self {
        Self {
            node,
            state: State::Played,
            element: node,
            other,
        }
    }

    /// What it changes of a page.
    pub(crate) fn changes(&self, to: To) -> Change {
        Change { look: *self, to }
    }

    /// Whether both are of the same thing of a node.
    pub fn alike(&self, other: &Self) -> bool {
        self.node == other.node
            && match (self.other, other.other) {
                (Other::Border(sides, _), Other::Border(others, _)) => sides == others,
                (one, other) => std::mem::discriminant(&one) == std::mem::discriminant(&other),
            }
    }

    /// The look with its opacity, if that is what it changes.
    pub fn opacity(&self) -> Option<(&Self, f32)> {
        match self.other {
            Other::Opacity(opacity) => Some((self, opacity)),
            _ => None,
        }
    }

    /// The node, if its opacity is what this changes.
    pub fn fades(&self) -> Option<u32> {
        self.opacity().map(|_| self.node)
    }
}

/// An opacity as the renderer has it.
pub(crate) fn byte(opacity: f32) -> u8 {
    (opacity.clamp(0., 1.) * 255. + 0.5) as u8
}

/// What a page has otherwise while an element is in a state.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub look: Look,
    pub to: To,
}

#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// The colour of these items.
    Colour(Range<usize>, [u8; 4]),
    /// The colour of some sides of this one of [`Page::borders`], as in [`Other::Border`].
    Sides(usize, u8, [u8; 4]),
    /// The opacity of this one of [`Page::fades`].
    Opacity(usize, u8),
}

/// The page that a view has, and the states of its elements that change it, for a host that does not
/// have what the page was lowered from.
#[derive(Default)]
pub struct Live {
    /// None when no state changes it.
    page: Option<Page>,
    shown: Vec<(State, u32)>,
    played: Vec<Look>,
}

impl Live {
    /// Takes a new page, and gives what to show of it while the elements in `states` are in those and
    /// what is `played` shows, each [`Look::played`].
    pub fn take(&mut self, page: Page, states: &[(State, u32)], played: &[Look]) -> Page {
        *self = Self::default();
        if page.changes.is_empty() {
            return page;
        }
        self.shown = changing(&page, states);
        self.played = playing(&page, played);
        self.page.insert(page).shown(&self.shown, &self.played)
    }

    /// Gives the page while in `states`, if that is another than was given last.
    pub fn turn(&mut self, states: &[(State, u32)], played: &[Look]) -> Option<Page> {
        let page = self.page.as_ref()?;
        let now = (changing(page, states), playing(page, played));
        if now.0 == self.shown && now.1 == self.played {
            return None;
        }
        (self.shown, self.played) = now;
        Some(page.shown(&self.shown, &self.played))
    }
}

/// Those of `states` that change the page.
fn changing(page: &Page, states: &[(State, u32)]) -> Vec<(State, u32)> {
    let changes = |on: &(State, u32)| {
        let mut changes = page.changes.iter();
        changes.any(|change| (change.look.state, change.look.element) == *on)
    };
    let mut changing: Vec<_> = states.iter().copied().filter(changes).collect();
    changing.sort_unstable();
    changing.dedup();
    changing
}

/// Those of `played` that the page can show.
fn playing(page: &Page, played: &[Look]) -> Vec<Look> {
    let shows = |look: &Look| page.changes.iter().any(|change| change.look.alike(look));
    played.iter().copied().filter(shows).collect()
}

impl Page {
    fn shown(&self, states: &[(State, u32)], played: &[Look]) -> Self {
        let mut page = self.clone().changed(|look| part(states, look));
        for look in played {
            let changes = self.changes.iter().filter(|change| change.look.alike(look));
            for Change { to, .. } in changes {
                let to = match (to, look.other) {
                    (To::Opacity(fade, _), Other::Opacity(by) | Other::Arrival(by)) => {
                        To::Opacity(*fade, byte(by))
                    }
                    (
                        To::Colour(items, _),
                        Other::Background([to, _])
                        | Other::Border(_, [to, _])
                        | Other::Ink([to, _])
                        | Other::Tint([to, _]),
                    ) => To::Colour(items.clone(), to.to_be_bytes()),
                    (To::Sides(border, sides, _), Other::Border(_, [to, _])) => {
                        To::Sides(*border, *sides, to.to_be_bytes())
                    }
                    _ => continue,
                };
                page.change(to, 1.);
            }
        }
        page.settled()
    }

    /// The page while the elements in `states` are in those, and in no others from then on.
    pub fn while_in(self, states: &[(State, u32)]) -> Self {
        self.turned(|look| part(states, look))
    }

    /// The page with each change as far on its way as `by` says, from 0 to 1, and with no change from
    /// then on.
    pub fn turned(self, by: impl Fn(&Look) -> f32) -> Self {
        self.changed(by).settled()
    }

    fn changed(mut self, by: impl Fn(&Look) -> f32) -> Self {
        let mut changes = std::mem::take(&mut self.changes);
        changes.sort_by_key(|change| change.look.state);
        for Change { look, to } in changes {
            let by = by(&look).clamp(0., 1.);
            if by > 0. {
                self.change(to, by);
            }
        }
        self
    }

    pub(crate) fn settled(mut self) -> Self {
        self.fades.retain(|fade| fade.opacity != 255);
        self
    }

    fn change(&mut self, to: To, by: f32) {
        let turn = |colour: &mut [u8; 4], to| *colour = mixed(*colour, to, by);
        match to {
            To::Colour(items, to) => {
                for item in &mut self.items[items] {
                    match item {
                        Item::Quad(index) => turn(&mut self.quads[*index as usize].colour, to),
                        Item::Glyph(glyph) => turn(&mut glyph.colour, to),
                        Item::Outlined(outlined) => turn(&mut outlined.colour, to),
                        Item::Image(index) => {
                            if let Some(tint) = &mut self.images[*index as usize].tint {
                                turn(tint, to);
                            }
                        }
                        // What a state changes is not kept as letters.
                        Item::Shadow(_)
                        | Item::Shade(_)
                        | Item::Gradient(_)
                        | Item::Border(_)
                        | Item::Letters(_) => {}
                    }
                }
            }
            To::Sides(border, sides, to) => {
                let colours = self.borders[border].colours.iter_mut().enumerate();
                let set = colours.filter(|(side, _)| sides >> side & 1 != 0);
                set.for_each(|(_, colour)| turn(colour, to));
            }
            To::Opacity(fade, to) => {
                let opacity = &mut self.fades[fade].opacity;
                *opacity = between(*opacity, to, by).round() as u8;
            }
        }
    }
}

/// How far a look has come where nothing takes its time.
fn part(states: &[(State, u32)], look: &Look) -> f32 {
    f32::from(u8::from(states.contains(&(look.state, look.element))))
}

fn between(from: u8, to: u8, by: f32) -> f32 {
    f32::from(from) + (f32::from(to) - f32::from(from)) * by
}

/// The colour that is `by` of the way between two that are not premultiplied. The way is through the
/// premultiplied ones (CSS Color 4 §12.3), so a clear colour's red, green and blue have no part in it.
fn mixed(from: [u8; 4], to: [u8; 4], by: f32) -> [u8; 4] {
    let alpha = between(from[3], to[3], by);
    let much = match alpha > 0. {
        true => f32::from(to[3]) * by / alpha,
        false => by,
    };
    let colour = |i: usize| between(from[i], to[i], much).round() as u8;
    [colour(0), colour(1), colour(2), alpha.round() as u8]
}

#[cfg(test)]
#[path = "looks_tests.rs"]
mod tests;
