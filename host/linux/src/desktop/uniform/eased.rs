//! What a `transition` eases of what the states of elements set. The window's player is told where they
//! put each box, as it is of a change of the element's own style, and gives what the box has on the way.
use super::*;
use exact_motion::{Property as Slot, Value};

/// One thing that a state makes of a box whose `transition` brings it there.
pub(in crate::desktop) struct Eased {
    of: Of,
    state: (State, u32),
    to: Value,
}

/// A property of a box, and the node that shows it: the box, or the caption in it.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::desktop) struct Of {
    pub target: Target,
    pub slot: Slot,
    pub node: u32,
}

/// Where the states of elements put it now, or none if that is where it rests.
pub(in crate::desktop) type End = (Of, Option<Value>);

/// What a stage asks of the window's player.
pub(in crate::desktop) trait Plays {
    /// What nodes show in place of what the page and the states of their elements say.
    fn played(&self) -> Vec<Look>;
    fn turn(&self, ends: &[End]);
}

pub(in crate::desktop) const SIDES: [Slot; 4] = [
    Slot::BorderTopColor,
    Slot::BorderRightColor,
    Slot::BorderBottomColor,
    Slot::BorderLeftColor,
];

/// Finds in `looks` what is eased. Each side of a border is a look of its own there.
pub(super) fn eased(
    scene: &exact_scene::Snapshot,
    controls: &[Control],
    looks: &mut Vec<Look>,
) -> Vec<Eased> {
    let mut boxes = HashMap::new();
    for c in controls.iter().filter(|c| draws(c) && c.hover.is_some()) {
        let Some(motion) = &c.motion else { continue };
        let node = c.target.node;
        let paints = [Slot::BackgroundColor, Slot::Opacity];
        for slot in paints.into_iter().chain(SIDES) {
            if motion.passes(slot) {
                boxes.insert((node, slot), c);
            }
        }
        if motion.passes(Slot::Color) {
            boxes.insert(
                (native::hover::caption(scene, c.kind, node), Slot::Color),
                c,
            );
        }
    }
    if boxes.is_empty() {
        return vec![];
    }
    let mut eased = vec![];
    let mut all = Vec::with_capacity(looks.len());
    for look in looks.drain(..) {
        let one = |other| Look { other, ..look };
        let parts = match look.other {
            Other::Border(sides, colours) if boxes.contains_key(&(look.node, SIDES[0])) => {
                let sides = (0..4)
                    .map(|side| sides & 1 << side)
                    .filter(|side| *side != 0);
                sides
                    .map(|side| one(Other::Border(side, colours)))
                    .collect()
            }
            _ => vec![look],
        };
        for look in parts {
            all.push(look);
            let (slot, colours) = match look.other {
                Other::Background(colours) => (Slot::BackgroundColor, colours),
                Other::Ink(colours) => (Slot::Color, colours),
                Other::Border(side, colours) => (SIDES[side.trailing_zeros() as usize], colours),
                Other::Opacity(_) => (Slot::Opacity, [0; 2]),
                // GTK's style sheet has the scale, and the host fades no picture in.
                Other::Scale(_) | Other::Tint(_) | Other::Arrival(_) => continue,
            };
            let Some(c) = boxes.get(&(look.node, slot)) else {
                continue;
            };
            let to = match look.other {
                Other::Opacity(opacity) => Value::scalar(opacity.clamp(0., 1.).into()),
                _ => {
                    let [red, green, blue, alpha] =
                        colours[usize::from(c.palette.dark)].to_be_bytes();
                    Value::rgba8(red, green, blue, alpha)
                }
            };
            let (target, node) = (c.target, look.node);
            eased.push(Eased {
                of: Of { target, slot, node },
                state: (look.state, look.element),
                to,
            });
        }
    }
    *looks = all;
    eased
}

impl StageData {
    /// Tells the player where the elements of this stage put its boxes now.
    pub(super) fn ease(&self) {
        let player = self.player.borrow();
        let Some(player) = &*player else { return };
        let (eased, elements) = (self.eased.borrow(), self.elements.borrow());
        let mut told = self.ends.borrow_mut();
        if eased.is_empty() && told.is_empty() {
            return;
        }
        let states = self.now();
        let mut ends: Vec<End> = vec![];
        // Those of a node are together, and a later state covers an earlier one.
        let own = |look: &&Eased| elements.contains_key(&look.state.1);
        for Eased { of, state, to } in eased.iter().filter(own) {
            let to = states.contains(state).then_some(*to);
            let same = ends.iter_mut().rev();
            let mut same = same.take_while(|(it, _)| it.node == of.node);
            match same.find(|(it, _)| it == of) {
                Some((_, end)) => *end = to.or(*end),
                None => ends.push((*of, to)),
            }
        }
        let lost = told.iter().filter(|(_, end)| end.is_some());
        let lost = lost.filter(|(of, _)| !ends.iter().any(|(it, _)| it == of));
        let lost: Vec<_> = lost.map(|(of, _)| (*of, None)).collect();
        ends.extend(lost);
        if !ends.is_empty() {
            player.turn(&ends);
        }
        *told = ends;
    }
}
