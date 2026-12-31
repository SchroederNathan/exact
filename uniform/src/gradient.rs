use crate::{
    Shape,
    outline::{Matrix, Outline},
};
use exact_uniform_text::Mask;
use std::sync::Arc;

/// The most entries of a ramp: the shortest side of the atlas.
const LONGEST: u32 = 1024;
/// The most entries to a device pixel, so that a step of one pixel is a whole `f32`.
const FINEST: u32 = 63;

/// Colours in a row.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ramp {
    colours: Colours,
    pub length: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Colours {
    /// Those along a gradient's line, at the middles of equal parts of it. Where each stop is, as the bits
    /// of an `f32`, and its red, green, blue and alpha.
    Line(Vec<(u32, [u8; 4])>),
    /// Those of the pixels of a shape between these edges, row after row.
    Pixels(Arc<Painted>, [i32; 4]),
}

/// An outline in the colours of a gradient (SVG 2 §14.2). The colours of its pixels are found here and not on
/// a device, because no device takes a square root as another does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Painted {
    pub outline: Outline,
    /// From the middle of a circle to its edge, or along a line.
    pub radial: bool,
    /// Maps device pixels to where the circle has the radius 1, or the line goes from 0 to 1. The bits of `f64`s.
    to_unit: [u64; 6],
    /// Where each is, and its red, green, blue and alpha, each from 0 to 255. The bits of `f32`s.
    stops: Vec<[u32; 5]>,
}

/// A box whose colour changes along a line. A device adds and multiplies whole numbers to find
/// a pixel's entry, so none rounds its own way (LLP 1172.023.007 D3).
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    pub ramp: Arc<Ramp>,
    pub shape: Shape,
    /// The pixel `x` to the right of the one that holds the top left corner and `y` below it
    /// takes the entry `line[2] + (line[0] * x + line[1] * y + line[3]) / 65536`, or the end
    /// that is nearest.
    pub line: [i32; 4],
    /// The index of its group in the page.
    pub group: u32,
}

/// Where a stop is and its red, green, blue and alpha, multiplied by the alpha.
pub(crate) fn multiplied((at, [red, green, blue, alpha]): &(f32, [u8; 4])) -> (f64, [f64; 4]) {
    let part = f64::from(*alpha) / 255.;
    let [red, green, blue] = [red, green, blue].map(|channel| f64::from(*channel) * part);
    (f64::from(*at), [red, green, blue, f64::from(*alpha)])
}

/// The mean of the stops' alphas.
pub(crate) fn opacity<T>(stops: &[(T, [u8; 4])]) -> u8 {
    let sum: usize = stops.iter().map(|(_, colour)| usize::from(colour[3])).sum();
    (sum / stops.len().max(1)) as u8
}

impl Ramp {
    pub(crate) fn opacity(&self) -> u8 {
        match &self.colours {
            Colours::Line(stops) => opacity(stops),
            Colours::Pixels(painted, _) => {
                let alphas = painted.stops.iter().map(|it| f32::from_bits(it[4]));
                (alphas.sum::<f32>() / painted.stops.len().max(1) as f32) as u8
            }
        }
    }

    /// Red, green, blue and alpha of each entry, one row for each, multiplied by the alpha.
    pub fn mask(&self) -> Mask {
        let entries = match &self.colours {
            Colours::Line(stops) => self.line(stops),
            Colours::Pixels(painted, edges) => painted.pixels(*edges),
        };
        let rows = (0..4).flat_map(|row| entries.iter().map(move |entry| entry[row]));
        Mask {
            left: 0,
            top: 0,
            width: self.length,
            height: 4,
            coverage: rows.map(|value| (value + 0.5) as u8).collect(),
        }
    }

    /// The colours between the stops are those between them multiplied by their alphas (CSS Images 3 §3.4.2).
    fn line(&self, stops: &[(u32, [u8; 4])]) -> Vec<[f64; 4]> {
        let stops = stops
            .iter()
            .map(|(at, colour)| multiplied(&(f32::from_bits(*at), *colour)));
        let stops: Vec<_> = stops.collect();
        let at = |nth: u32| (f64::from(nth) + 0.5) / f64::from(self.length);
        (0..self.length)
            .map(|nth| between(&stops, at(nth)))
            .collect()
    }
}

/// What a gradient has at a place between its stops, or at the nearest.
fn between(stops: &[(f64, [f64; 4])], at: f64) -> [f64; 4] {
    let next = stops.partition_point(|(stop, _)| *stop <= at);
    match (next.checked_sub(1).map(|last| stops[last]), stops.get(next)) {
        (Some((start, from)), Some((end, to))) => {
            let part = (at - start) / (end - start);
            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part)
        }
        (Some((_, colour)), None) => colour,
        (None, next) => next.map_or([0.; 4], |(_, colour)| *colour),
    }
}

impl Painted {
    /// `matrix` maps the unit circle or the line from 0 to 1 to device pixels. None if it has no area.
    pub(crate) fn new(
        outline: Outline,
        radial: bool,
        matrix: Matrix,
        stops: impl Iterator<Item = [f32; 5]>,
    ) -> Option<Self> {
        let [a, b, c, d, e, f] = matrix;
        let area = a * d - b * c;
        let to_unit = [d, -b, -c, a, c * f - d * e, b * e - a * f].map(|part| part / area);
        to_unit.iter().all(|part| part.is_finite()).then(|| Self {
            outline,
            radial,
            to_unit: to_unit.map(f64::to_bits),
            stops: stops.map(|stop| stop.map(f32::to_bits)).collect(),
        })
    }

    /// Parts of it, each with no more pixels than a ramp has entries. `origin` is where it is in its group.
    pub(crate) fn parts(self, origin: [i32; 2], group: u32) -> impl Iterator<Item = Gradient> {
        let [left, top, right, bottom] = self.outline.bounds().unwrap_or_default();
        let painted = Arc::new(self);
        let across = (left..right).step_by(LONGEST as usize);
        across.flat_map(move |left| {
            let painted = painted.clone();
            let right = right.min(left + LONGEST as i32);
            let width = right - left;
            let rows = LONGEST as i32 / width;
            (top..bottom).step_by(rows as usize).map(move |top| {
                let edges = [left, top, right, bottom.min(top + rows)];
                Gradient {
                    ramp: Arc::new(Ramp {
                        colours: Colours::Pixels(painted.clone(), edges),
                        length: (width * (edges[3] - top)) as u32,
                    }),
                    shape: Shape {
                        edges: std::array::from_fn(|i| (edges[i] + origin[i % 2]) as f32),
                        corners: Default::default(),
                    },
                    line: [1 << 16, width << 16, 0, 0],
                    group,
                }
            })
        })
    }

    /// The colours between the stops are those between them before they are multiplied by their alphas.
    fn pixels(&self, edges: [i32; 4]) -> Vec<[f64; 4]> {
        let [left, top, right, bottom] = edges;
        let [a, b, c, d, e, f] = self.to_unit.map(f64::from_bits);
        let stops = self.stops.iter().map(|stop| {
            let [at, colour @ ..] = stop.map(|bits| f64::from(f32::from_bits(bits)));
            (at, colour)
        });
        let stops: Vec<_> = stops.collect();
        let mask = self.outline.between(edges).rasterize();
        let covered = |x: i32, y: i32| {
            let mask = mask.as_ref()?;
            let column = u32::try_from(x - mask.left)
                .ok()
                .filter(|x| *x < mask.width)?;
            let row = u32::try_from(y - mask.top).ok()?;
            let nth = row * mask.width + column;
            mask.coverage.get(nth as usize).filter(|part| **part > 0)
        };
        let pixel = |x: i32, y: i32| {
            let Some(covered) = covered(x, y) else {
                return [0.; 4];
            };
            let [across, down] = [x, y].map(|at| f64::from(at) + 0.5);
            let (u, v) = (a * across + c * down + e, b * across + d * down + f);
            let at = if self.radial {
                (u * u + v * v).sqrt()
            } else {
                u
            };
            let [red, green, blue, alpha] = between(&stops, at);
            let alpha = alpha * f64::from(*covered) / 255.;
            let [red, green, blue] = [red, green, blue].map(|channel| channel * alpha / 255.);
            [red, green, blue, alpha]
        };
        let rows = top..bottom;
        rows.flat_map(|y| (left..right).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect()
    }
}

impl Gradient {
    /// `line` is where the gradient starts and ends in parts of the box.
    pub(crate) fn new(shape: Shape, line: [f32; 4], stops: &[(f32, u32)], group: u32) -> Self {
        let [left, top, right, bottom] = shape.edges.map(f64::from);
        let size = [right - left, bottom - top];
        let end = |i: usize| f64::from(line[i]) * size[i % 2];
        let [x, y] = [end(2) - end(0), end(3) - end(1)];
        // A line shorter than a pixel has no colour between its ends to show.
        let long = x.hypot(y).max(1.);
        let pixels = (long.ceil() as u32).min(LONGEST);
        // An odd number of entries to a pixel has one in its middle.
        let fine = (LONGEST / pixels).min(FINEST);
        let length = pixels * (fine - (1 - fine % 2));
        let step = [x, y].map(|by| by / long / long * f64::from(length));
        let first = [left.fract() + end(0), top.fract() + end(1)];
        let start = (0.5 - first[0]) * step[0] + (0.5 - first[1]) * step[1];
        let fixed = |entries: f64| (entries * 65536.).round() as i32;
        Self {
            ramp: Arc::new(Ramp {
                colours: Colours::Line(
                    stops
                        .iter()
                        .map(|(at, colour)| (at.to_bits(), colour.to_be_bytes()))
                        .collect(),
                ),
                length,
            }),
            shape,
            line: [
                fixed(step[0]),
                fixed(step[1]),
                start.floor() as i32,
                fixed(start - start.floor()),
            ],
            group,
        }
    }

    /// The part of an outline that it paints, and the pixel that the positions of that are from. None for
    /// one that paints a box.
    pub(crate) fn outline(&self) -> Option<(Outline, [i32; 2])> {
        let Colours::Pixels(painted, edges) = &self.ramp.colours else {
            return None;
        };
        let at = [0, 1].map(|i| self.shape.edges[i] as i32 - edges[i]);
        Some((painted.outline.between(*edges), at))
    }

    /// The entry of a pixel, from the one that holds the top left corner.
    pub fn entry(&self, x: i32, y: i32) -> u32 {
        let [right, down, whole, part] = self.line;
        let entry = ((right * x + down * y + part) >> 16) + whole;
        entry.clamp(0, self.ramp.length as i32 - 1) as u32
    }
}
