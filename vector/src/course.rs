//! The values of drawings that have a `transition`, at a time (CSS Transitions 1 §3), for a host whose
//! platform does not play them.

use crate::record::{Geometry, Moving, Seg};
use exact_motion::{native::transition, NativeTiming, TimingFunction, TransitionProperty};
use std::collections::HashMap;

/// A shape with a transition: the node of the scene that it is from, and its place in the drawing of that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mover {
    pub node: u32,
    pub place: u16,
}

/// The values of a page's shapes that have a transition. It is empty in a page without one, and until the
/// first [`Self::seek`], each value is at its end.
#[derive(Clone, Debug, Default)]
pub struct Course {
    now: Option<f64>,
    still: bool,
    moves: bool,
    values: HashMap<(Mover, Moving), Moved>,
}

/// The numbers of a value, and what can only change at once: the commands of an outline.
#[derive(Debug, Clone, Default, PartialEq)]
struct Value {
    numbers: Vec<f32>,
    fixed: Vec<u8>,
}

#[derive(Clone, Debug)]
struct Moved {
    to: Value,
    change: Option<Change>,
}

/// A transition that runs.
#[derive(Clone, Debug)]
struct Change {
    from: Vec<f32>,
    /// The start that a change back is compared with, and the part of the duration that this one has
    /// (CSS Transitions 1 §3.2).
    adjusted: Vec<f32>,
    part: f64,
    begins: f64,
    timing: NativeTiming,
}

impl Change {
    /// How far it is from its start, 0, to its end, 1. None from its end on.
    fn progress(&self, now: f64) -> Option<f64> {
        let NativeTiming { curve, stiffness, damping, mass, points, .. } = self.timing;
        let (since, duration) = (now - self.begins, f64::from(self.timing.duration) * self.part);
        if since >= duration {
            return None;
        } else if since <= 0. {
            return Some(0.);
        }
        let parameters = if curve == 5 { [stiffness, damping, mass, 0.] } else { points };
        let parameters = parameters.map(f64::from);
        let curve = transition(TransitionProperty::All, curve as i32, duration, 0., parameters)?;
        Some(match curve.timing {
            TimingFunction::Spring(spring) => 1. - spring.sample(1., 0., since).displacement,
            TimingFunction::Easing(easing) => easing.progress(since / duration),
        })
    }

    fn at(&self, progress: f64, to: &[f32]) -> Vec<f32> {
        let between = |(from, to): (&f32, &f32)| from + (to - from) * progress as f32;
        self.from.iter().zip(to).map(between).collect()
    }
}

impl Course {
    /// Asks for the values at `now`, in seconds. When `still`, those that changed since the last time are at
    /// their ends at once, and the others go on.
    pub fn seek(&mut self, now: f64, still: bool) {
        (self.now, self.still, self.moves) = (Some(now), still, false);
    }

    /// Whether one of the values that were asked for since the last [`Self::seek`] is under way.
    pub fn moves(&self) -> bool {
        self.moves
    }

    /// The nodes that it has values of.
    pub fn nodes(&self) -> impl Iterator<Item = u32> + '_ {
        self.values.keys().map(|(mover, _)| mover.node)
    }

    /// Forgets the values of the other nodes.
    pub fn retain(&mut self, keeps: impl Fn(u32) -> bool) {
        self.values.retain(|(mover, _), _| keeps(mover.node));
    }

    /// Gives the colour that shows, of one that the scene has as 0xRRGGBBAA. The parts are premultiplied on
    /// their way (CSS Color 4 §12.3).
    pub fn colour(&mut self, mover: Mover, what: Moving, timing: NativeTiming, colour: u32) -> [f32; 4] {
        let [r, g, b, a] = colour.to_be_bytes().map(f32::from);
        let mut value = Value { numbers: vec![r * a, g * a, b * a, a], fixed: vec![] };
        self.show((mover, what), timing, &mut value);
        let a = value.numbers[3].clamp(0., 255.);
        let part = |i: usize| if a > 0. { (value.numbers[i] / a).clamp(0., 255.) } else { 0. };
        [part(0), part(1), part(2), a]
    }

    pub(crate) fn dash_offset(&mut self, mover: Mover, timing: NativeTiming, offset: &mut f32) {
        let mut value = Value { numbers: vec![*offset], fixed: vec![] };
        self.show((mover, Moving::DashOffset), timing, &mut value);
        *offset = value.numbers[0];
    }

    pub(crate) fn outline(&mut self, mover: Mover, timing: NativeTiming, outline: &mut Geometry) {
        let mut value = Value::default();
        each(outline, &mut value.fixed, |number| value.numbers.push(*number));
        self.show((mover, Moving::Outline), timing, &mut value);
        let mut numbers = value.numbers.into_iter();
        each(outline, &mut vec![], |number| *number = numbers.next().unwrap_or(*number));
    }

    /// Puts what shows now in the place of a value.
    fn show(&mut self, key: (Mover, Moving), timing: NativeTiming, value: &mut Value) {
        let Some(now) = self.now else { return };
        let Some(moved) = self.values.get_mut(&key).filter(|it| match self.still {
            true => it.to == *value,
            false => it.to.fixed == value.fixed,
        }) else {
            self.values.insert(key, Moved { to: value.clone(), change: None });
            return;
        };
        let progress = moved.change.as_ref().and_then(|it| it.progress(now));
        if moved.to != *value {
            let last = moved.change.take().zip(progress);
            let shown = last.as_ref().map(|(last, progress)| last.at(*progress, &moved.to.numbers));
            let shown = shown.unwrap_or_else(|| moved.to.numbers.clone());
            let back = last.filter(|(last, _)| timing.curve != 5 && last.adjusted == value.numbers);
            let (adjusted, part) = match back {
                Some((last, progress)) => {
                    let part = (progress * last.part + 1. - last.part).abs().min(1.);
                    (moved.to.numbers.clone(), part)
                }
                None => (shown.clone(), 1.),
            };
            let delay = f64::from(timing.delay) * if timing.delay < 0. { part } else { 1. };
            moved.to = value.clone();
            let change = Change { from: shown, adjusted, part, begins: now + delay, timing };
            moved.change = (change.from != value.numbers).then_some(change);
        }
        let Some((change, progress)) = moved.change.as_ref().and_then(|it| Some((it, it.progress(now)?))) else {
            moved.change = None;
            return;
        };
        value.numbers = change.at(progress, &moved.to.numbers);
        self.moves = true;
    }
}

/// Visits the numbers of an outline, and adds what has to agree for two outlines to have a way between them
/// (CSS Shapes 1 §4.3).
fn each<'a>(outline: &'a mut Geometry, fixed: &mut Vec<u8>, mut visit: impl FnMut(&'a mut f32)) {
    match outline {
        Geometry::Path(segments) => {
            for segment in segments {
                fixed.push(match segment {
                    Seg::Move(..) => b'M',
                    Seg::Line(..) => b'L',
                    Seg::Cubic(..) => b'C',
                    Seg::Close => b'Z',
                });
                match segment {
                    Seg::Move(x, y) | Seg::Line(x, y) => [x, y].into_iter().for_each(&mut visit),
                    Seg::Cubic(a, b, c, d, x, y) => [a, b, c, d, x, y].into_iter().for_each(&mut visit),
                    Seg::Close => {}
                }
            }
        }
        Geometry::Ellipse { cx, cy, rx, ry } => {
            fixed.push(b'E');
            [cx, cy, rx, ry].into_iter().for_each(visit);
        }
        Geometry::Rect { x, y, w, h, rx, ry } => {
            fixed.push(b'R');
            [x, y, w, h, rx, ry].into_iter().for_each(visit);
        }
    }
}
