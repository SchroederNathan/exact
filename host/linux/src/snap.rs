//! Scroll snap positions, from the areas inside one scroller (CSS Scroll Snap 1).

/// How long a wheel or touchpad rests before its next turn starts another swipe. No event says
/// that a wheel has stopped.
pub const QUIET: std::time::Duration = std::time::Duration::from_millis(120);

#[derive(Clone, Copy)]
struct Area {
    start: f64,
    size: f64,
    align: u8,
    /// `scroll-snap-stop="always"`.
    always: bool,
}

#[derive(Clone, Default)]
pub struct Stops {
    mandatory: bool,
    padding: [f64; 2],
    areas: Vec<Area>,
}

impl Stops {
    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// The length of the port inside its `scroll-padding`.
    fn room(&self, page: f64) -> f64 {
        (page - self.padding[0] - self.padding[1]).max(0.)
    }

    /// Where one area rests in the port when the port is nearest to `value`.
    fn rest(&self, area: &Area, value: f64, page: f64, upper: f64) -> Option<f64> {
        let start = area.start - self.padding[0];
        let excess = area.size - self.room(page);
        let at = if excess > 0. {
            value.clamp(start, start + excess)
        } else {
            match area.align {
                1 => start,
                2 => start + excess,
                3 => start + excess / 2.,
                _ => return None,
            }
        };
        Some(at.clamp(0., (upper - page).max(0.)))
    }

    /// Where a swipe from `from` to `wanted` is held: at the first `scroll-snap-stop="always"` on
    /// its way, or else at `wanted`.
    pub fn held(&self, from: f64, wanted: f64, page: f64, upper: f64) -> f64 {
        let way = (wanted - from).signum();
        // Rounding can leave the swipe a fraction of a pixel before the stop that it starts from.
        let passed = |at: &f64| way * (at - from) > 0.5 && way * (wanted - at) > 0.;
        let marked = self.areas.iter().filter(|area| area.always);
        marked
            .filter_map(|area| self.rest(area, from, page, upper))
            .filter(passed)
            .min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs()))
            .unwrap_or(wanted)
    }

    /// Whether a move from `from` to `to` came to rest at an element with
    /// `scroll-snap-stop="always"`. A move inside one that is longer than the port did not.
    #[cfg(feature = "pointing")]
    pub fn stopped(&self, from: f64, to: f64, page: f64, upper: f64) -> bool {
        let mut marked = self.areas.iter().filter(|area| area.always);
        marked.any(|area| {
            self.rest(area, from, page, upper)
                .is_some_and(|at| (at - from).abs() > 0.5 && (at - to).abs() <= 0.5)
        })
    }

    // Same range projection and tie break as the native SnapAreas reader.
    pub fn destination(&self, value: f64, page: f64, upper: f64) -> f64 {
        self.nearest(value, page, upper, |_| true).unwrap_or(value)
    }

    /// The stop nearest to `value` of those that `may` admits, if it takes hold there.
    fn nearest(&self, value: f64, page: f64, upper: f64, may: impl Fn(f64) -> bool) -> Option<f64> {
        let mut best = None;
        let mut distance = f64::INFINITY;
        for area in &self.areas {
            let Some(candidate) = self.rest(area, value, page, upper).filter(|at| may(*at)) else {
                continue;
            };
            let d = (candidate - value).abs();
            if d < distance || (d == distance && best.is_some_and(|best| candidate < best)) {
                best = Some(candidate);
                distance = d;
            }
        }
        best.filter(|_| self.mandatory || distance <= self.room(page) / 3.)
    }

    /// Where `scrollBy` from `from` to `wanted` rests: at a stop ahead, never back at `from`.
    /// With no stop in reach, `proximity` leaves it at `wanted`.
    #[cfg(feature = "pointing")]
    pub fn moved(&self, from: f32, wanted: f32, page: f64, upper: f64) -> Option<f32> {
        let ahead = |at: f64| (at as f32 - from) * (wanted - from) > 0.;
        let stop = self.nearest(wanted.into(), page, upper, ahead);
        let rest = stop
            .map(|at| at as f32)
            .or_else(|| (!self.mandatory).then_some(wanted))?;
        Some(self.held(from.into(), rest.into(), page, upper) as f32)
    }

    /// Where a step from `from` to `wanted` rests. A step that would fall back goes on to the
    /// next stop, or to the first place that no stop holds. There can be neither.
    #[cfg(feature = "pointing")]
    pub fn step(&self, from: f32, wanted: f32, page: f64, upper: f64) -> Option<f32> {
        let rest = self.free_step(from, wanted, page, upper)?;
        Some(self.held(from.into(), rest.into(), page, upper) as f32)
    }

    #[cfg(feature = "pointing")]
    fn free_step(&self, from: f32, wanted: f32, page: f64, upper: f64) -> Option<f32> {
        let forward = wanted > from;
        let ahead = |at: f64| Some(at as f32).filter(|at| (*at > from) == forward && *at != from);
        let rest = self.destination(wanted.into(), page, upper);
        if let Some(rest) = ahead(rest) {
            return Some(rest);
        }
        let way = if forward { 1. } else { -1. };
        let free = rest + way * ((self.room(page) / 3.).floor() + 1.);
        let free = self.destination(free.clamp(0., (upper - page).max(0.)), page, upper);
        let next = |area| self.rest(area, -way * f64::INFINITY, page, upper);
        let places = self.areas.iter().filter_map(next).chain([free]);
        places
            .filter_map(ahead)
            .min_by(|a, b| (a - from).abs().total_cmp(&(b - from).abs()))
    }
}

pub fn stops(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    node: u32,
) -> [Stops; 2] {
    let mut axes = [Stops::default(), Stops::default()];
    let Some(port) = companion.nodes.get(&node).and_then(|m| m.snap) else {
        return axes;
    };
    let (x, y, mandatory) = port.axes;
    if !x && !y {
        return axes;
    }
    let [top, right, bottom, left] = port.padding.map(|n| n as f64 / 64.);
    axes[0].padding = [left, right];
    axes[1].padding = [top, bottom];
    let mut queue = vec![(node, 0., 0.)];
    while let Some((id, dx, dy)) = queue.pop() {
        let Some(owner) = scene.item(id) else {
            continue;
        };
        for &child in &owner.children {
            let Some(item) = scene.item(child) else {
                continue;
            };
            let n = item.node;
            let (left, top) = (dx + n.x, dy + n.y);
            if let Some(snap) = companion.nodes.get(&child).and_then(|m| m.snap) {
                let [mt, mr, mb, ml] = snap.margin.map(|n| n as f32 / 64.);
                for (index, (on, start, len)) in [
                    (x, left - ml, (n.width + ml + mr).max(0.)),
                    (y, top - mt, (n.height + mt + mb).max(0.)),
                ]
                .into_iter()
                .enumerate()
                {
                    let align = match snap.align[index] {
                        0 => continue,
                        // The container names the sides, and these distances count from the left.
                        end @ 1..=2 if port.rtl && index == 0 => 3 - end,
                        align => align,
                    };
                    if on {
                        axes[index].mandatory = mandatory;
                        axes[index].areas.push(Area {
                            start: start.into(),
                            size: len.into(),
                            align,
                            always: snap.always,
                        });
                    }
                }
            }
            if n.flags & exact_scene::flag::SCROLLS == 0 {
                queue.push((child, left, top));
            }
        }
    }
    axes
}
