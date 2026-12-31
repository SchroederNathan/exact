//! Which rendition of an HLS stream plays, for each host whose player takes a choice (LLP 1042).
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// The longest master playlist that a host reads. A longer one keeps the ordinary start.
pub const LIMIT: usize = 128 << 10;

/// The box of a video in pixels of the screen.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Room {
    pub size: (u32, u32),
    /// The `object-fit` of the picture, as `image_box` takes it.
    pub fit: u32,
}

/// How many measurements count, and for how long.
const SAMPLES: usize = 4;
const FRESH: Duration = Duration::from_secs(30);
/// The share of a measured rate that a rendition may need. The Linux demuxer steps down
/// above the same share (`bandwidth-target-ratio`), so it keeps a start that this allows.
const SHARE: f64 = 0.8;

/// What the streams of one window measured last, in bits a second.
#[derive(Clone, Default)]
pub struct Rates(Arc<Mutex<VecDeque<(Instant, u32)>>>);

impl Rates {
    pub fn record(&self, at: Instant, rate: u32) {
        if rate > 0 {
            let mut all = self.0.lock().unwrap();
            all.push_back((at, rate));
            if all.len() > SAMPLES {
                all.pop_front();
            }
        }
    }

    /// Records `bytes` that came in `took`, from the request to the last byte.
    pub fn transfer(&self, at: Instant, bytes: u64, took: Duration) {
        if !took.is_zero() {
            self.record(at, (bytes as f64 * 8. / took.as_secs_f64()) as u32);
        }
    }

    /// The rate that a rendition may need at `at`, or none without a recent measurement.
    pub fn budget(&self, at: Instant) -> Option<f64> {
        let all = self.0.lock().unwrap();
        let fresh = all
            .iter()
            .filter(|(then, _)| at.saturating_duration_since(*then) < FRESH);
        fresh
            .map(|(_, rate)| f64::from(*rate) * SHARE)
            .reduce(f64::max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rendition {
    size: (u32, u32),
    /// The bits a second that it needs: its average, if the playlist has it.
    pub rate: u32,
    /// Its `BANDWIDTH`.
    pub peak: u32,
}

impl Rendition {
    fn pixels(&self) -> u64 {
        u64::from(self.size.0) * u64::from(self.size.1)
    }
}

/// The renditions of a master playlist that have a `RESOLUTION`.
pub fn renditions(master: &str) -> Vec<Rendition> {
    let read = |line: &str| {
        let list = line.trim_end().strip_prefix("#EXT-X-STREAM-INF:")?;
        let (w, h) = attribute(list, "RESOLUTION")?.split_once('x')?;
        let rate = |name| attribute(list, name)?.parse().ok().filter(|rate| *rate > 0);
        let peak = rate("BANDWIDTH");
        let rate = rate("AVERAGE-BANDWIDTH").or(peak)?;
        Some(Rendition {
            size: (w.parse().ok()?, h.parse().ok()?),
            rate,
            peak: peak.unwrap_or(rate),
        })
    };
    master.lines().filter_map(read).collect()
}

/// The rendition to start at: the largest one that fits the room, or the smallest if none does.
/// With a `budget`, the largest of those within it, or the cheapest if none is.
pub fn best(all: &[Rendition], room: Room, budget: Option<f64>) -> Option<Rendition> {
    let (width, height) = room.size;
    let enough = enough(all, room)?;
    let size = |r: &&Rendition| (r.pixels(), r.rate);
    let fits = |r: &&Rendition| {
        let (w, h) = r.size;
        // A rendition of another shape can fit on one side and be above the limit.
        r.pixels() <= enough
            && match room.fit {
                3 => w <= width || h <= height,
                _ => w <= width && h <= height,
            }
    };
    let fitting = all.iter().filter(fits);
    let affordable = |r: &&Rendition| budget.is_none_or(|budget| f64::from(r.rate) <= budget);
    let best = fitting.clone().filter(affordable).max_by_key(size);
    let best = best.or_else(|| fitting.min_by_key(|r| r.rate));
    best.or_else(|| all.iter().min_by_key(size)).copied()
}

/// The highest `rate` that shows more in the room. With `none`, every rendition is allowed, because
/// each shows at its own size.
pub fn most(all: &[Rendition], room: Room, rate: impl Fn(&Rendition) -> u32) -> Option<u32> {
    let enough = enough(all, room)?;
    let useful = all.iter().filter(|r| r.pixels() <= enough);
    useful.map(rate).max()
}

/// The pixels of the smallest rendition that the room does not enlarge, which is as sharp there as
/// a larger one. Without one, no number is enough. A room without a size has no answer.
fn enough(all: &[Rendition], room: Room) -> Option<u64> {
    let (width, height) = room.size;
    if width == 0 || height == 0 {
        return None;
    }
    let enough = all
        .iter()
        .filter(|Rendition { size: (w, h), .. }| match room.fit {
            2 | 5 => *w >= width || *h >= height,
            4 => false,
            _ => *w >= width && *h >= height,
        });
    Some(enough.map(Rendition::pixels).min().unwrap_or(u64::MAX))
}

/// A value of an attribute list. A quoted value can hold commas.
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut quoted = false;
    let mut fields = list.split(move |c| {
        quoted ^= c == '"';
        c == ',' && !quoted
    });
    fields.find_map(|field| field.trim_start().strip_prefix(name)?.strip_prefix('='))
}
