//! Pictures as the host has them.
use crate::display::srgb;
use exact_gpu_device::Size;
use exact_gpu_metal::LayerMemory;
use exact_uniform::{Bytes, Encoded as _, Picture, RasterKey, Source};
use objc2::rc::autoreleasepool;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::*;
use std::{
    ffi::c_void,
    ptr,
    sync::{Arc, Mutex},
};

/// How many rasters of a picture are kept, and from how many bytes on.
const RASTERS: usize = 2;
const LARGE: usize = 1 << 16;

/// A picture that is decoded when it is drawn, so that no more than its file is held.
pub struct Encoded {
    image: CFRetained<CGImage>,
    size: [u32; 2],
    /// What boxes showed of it, the last one last, in memory that the system takes when it is short.
    rasters: Mutex<Vec<(RasterKey, Arc<Kept>)>>,
}

/// What the GPU has drawn into memory, as a picture in sRGB.
pub fn image(memory: &LayerMemory, size: Size) -> Option<CFRetained<CGImage>> {
    let (width, height) = (size.width as usize, size.height as usize);
    let order = CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::PremultipliedFirst.0;
    let mut pixels = memory.pixels();
    // SAFETY: the context has rows of this length in `pixels`, which outlive it. The image has a copy.
    unsafe {
        let context = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&srgb()),
            order,
        );
        CGBitmapContextCreateImage(context.as_deref())
    }
}

/// What a box shows of a picture, in memory that the GPU reads and that the system may take while
/// nothing uses it.
struct Kept {
    memory: LayerMemory,
    opaque: bool,
    users: Mutex<u32>,
}

/// A use of that memory. The system may take it when the last one ends.
pub struct Lease(Arc<Kept>);

impl Kept {
    /// None when the system took it.
    fn lease(self: &Arc<Self>) -> Option<Lease> {
        let mut users = self.users.lock().unwrap();
        if *users == 0 && !self.memory.hold() {
            return None;
        }
        *users += 1;
        Some(Lease(self.clone()))
    }
}

impl Lease {
    /// What `key` takes of a picture, or why the system has no memory for it.
    pub fn new(key: &RasterKey, picture: &Picture) -> Result<Self, String> {
        let mut opaque = false;
        let write = |out: &mut [u8], pitch| opaque = key.resample_into(picture, out, pitch);
        let memory = LayerMemory::written(key.size, write)?;
        Ok(Self(Arc::new(Kept {
            memory,
            opaque,
            users: Mutex::new(1),
        })))
    }

    /// Whether every pixel is opaque.
    pub fn is_opaque(&self) -> bool {
        self.0.opaque
    }

    pub fn memory(&self) -> &LayerMemory {
        &self.0.memory
    }
}

impl Clone for Lease {
    fn clone(&self) -> Self {
        *self.0.users.lock().unwrap() += 1;
        Self(self.0.clone())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut users = self.0.users.lock().unwrap();
        *users -= 1;
        if *users == 0 {
            self.0.memory.let_go();
        }
    }
}

/// What a box shows of a picture, for a texture.
pub enum Raster {
    /// To be copied into it.
    Copied(Bytes),
    /// In the memory that it reads.
    Lent(Lease),
}

// SAFETY: an image does not change, and Core Graphics draws one on any thread. One thread at a time
// has the rasters.
unsafe impl Send for Encoded {}
unsafe impl Sync for Encoded {}

impl Encoded {
    /// None for an image without a pixel.
    pub fn new(image: CFRetained<CGImage>) -> Option<Self> {
        let size = [CGImage::width(Some(&image)), CGImage::height(Some(&image))];
        let size = size.map(|side| side as u32);
        (!size.contains(&0)).then(|| Self {
            image,
            size,
            rasters: Mutex::default(),
        })
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    /// A raster that is kept, unless the system took it.
    fn kept(&self, key: &RasterKey) -> Option<Lease> {
        let mut rasters = self.rasters.lock().unwrap();
        let at = rasters.iter().position(|(kept, _)| kept == key)?;
        let raster = rasters.remove(at);
        let lease = raster.1.lease()?;
        rasters.push(raster);
        Some(lease)
    }

    /// The pixels of an image that has them as a [`Picture`] does: opaque and in sRGB, four bytes for each.
    /// They are decoded in place, where a drawing would copy them. None for any other image.
    fn own(&self) -> Option<Picture> {
        let image = Some(&*self.image);
        // SAFETY: Core Graphics' own constant.
        let srgb = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
        let info = CGImage::bitmap_info(image).0;
        let like = CGImage::bits_per_component(image) == 8
            && CGImage::bits_per_pixel(image) == 32
            && info == CGImageAlphaInfo::NoneSkipLast.0
            && CGImage::color_space(image).as_ref() == Some(&srgb);
        if !like {
            return None;
        }
        let [width, height] = self.size.map(|side| side as usize);
        let mut pixels = Bytes::zeros(width * height * 4);
        let mut buffer = Buffer {
            data: pixels.as_mut_ptr().cast(),
            height,
            width,
            row: width * 4,
        };
        let format = Format {
            component: 8,
            pixel: 32,
            space: &*srgb,
            info,
            version: 0,
            decode: ptr::null(),
            intent: CGColorRenderingIntent::RenderingIntentDefault,
        };
        // SAFETY: `buffer` has the memory for the rows that it speaks of, and the format is complete.
        let error = autoreleasepool(|_| unsafe {
            vImageBuffer_InitWithCGImage(
                &mut buffer,
                &format,
                ptr::null(),
                &*self.image,
                NO_ALLOCATE,
            )
        });
        let size = self.size;
        let picture = Picture { size, pixels };
        // The fourth byte says nothing in this format, and can be anything.
        (error == 0 && picture.is_opaque()).then_some(picture)
    }

    fn decoded(&self, key: &RasterKey) -> Raster {
        let picture = self.decode();
        let Ok(lease) = Lease::new(key, &picture) else {
            return Raster::Copied(key.resample(&picture));
        };
        let mut rasters = self.rasters.lock().unwrap();
        if rasters.len() == RASTERS {
            rasters.remove(0);
        }
        rasters.push((*key, lease.0.clone()));
        Raster::Lent(lease)
    }
}

impl Source<Raster> for Encoded {
    fn make(&self, key: &RasterKey) -> Raster {
        autoreleasepool(|_| {
            if key.is_mask() || key.size.iter().product::<u32>() as usize * 4 < LARGE {
                return Raster::Copied(key.resample(&self.decode()));
            }
            match self.kept(key) {
                Some(lease) => Raster::Lent(lease),
                None => self.decoded(key),
            }
        })
    }

    fn copied(raster: &Raster) -> usize {
        match raster {
            Raster::Copied(bytes) => bytes.len(),
            Raster::Lent(_) => 0,
        }
    }
}

/// vImage's `vImage_Buffer`, `vImage_CGImageFormat` and `kvImageNoAllocate`
/// (<https://developer.apple.com/documentation/accelerate/vimagebuffer_initwithcgimage(_:_:_:_:_:)>).
#[repr(C)]
struct Buffer {
    data: *mut c_void,
    height: usize,
    width: usize,
    row: usize,
}

#[repr(C)]
struct Format {
    component: u32,
    pixel: u32,
    space: *const CGColorSpace,
    info: u32,
    version: u32,
    decode: *const f64,
    intent: CGColorRenderingIntent,
}

const NO_ALLOCATE: u32 = 512;

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageBuffer_InitWithCGImage(
        buffer: *mut Buffer,
        format: *const Format,
        background: *const f64,
        image: *const CGImage,
        flags: u32,
    ) -> isize;
}

impl exact_uniform::Encoded for Encoded {
    /// The picture in sRGB. One that cannot be read is clear.
    fn decode(&self) -> Picture {
        if let Some(picture) = self.own() {
            return picture;
        }
        let [width, height] = self.size.map(|side| side as usize);
        let mut pixels = Bytes::zeros(width * height * 4);
        // Stays there if nothing of the image can be read.
        let unread = [1, 2, 3, 4];
        pixels[..4].copy_from_slice(&unread);
        // Core Graphics keeps a converted copy of an opaque image that it draws among pixels with
        // alpha, and none when they have none. It then may leave anything in their fourth byte.
        let opaque = matches!(
            CGImage::alpha_info(Some(&self.image)),
            CGImageAlphaInfo::None
                | CGImageAlphaInfo::NoneSkipLast
                | CGImageAlphaInfo::NoneSkipFirst
        );
        let alpha = match opaque {
            true => CGImageAlphaInfo::NoneSkipLast,
            false => CGImageAlphaInfo::PremultipliedLast,
        };
        // SAFETY: the context has rows of this length in `pixels`, which outlive it.
        let context = unsafe {
            CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                width,
                height,
                8,
                width * 4,
                CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(),
                alpha.0,
            )
        };
        CGContext::set_blend_mode(context.as_deref(), CGBlendMode::Copy);
        let size = CGSize::new(width as f64, height as f64);
        let all = CGRect::new(CGPoint::ZERO, size);
        // The thread has no pool of its own, and the decoded image is in one until the pool ends.
        autoreleasepool(|_| {
            CGContext::draw_image(context.as_deref(), all, Some(&self.image));
            drop(context);
        });
        if pixels[..4] == unread {
            pixels[..4].fill(0);
        } else if opaque {
            let all = pixels.as_chunks_mut::<4>().0;
            all.iter_mut().for_each(|pixel| pixel[3] = 255);
            let size = self.size;
            return Picture { size, pixels };
        }
        Picture::from_premultiplied(self.size, pixels)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use exact_painted::{Clip, Drawing, Figure};
    use exact_uniform::{Item, Pictures, Scheme, Vectors, lower};

    /// What a box of 200 by 300 pixels shows of a picture of `size`.
    fn key(size: [u32; 2]) -> RasterKey {
        let picture = exact_painted::Picture {
            kind: 0,
            source: "photo".into(),
            fit: 0,
            tint: None,
            stand_in: None,
        };
        let drawing = Drawing {
            node: 1,
            rectangle: (0., 0., 200., 300.),
            paint: None,
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            roles: Default::default(),
            figure: Some(Box::new(Figure::Picture(picture))),
            drawn_by_role: None,
            unread: None,
            clip: Clip::Unclipped,
            within: None,
            faded: None,
        };
        let mut pictures = Pictures::default();
        pictures.insert("photo", size);
        let vectors = Vectors::default();
        let page = lower(&[drawing], &[], &pictures, &vectors, Scheme::Light, 1.).unwrap();
        match page.items[..] {
            [Item::Image(index)] => page.images[index as usize].key,
            _ => panic!("not one picture: {:?}", page.items),
        }
    }

    #[test]
    fn a_box_shows_the_same_when_the_system_took_what_was_made_for_it() {
        let size = [320, 480];
        let mut pixels: Vec<u8> = (0..size[0] * size[1])
            .flat_map(|at| [at as u8, (at / size[0]) as u8, 90, 255])
            .collect();
        // SAFETY: `pixels` has the rows that this says, and outlives the context.
        let image = unsafe {
            let context = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                size[0] as usize,
                size[1] as usize,
                8,
                size[0] as usize * 4,
                CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(),
                CGImageAlphaInfo::PremultipliedLast.0,
            );
            CGBitmapContextCreateImage(context.as_deref())
        };
        let picture = Encoded::new(image.unwrap()).unwrap();
        let key = key(size);
        let pixels = |raster: Raster| match raster {
            Raster::Lent(lease) => lease.memory().pixels(),
            Raster::Copied(_) => panic!("a large one is kept"),
        };
        assert!(picture.kept(&key).is_none());
        let made = picture.make(&key);
        let wanted = key.resample(&picture.decode()).to_vec();
        assert_eq!(pixels(made), wanted);
        assert_eq!(pixels(Raster::Lent(picture.kept(&key).unwrap())), wanted);

        // While a texture uses it, the system cannot take it.
        let memory = || picture.rasters.lock().unwrap()[0].1.memory.clone();
        let (one, two) = (picture.kept(&key).unwrap(), picture.kept(&key).unwrap());
        drop(one);
        assert_eq!(pixels(Raster::Lent(two)), wanted);
        memory().lose();
        assert!(picture.kept(&key).is_none());
        assert_eq!(pixels(picture.make(&key)), wanted);
        assert!(picture.kept(&key).is_some());
    }

    #[test]
    fn a_picture_that_cannot_be_read_is_clear() {
        // A file of 8 by 8 opaque pixels that ends where they begin.
        let file = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x08\0\0\0\x08\x08\x02\0\0\0Km)\xdc\0\0\0\0IDAT5\xaf\x06\x1e";
        let data = objc2_core_foundation::CFData::from_bytes(file);
        let provider = CGDataProvider::with_cf_data(Some(&data));
        // SAFETY: no array of values to decode with is given.
        let image = unsafe {
            CGImage::with_png_data_provider(
                provider.as_deref(),
                std::ptr::null(),
                false,
                CGColorRenderingIntent::RenderingIntentDefault,
            )
        };
        let picture = Encoded::new(image.unwrap()).unwrap().decode();
        assert_eq!(picture.pixels[..], [0; 8 * 8 * 4]);
    }

    #[test]
    fn an_opaque_picture_is_opaque_whatever_its_fourth_byte_is() {
        // Rows of 48 bytes, of which 32 are pixels. With other fourth bytes than 255 the image is drawn.
        for fourth in [None, Some(255)] {
            let mut bytes: Vec<u8> = (0..8 * 48).map(|at| at as u8).collect();
            let fill = |bytes: &mut [u8], with| {
                let pixels = bytes.as_chunks_mut::<4>().0;
                pixels.iter_mut().for_each(|pixel| pixel[3] = with);
            };
            if let Some(fourth) = fourth {
                fill(&mut bytes, fourth);
            }
            // SAFETY: `bytes` has 8 rows of 48 bytes and outlives the context.
            let image = unsafe {
                let context = CGBitmapContextCreate(
                    bytes.as_mut_ptr().cast(),
                    8,
                    8,
                    8,
                    48,
                    CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(),
                    CGImageAlphaInfo::NoneSkipLast.0,
                );
                CGBitmapContextCreateImage(context.as_deref())
            };
            let picture = Encoded::new(image.unwrap()).unwrap();
            assert_eq!(picture.own().is_some(), fourth.is_some());
            fill(&mut bytes, 255);
            let rows = bytes.chunks(48).flat_map(|row| &row[..32]);
            assert_eq!(
                picture.decode().pixels[..],
                *rows.copied().collect::<Vec<u8>>()
            );
        }
    }
}
