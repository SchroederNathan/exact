//! The colours of a picture that a camera or an editor saved in a wider space than sRGB.
use std::sync::LazyLock;

/// A way from the colours of a profile to sRGB: each channel to light by its curve, then the light
/// of the three through a matrix (ICC.1:2022, annex F). Here is what each value of each channel
/// adds to the light of the red, the green and the blue of sRGB. The fourth number is 0, so that
/// the processor adds all at once.
pub(super) struct Colours([[[i32; 4]; 256]; 3]);

/// The steps of light that are told apart. Each is less than half a step of sRGB, also in the dark.
const STEPS: usize = 1 << 13;

/// How much finer than a step the sums are, in bits.
const FINER: u32 = 14;

/// What sRGB calls each step of light (IEC 61966-2-1).
static NAMES: LazyLock<[u8; STEPS]> = LazyLock::new(|| {
    let name = |step: usize| {
        let light = step as f32 / (STEPS - 1) as f32;
        let value = match light <= 0.003_130_8 {
            true => light * 12.92,
            false => 1.055 * light.powf(1. / 2.4) - 0.055,
        };
        (value * 255. + 0.5) as u8
    };
    std::array::from_fn(name)
});

/// The light of sRGB from that of the profile's connection space, which is in D50.
const TO_SRGB: [[f32; 3]; 3] = [
    [3.134_136, -1.617_386, -0.490_662],
    [-0.978_795, 1.916_254, 0.033_443],
    [0.071_955, -0.228_977, 1.405_386],
];

impl Colours {
    /// Reads a profile. `None` for one whose colours sRGB shows as they are, and for one that is no
    /// matrix with a curve for each channel, as those of printers and of grey pictures.
    pub(super) fn read(profile: &[u8]) -> Option<Self> {
        let tag = |name: &[u8; 4]| {
            let count = word(profile, 128)? as usize;
            let tags = profile.get(132..)?.chunks_exact(12).take(count);
            let tag = tags.into_iter().find(|tag| &tag[..4] == name)?;
            let (at, length) = (word(tag, 4)? as usize, word(tag, 8)? as usize);
            profile.get(at..at.checked_add(length)?)
        };
        if profile.get(16..24)? != b"RGB XYZ " {
            return None;
        }
        let part = |name| {
            let tag = tag(name).filter(|tag| tag.starts_with(b"XYZ "))?;
            Some([fixed(tag, 8)?, fixed(tag, 12)?, fixed(tag, 16)?])
        };
        let parts = [part(b"rXYZ")?, part(b"gXYZ")?, part(b"bXYZ")?];
        let curves = [
            curve(tag(b"rTRC")?)?,
            curve(tag(b"gTRC")?)?,
            curve(tag(b"bTRC")?)?,
        ];
        let one = ((STEPS - 1) << FINER) as f32;
        let mut sums = [[[0; 4]; 256]; 3];
        for ((sums, part), curve) in sums.iter_mut().zip(parts).zip(curves) {
            let adds = TO_SRGB.map(|row| row.iter().zip(part).map(|(a, b)| a * b).sum::<f32>());
            for (sums, light) in sums.iter_mut().zip(curve) {
                for (sum, add) in sums.iter_mut().zip(adds) {
                    // Three of the limit fit, whatever numbers a damaged profile has.
                    *sum = (add * light * one).clamp(-5e8, 5e8) as i32;
                }
            }
        }
        let colours = Self(sums);
        (!colours.shows_as_srgb()).then_some(colours)
    }

    /// Whether no colour moves by more than a step, as with the profile of sRGB itself.
    fn shows_as_srgb(&self) -> bool {
        let sides = || (0..=255).step_by(51).map(|side| side as u8);
        let colours =
            sides().flat_map(|r| sides().flat_map(move |g| sides().map(move |b| [r, g, b])));
        let greys = (0..=255).map(|side| [side; 3]);
        colours.chain(greys).all(|colour| {
            let shown = self.shown(&NAMES, colour);
            shown.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 1)
        })
    }

    fn shown(&self, names: &[u8; STEPS], [r, g, b]: [u8; 3]) -> [u8; 3] {
        let [reds, greens, blues] = &self.0;
        let adds = [
            reds[usize::from(r)],
            greens[usize::from(g)],
            blues[usize::from(b)],
        ];
        let light: [i32; 4] = std::array::from_fn(|i| {
            let sum = adds[0][i] + adds[1][i] + adds[2][i] + (1 << (FINER - 1));
            // Out of range is the closest that sRGB has.
            (sum >> FINER).clamp(0, STEPS as i32 - 1)
        });
        std::array::from_fn(|i| names[light[i] as usize])
    }

    /// The straight pixels `rgba` in sRGB.
    pub(super) fn show(&self, rgba: &mut [u8]) {
        // Finding out whether the table is there takes longer than a pixel.
        let names = &*NAMES;
        for [r, g, b, _] in rgba.as_chunks_mut::<4>().0 {
            [*r, *g, *b] = self.shown(names, [*r, *g, *b]);
        }
    }
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes(bytes.try_into().unwrap()))
}

/// An `s15Fixed16Number`.
fn fixed(bytes: &[u8], at: usize) -> Option<f32> {
    word(bytes, at).map(|bits| bits as i32 as f32 / 65536.)
}

/// The light of each of the 256 values of a channel, from a `curveType` or a
/// `parametricCurveType`.
fn curve(tag: &[u8]) -> Option<[f32; 256]> {
    let light: Box<dyn Fn(f32) -> f32> = match tag.get(..4)? {
        b"curv" => {
            let count = word(tag, 8)? as usize;
            let points = tag.get(12..)?.as_chunks::<2>().0.get(..count)?;
            let points = points
                .iter()
                .map(|&point| f32::from(u16::from_be_bytes(point)));
            match points.collect::<Vec<_>>()[..] {
                [] => Box::new(|x| x),
                [power] => Box::new(move |x| x.powf(power / 256.)),
                ref points => {
                    let points = points.to_vec();
                    Box::new(move |x| {
                        let at = x * (points.len() - 1) as f32;
                        let low = points[at as usize];
                        let high = points[(at as usize + 1).min(points.len() - 1)];
                        (low + (high - low) * at.fract()) / 65535.
                    })
                }
            }
        }
        b"para" => {
            let kind = tag.get(8..10)?;
            let count =
                *[1, 3, 4, 5, 7].get(usize::from(u16::from_be_bytes([kind[0], kind[1]])))?;
            let mut given = [0.; 7];
            for (i, given) in given.iter_mut().take(count).enumerate() {
                *given = fixed(tag, 12 + 4 * i)?;
            }
            let [g, a, b, c, d, e, f] = given;
            // The part of a power, from where it starts, and the line before it.
            let (a, b, c, from, e, f) = match count {
                1 => (1., 0., 0., 0., 0., 0.),
                3 => (a, b, 0., -b / a, 0., 0.),
                // Here `c` is what both parts add.
                4 => (a, b, 0., -b / a, c, c),
                _ => (a, b, c, d, e, f),
            };
            Box::new(move |x| match x >= from {
                true => (a * x + b).max(0.).powf(g) + e,
                false => c * x + f,
            })
        }
        _ => return None,
    };
    Some(std::array::from_fn(|i| {
        let light = light(i as f32 / 255.);
        // Of a damaged number, nothing.
        if light.is_finite() {
            light.clamp(0., 1.)
        } else {
            0.
        }
    }))
}
