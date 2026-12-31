//! A Gaussian blur (Filter Effects 1 §9.3) in whole numbers, which every machine adds and multiplies to the
//! same pixels.
use crate::shadow::decay;

/// From this deviation on, three boxes one after the other stand for the Gaussian. They take no longer for
/// a larger one, and are within 3 percent of it, which Filter Effects 1 §9.3 allows from 2 on.
const LARGE: f64 = 8.;
/// All of a pixel, in parts that the pixels around it get.
const ONE: u32 = 1 << 16;

enum Kernel {
    /// The part of a pixel that itself and each one after it on a side gets.
    Weights(Vec<u32>),
    /// What each of the boxes gives of a pixel, in parts of [`ALL`]: `inner` to those up to `reach` away,
    /// and `end` to the next one on each side, which makes the deviation exact.
    Boxes { reach: usize, inner: u64, end: u64 },
}

const ALL: f64 = (1u64 << 32) as f64;

impl Kernel {
    fn new(deviation: f64) -> Self {
        let square = deviation * deviation;
        if deviation >= LARGE {
            // The square of a box's deviation is the mean square of how far its pixels are.
            let each = square / 3.;
            let reach = ((12. * each + 1.).sqrt() / 2. - 0.5) as usize;
            let far = reach as f64;
            let width = 2. * far + 1.;
            let end =
                width * (far * (far + 1.) - 3. * each) / 6. / (each - (far + 1.) * (far + 1.));
            let inner = ALL / (width + 2. * end);
            return Self::Boxes {
                reach,
                inner: inner as u64,
                end: (inner * end) as u64,
            };
        }
        let height = |at: usize| match (at * at) as f64 / 2. / square {
            far if far < 8. => decay(far),
            _ => 0.,
        };
        let heights: Vec<f64> = (0..=(deviation * 3.).ceil() as usize).map(height).collect();
        let sum = 2. * heights.iter().sum::<f64>() - heights[0];
        let part = |height: &f64| (height / sum * f64::from(ONE) + 0.5) as u32;
        let mut parts: Vec<u32> = heights.iter().map(part).collect();
        parts[0] = ONE - 2 * parts[1..].iter().sum::<u32>();
        Self::Weights(parts)
    }

    fn reach(&self) -> usize {
        match self {
            Self::Weights(parts) => parts.len() - 1,
            Self::Boxes { reach, .. } => 3 * (reach + 1),
        }
    }
}

/// How many pixels a blur of this deviation reaches.
pub(crate) fn reach(deviation: f64) -> u32 {
    match deviation > 0. {
        true => Kernel::new(deviation).reach() as u32,
        false => 0,
    }
}

/// Blurs rows of `width` pixels, each of values up to 255 times 256. All around them is clear, and
/// `deviation` is more than zero.
pub(crate) fn blur<const N: usize>(pixels: &mut Vec<[u16; N]>, width: usize, deviation: f64) {
    let kernel = Kernel::new(deviation);
    let height = pixels.len() / width;
    let turned = across(pixels, width, &kernel);
    *pixels = across(&turned, height, &kernel);
}

/// Blurs each row, and gives the rows as columns.
fn across<const N: usize>(from: &[[u16; N]], width: usize, kernel: &Kernel) -> Vec<[u16; N]> {
    let height = from.len() / width;
    let mut out = vec![[0; N]; from.len()];
    let mut line = vec![[0; N]; width];
    let mut sums = vec![[0; N]; width];
    for (y, row) in from.chunks_exact(width).enumerate() {
        if row.iter().all(|pixel| *pixel == [0; N]) {
            continue;
        }
        line.copy_from_slice(row);
        match kernel {
            Kernel::Weights(parts) => weigh(&mut line, &mut sums, parts),
            Kernel::Boxes { reach, inner, end } => {
                (0..3).for_each(|_| mean(&mut line, &mut sums, (*reach, *inner, *end)));
            }
        }
        for (x, pixel) in line.iter().enumerate() {
            out[x * height + y] = *pixel;
        }
    }
    out
}

fn weigh<const N: usize>(line: &mut [[u16; N]], sums: &mut [[u32; N]], parts: &[u32]) {
    let width = line.len();
    sums.fill([ONE / 2; N]);
    let mut add = |to: usize, from: usize, part: u32| {
        let pixels = &line[from.min(width)..];
        for (sum, pixel) in sums[to.min(width)..].iter_mut().zip(pixels) {
            for (sum, value) in sum.iter_mut().zip(pixel) {
                *sum += u32::from(*value) * part;
            }
        }
    };
    add(0, 0, parts[0]);
    for (far, part) in (1..).zip(&parts[1..]) {
        add(far, 0, *part);
        add(0, far, *part);
    }
    for (pixel, sum) in line.iter_mut().zip(sums) {
        *pixel = sum.map(|sum| (sum / ONE) as u16);
    }
}

fn mean<const N: usize>(
    line: &mut [[u16; N]],
    means: &mut [[u32; N]],
    (reach, inner, end): (usize, u64, u64),
) {
    let mut sum = [0u32; N];
    let value = |at: Option<usize>| at.and_then(|at| line.get(at)).map_or([0; N], |it| *it);
    let mut change = |pixel: [u16; N], by: fn(u32, u32) -> u32| {
        for (sum, value) in sum.iter_mut().zip(pixel) {
            *sum = by(*sum, value.into());
        }
        sum
    };
    (0..reach).for_each(|at| _ = change(value(Some(at)), |sum, value| sum + value));
    for (at, mean) in means.iter_mut().enumerate() {
        let sum = change(value(Some(at + reach)), |sum, value| sum + value);
        let ends = [at.checked_sub(reach + 1), Some(at + reach + 1)].map(value);
        *mean = std::array::from_fn(|i| {
            let ends = u64::from(ends[0][i]) + u64::from(ends[1][i]);
            ((u64::from(sum[i]) * inner + ends * end + (1 << 31)) >> 32) as u32
        });
        change(value(at.checked_sub(reach)), |sum, value| sum - value);
    }
    for (pixel, mean) in line.iter_mut().zip(means) {
        *pixel = mean.map(|mean| mean as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The largest difference, in steps of 1/255, between a blurred square and the same sums in full.
    fn furthest(side: usize, deviation: f64) -> f64 {
        let far = reach(deviation) as usize;
        let width = side + 2 * far;
        let inside = |at: usize| (far..far + side).contains(&at);
        let lit = |at: usize| inside(at % width) && inside(at / width);
        let mut pixels: Vec<[u16; 1]> = (0..width * width)
            .map(|at| [u16::from(lit(at)) * 255 * 256])
            .collect();
        blur(&mut pixels, width, deviation);
        let weight = |far: f64| (-far * far / 2. / deviation / deviation).exp();
        let all: f64 = (-900..=900).map(|far| weight(f64::from(far))).sum();
        let along = |at: usize| -> f64 {
            let parts = (far..far + side).map(|from| weight(at as f64 - from as f64));
            parts.sum::<f64>() / all
        };
        let along: Vec<f64> = (0..width).map(along).collect();
        let far = |(at, [value]): (usize, &[u16; 1])| {
            let sum = along[at % width] * along[at / width] * 255.;
            (f64::from(*value) / 256. - sum).abs()
        };
        pixels.iter().enumerate().map(far).fold(0., f64::max)
    }

    #[test]
    fn a_blur_is_a_gaussian() {
        for (side, deviation) in [(5, 0.4), (1, 1.), (20, 3.), (40, 7.9)] {
            let found = furthest(side, deviation);
            assert!(found < 1., "{side} {deviation}: {found}");
        }
        for (side, deviation) in [(9, 8.), (60, 8.3), (90, 20.), (200, 45.)] {
            let found = furthest(side, deviation);
            assert!(found < 0.03 * 255., "{side} {deviation}: {found}");
        }
    }
}
