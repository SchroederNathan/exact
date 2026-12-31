//! A page's pictures, which the renderer asks for in each size that a box shows them in.
use super::super::{raster, vector::Graphic};
use super::{api, uniform, Arc, ImageNodeRow};
use gtk4::cairo::{Context, Format, ImageSurface};
use uniform::Picture;

/// No side of a drawing is made larger than this.
const WIDEST: f32 = 4096.;

/// What an image names: its picture, and what shows until that is there.
pub(super) fn sources<'a>(
    scene: &'a exact_scene::Snapshot,
    row: &'a ImageNodeRow,
) -> impl Iterator<Item = &'a str> {
    let sources = [&*row.source, raster::stand_in(scene, row)];
    sources.into_iter().filter(|_| row.kind != 2)
}

/// A picture's file.
#[derive(Clone)]
pub(in super::super) enum File {
    Still(Arc<Vec<u8>>),
    /// An SVG file, for a dark page or a light one.
    Drawing(Graphic, bool),
}

impl File {
    pub fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Still(own), Self::Still(other)) => Arc::ptr_eq(own, other),
            (Self::Drawing(own, dark), Self::Drawing(other, night)) => {
                own == other && dark == night
            }
            _ => false,
        }
    }

    /// The picture in this size. `None` leaves it to the file.
    fn picture(&self, size: Option<[f32; 2]>) -> Result<Picture, String> {
        let (graphic, dark) = match self {
            Self::Still(file) => {
                let still = api::own_still(file, (u32::MAX, u32::MAX))?;
                return Ok(Picture {
                    size: [still.raster.width, still.raster.height],
                    pixels: still.raster.rgba.into(),
                });
            }
            Self::Drawing(graphic, dark) => (graphic, *dark),
        };
        let size = size
            .unwrap_or([256.; 2])
            .map(|side| side.clamp(1., WIDEST).ceil());
        let [width, height] = size.map(|side| side as i32);
        let surface = ImageSurface::create(Format::ARgb32, width, height);
        let mut surface = surface.map_err(|why| why.to_string())?;
        let context = Context::new(&surface).map_err(|why| why.to_string())?;
        let [across, down] = size.map(f64::from);
        // As in a browser, `currentColor` is black in a file.
        let drawn = graphic.draw(&context, across, down, dark, raster::rgba(0xff));
        drawn.map_err(|why| why.to_string())?;
        drop(context);
        let bytes = surface.data().map_err(|why| why.to_string())?;
        let pixels = bytes.as_chunks::<4>().0.iter().flat_map(|pixel| {
            let [alpha, red, green, blue] = u32::from_ne_bytes(*pixel).to_be_bytes();
            let whole = |part: u8| (u32::from(part) * 255 / u32::from(alpha).max(1)) as u8;
            [whole(red), whole(green), whole(blue), alpha]
        });
        Ok(Picture {
            size: size.map(|side| side as u32),
            pixels: pixels.collect::<Vec<_>>().into(),
        })
    }

    fn shown(&self, size: Option<[f32; 2]>) -> Picture {
        self.picture(size).unwrap_or_else(|why| {
            eprintln!("Linux cannot show a picture: {why}");
            Picture {
                size: [1; 2],
                pixels: vec![0; 4].into(),
            }
        })
    }
}

impl uniform::Encoded for File {
    fn decode(&self) -> Picture {
        self.shown(None)
    }

    fn raster(&self, key: &uniform::RasterKey) -> uniform::Bytes {
        key.resample(&self.shown(Some(key.picture_size())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniform::{Encoded, RasterKey};

    #[test]
    fn a_drawing_has_sharp_edges_in_every_size() {
        let half = exact_vector::lower::template("0 0 2 1", "M0 0h1v1h-1z", false);
        let file = File::Drawing(Graphic::illustration(half.unwrap()), false);
        for size in [[40, 20], [600, 300]] {
            let shown = file.raster(&RasterKey::whole(1, size));
            let at = |x: u32| shown[(10 * size[0] + x) as usize * 4 + 3];
            let middle = size[0] / 2;
            assert_eq!([at(0), at(middle - 1), at(middle)], [255, 255, 0]);
        }
    }
}
