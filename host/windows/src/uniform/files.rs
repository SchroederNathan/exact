//! The files shared by the image worker and the uniform renderer (LLP 1271.003 D1).
use crate::picture::{Codec, FileBytes};
use exact_uniform as uniform;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

/// A picture's file, and its upright size. The renderer decodes it for each size that a box shows.
#[derive(Clone)]
pub(crate) struct File {
    size: [u32; 2],
    contents: Contents,
}

#[derive(Clone)]
enum Contents {
    Encoded(FileBytes, Codec),
    #[cfg(feature = "provider-images")]
    Rgba(Arc<uniform::Picture>),
}

impl File {
    pub fn new(bytes: FileBytes, size: (u32, u32), codec: &Codec) -> Self {
        Self {
            size: size.into(),
            contents: Contents::Encoded(bytes, codec.clone()),
        }
    }

    #[cfg(feature = "provider-images")]
    pub fn pixels(raster: exact_linux_api::Raster, natural: (u32, u32)) -> Self {
        let picture = uniform::Picture {
            size: [raster.width, raster.height],
            pixels: raster.rgba.into(),
        };
        Self {
            size: natural.into(),
            contents: Contents::Rgba(Arc::new(picture)),
        }
    }

    pub fn len(&self) -> usize {
        match &self.contents {
            Contents::Encoded(bytes, _) => (**bytes).as_ref().len(),
            #[cfg(feature = "provider-images")]
            Contents::Rgba(picture) => picture.pixels.len(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (&self.contents, &other.contents) {
            (Contents::Encoded(a, _), Contents::Encoded(b, _)) => Arc::ptr_eq(a, b),
            #[cfg(feature = "provider-images")]
            (Contents::Rgba(a), Contents::Rgba(b)) => Arc::ptr_eq(a, b),
            #[cfg(feature = "provider-images")]
            _ => false,
        }
    }

    fn register(&self, reader: &mut uniform::Reader<File>, source: &str) {
        #[cfg(feature = "provider-images")]
        if let Contents::Rgba(picture) = &self.contents {
            return reader.reduced_picture(source, self.size, picture.size, self.clone());
        }
        reader.picture(source, self.size, self.clone());
    }
}

impl uniform::Encoded for File {
    fn decode(&self) -> uniform::Picture {
        let (bytes, codec) = match &self.contents {
            Contents::Encoded(bytes, codec) => ((**bytes).as_ref(), codec),
            #[cfg(feature = "provider-images")]
            Contents::Rgba(picture) => return (**picture).clone(),
        };
        let read = if exact_linux_api::heif(bytes) {
            let decode = codec.0.lock().unwrap();
            decode(bytes, u16::MAX).map(|(raster, ..)| raster)
        } else {
            exact_linux_api::own_still(bytes, (u32::MAX, u32::MAX)).map(|still| still.raster)
        };
        let read = read.map_err(|why| eprintln!("Windows cannot show a picture: {why}"));
        let (size, pixels) = read.map_or(([1; 2], vec![0; 4]), |raster| {
            ([raster.width, raster.height], raster.rgba)
        });
        uniform::Picture {
            size,
            pixels: pixels.into(),
        }
    }

    #[cfg(feature = "provider-images")]
    fn raster(&self, key: &uniform::RasterKey) -> uniform::Bytes {
        match &self.contents {
            Contents::Rgba(picture) => key.resample(picture),
            Contents::Encoded(..) => key.resample(&self.decode()),
        }
    }
}

/// The files of the pictures that the page shows, by source.
#[derive(Clone, Default)]
pub(crate) struct Files(Arc<Mutex<Given>>);

#[derive(Default)]
struct Given {
    files: HashMap<String, File>,
    /// Those that the renderer has not heard of.
    new: HashSet<String>,
}

impl Files {
    pub fn give(&self, source: &str, file: &File) {
        let mut all = self.0.lock().unwrap();
        let known = all.files.insert(source.to_owned(), file.clone());
        if !known.is_some_and(|known| known.same(file)) {
            all.new.insert(source.to_owned());
        }
    }

    pub fn follow(
        &self,
        reader: &mut uniform::Reader<File>,
        named: &HashSet<&str>,
        fresh: bool,
    ) -> bool {
        let given = &mut *self.0.lock().unwrap();
        let new = &mut given.new;
        given.files.retain(|source, file| {
            if !named.contains(source.as_str()) {
                reader.forget(source);
                return false;
            }
            if fresh || new.contains(source) {
                file.register(reader, source);
            }
            true
        });
        !std::mem::take(new).is_empty()
    }
}

#[cfg(all(test, feature = "provider-images"))]
#[test]
fn saved_decoder_replaces_the_uniform_raster_on_growth() {
    use uniform::{Encoded, Known, RasterKey, Reader, Scheme};
    let mut reader = Reader::new(Default::default(), |_| None);
    let known = Known {
        layers: &[],
        moving: &[],
        links: &[],
        faded: &[],
        looks: &[],
        lines: &[],
        colours: Default::default(),
        posed: &[],
        raised: &[],
        forced: None,
        framed: &[],
        over: &[],
    };
    let mut scene = exact_scene::Snapshot::default();
    scene.header.revision = 1;
    let files = Files::default();
    let source = "app:/data/modules/photo/a";
    let named = HashSet::from([source]);
    let encoded = File::new(Arc::new(b"bad".to_vec()), (2, 1), &Codec::default());
    assert_eq!(encoded.len(), 3);
    assert_eq!(encoded.decode().size, [1, 1]);
    let mut old = None;
    for (width, height, color) in [(2, 1, [201, 30, 42, 128]), (4, 2, [10, 20, 220, 255])] {
        let rgba = color.repeat((width * height) as usize);
        let raster = exact_linux_api::Raster {
            width,
            height,
            rgba: rgba.clone(),
        };
        let file = File::pixels(raster, (100, 50));
        assert_eq!(file.size, [100, 50]);
        files.give(source, &file);
        assert!(files.follow(&mut reader, &named, false));
        files.give(source, &file);
        assert!(!files.follow(&mut reader, &named, false));
        let sheet = reader
            .read(&scene, None, &known, Scheme::Light, 1.)
            .unwrap();
        assert_eq!(sheet.gone, old.as_slice());
        let [(number, held)] = sheet.pictures.as_slice() else {
            panic!("expected one picture")
        };
        assert_ne!(old, Some(*number));
        old = Some(*number);
        let picture = held.decode();
        assert_eq!(picture.size, [width, height]);
        assert_eq!(&*picture.pixels, rgba);
        let key = RasterKey::whole(*number, picture.size);
        let pixels = held.raster(&key);
        let expected = if width == 2 {
            [101, 15, 21, 128]
        } else {
            color
        };
        assert_eq!(&*pixels, expected.repeat((width * height) as usize));
    }
}
