//! What the uniform renderer needs of the player, whose widgets only have the place of what they show.
use super::*;
use uniform::{End, Look as Shown, Other, Plays, SIDES};

impl Motion {
    /// Whether the box is elsewhere than in its place, plays keyframes, or fades or hides by itself.
    pub fn moves(&self, opacity: f32) -> bool {
        self.list.is_some()
            || self.visible.is_some()
            || [&self.animations, &self.exit]
                .iter()
                .any(|list| !list.0.is_empty())
            || self.degrees != 0.
            || [self.translate, self.scale] != [Value::ZERO, Value::new(1., 1.)]
            || opacity < 1. && self.passes(Slot::Opacity)
    }

    /// How many times as large as its layout the box is where it rests, at least once and at most eight times.
    pub fn grows(&self) -> f32 {
        let list = self.list.as_ref();
        let [a, b, c, d, ..] = list.map_or(IDENTITY, TransformList::matrix).map(f64::from);
        let (across, down) = (self.scale.x, self.scale.y);
        let [wide, high] = [[a, b], [c, d]].map(|[x, y]| (x * across).hypot(y * down));
        wide.max(high).clamp(1., 8.) as f32
    }

    /// Whether the background and the color of the text can change over time.
    pub fn tints(&self) -> [bool; 2] {
        [Slot::BackgroundColor, Slot::Color].map(|slot| {
            let mut lists = [&self.animations, &self.exit].into_iter();
            self.passes(slot) || lists.any(|list| list.properties().contains(&slot))
        })
    }

    /// Whether its `transition` names the property.
    pub fn passes(&self, slot: Slot) -> bool {
        (self.transitions.0.iter()).any(|row| row.property.covers(slot))
    }
}

impl Moved {
    /// Where the states of elements put it, if a transition goes there.
    pub(super) fn stated(&self, slot: Slot) -> Option<Value> {
        self.stated.iter().find(|(of, _)| of.slot == slot)?.1
    }

    fn side(&self, slot: Slot) -> Option<Value> {
        let paint = &self.paint;
        let sides = [
            paint.top_light,
            paint.right_light,
            paint.bottom_light,
            paint.left_light,
        ];
        let side = SIDES.iter().position(|side| *side == slot)?;
        Some(colour(sides[side]))
    }

    fn rest(&self, slot: Slot) -> Option<Value> {
        match slot {
            Slot::Opacity => Some(self.opacity),
            Slot::BackgroundColor => Some(colour(self.paint.background_light)),
            Slot::Color => self.ink,
            side => self.side(side),
        }
    }

    /// What it has in place of what the page has of it. An opacity of one covers what a state gives the
    /// box, as the style sheet does while the player fades it.
    fn played<'a>(&'a self, engine: &'a Engine, key: u64) -> impl Iterator<Item = Shown> + 'a {
        let [opacity, .., fill, ink] = self.shown;
        let own = [(Slot::BackgroundColor, fill), (Slot::Color, ink)];
        let own = own
            .into_iter()
            .filter(|(slot, _)| !self.stated.iter().any(|(of, _)| of.slot == *slot));
        let own = own.filter_map(move |(slot, value)| {
            let same = self.rest(slot)?.to_rgba8() == value.to_rgba8();
            (!same).then(|| look(key as u32, slot, value))
        });
        let stated = self.stated.iter().filter_map(move |(of, end)| {
            let value = engine.sampled_value(key, of.slot)?;
            let rests = end.is_none() && self.rest(of.slot) == Some(value);
            (!rests).then(|| look(of.node, of.slot, value))
        });
        let faded = self.styled[0].is_some_and(|rest| rest != opacity);
        let faded = faded.then(|| Shown::played(key as u32, Other::Opacity(1.)));
        own.chain(stated).chain(faded)
    }
}

fn look(node: u32, slot: Slot, value: Value) -> Shown {
    let colour = [u32::from_be_bytes(value.to_rgba8()); 2];
    let other = match slot {
        Slot::Opacity => Other::Opacity(value.x as f32),
        Slot::BackgroundColor => Other::Background(colour),
        Slot::Color => Other::Ink(colour),
        side => {
            let side = SIDES.iter().position(|it| *it == side);
            Other::Border(side.map_or(0, |side| 1 << side), colour)
        }
    };
    Shown::played(node, other)
}

impl State {
    /// Takes the sides of a border whose color a transition brings to that of a state.
    pub(super) fn edge(&mut self, key: u64) {
        let moved = &self.boxes[&key];
        for (of, end) in &moved.stated {
            if let Some(rest) = moved.side(of.slot) {
                let _ = self.engine.observe(Change {
                    node: key,
                    property: of.slot,
                    value: end.unwrap_or(rest),
                    velocity: None,
                });
            }
        }
    }
}

impl Plays for Weak<Player> {
    fn played(&self) -> Vec<Shown> {
        let Some(player) = self.upgrade() else {
            return vec![];
        };
        let state = player.state.borrow();
        let drawn = state.boxes.iter().filter(|(_, m)| m.drawn);
        let played = drawn.flat_map(|(key, m)| m.played(&state.engine, *key));
        let mut played: Vec<_> = played.collect();
        played.sort_by_key(|look| look.node);
        played
    }

    fn turn(&self, ends: &[End]) {
        let Some(player) = self.upgrade() else { return };
        let mut borrowed = player.state.borrow_mut();
        let State { engine, boxes, .. } = &mut *borrowed;
        let mut turned = false;
        for &(of, end) in ends {
            let key = key(of.target);
            let Some(moved) = boxes.get_mut(&key) else {
                continue;
            };
            let Some(rest) = moved.rest(of.slot) else {
                continue;
            };
            let mut to = |value| {
                let _ = engine.observe(Change {
                    node: key,
                    property: of.slot,
                    value,
                    velocity: None,
                });
            };
            let mut stated = moved.stated.iter_mut();
            match stated.find(|(it, _)| it.slot == of.slot) {
                Some(known) if *known == (of, end) => continue,
                // Another caption has taken the place of this one.
                Some((it, _)) if it.node != of.node && end.is_none() => continue,
                Some(known) => *known = (of, end),
                None => {
                    // A side of a border starts here.
                    if moved.side(of.slot).is_some() {
                        to(rest);
                    }
                    moved.stated.push((of, end));
                }
            }
            to(end.unwrap_or(rest));
            if let Some(value) = engine.sampled_value(key, of.slot) {
                moved.show(of.slot, value);
            }
            turned = true;
        }
        drop(borrowed);
        if turned {
            player.run();
        }
    }
}
