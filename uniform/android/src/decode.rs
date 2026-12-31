//! Android's decoder, which writes a picture into a bitmap that is there already. Java's makes a new one
//! for each, and the system clears that memory first and takes it back at once after it.
use crate::bitmap::Bitmap;
use jni::{Env, objects::JObject};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    os::fd::{AsRawFd, OwnedFd},
    ptr::null_mut,
    sync::OnceLock,
};

type Decoder = *mut c_void;

/// What `android/imagedecoder.h` declares, from Android 11 on.
struct Api {
    from_buffer: unsafe extern "C" fn(*const c_void, usize, *mut Decoder) -> c_int,
    from_file: unsafe extern "C" fn(c_int, *mut Decoder) -> c_int,
    delete: unsafe extern "C" fn(Decoder),
    header: unsafe extern "C" fn(Decoder) -> *const c_void,
    width: unsafe extern "C" fn(*const c_void) -> i32,
    height: unsafe extern "C" fn(*const c_void) -> i32,
    mime: unsafe extern "C" fn(*const c_void) -> *const c_char,
    format: unsafe extern "C" fn(*const c_void) -> i32,
    alpha: unsafe extern "C" fn(*const c_void) -> c_int,
    sampled: unsafe extern "C" fn(Decoder, c_int, *mut i32, *mut i32) -> c_int,
    size: unsafe extern "C" fn(Decoder, i32, i32) -> c_int,
    colours: unsafe extern "C" fn(Decoder, i32) -> c_int,
    decode: unsafe extern "C" fn(Decoder, *mut c_void, usize, usize) -> c_int,
}

unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `RTLD_LAZY`.
const LAZY: c_int = 1;
/// `ADATASPACE_SRGB`, which the renderer takes pixels for.
const SRGB: i32 = 142_671_872;

/// None before Android 11.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(find_api).as_ref()
}

fn find_api() -> Option<Api> {
    // SAFETY: The name ends with a zero.
    let library = unsafe { dlopen(c"libjnigraphics.so".as_ptr(), LAZY) };
    if library.is_null() {
        return None;
    }
    macro_rules! find {
        ($name:literal) => {{
            // SAFETY: The library is open, and stays so.
            let found = unsafe { dlsym(library, $name.as_ptr()) };
            if found.is_null() {
                return None;
            }
            // SAFETY: The header declares it so.
            unsafe { std::mem::transmute(found) }
        }};
    }
    Some(Api {
        from_buffer: find!(c"AImageDecoder_createFromBuffer"),
        from_file: find!(c"AImageDecoder_createFromFd"),
        delete: find!(c"AImageDecoder_delete"),
        header: find!(c"AImageDecoder_getHeaderInfo"),
        width: find!(c"AImageDecoderHeaderInfo_getWidth"),
        height: find!(c"AImageDecoderHeaderInfo_getHeight"),
        mime: find!(c"AImageDecoderHeaderInfo_getMimeType"),
        format: find!(c"AImageDecoderHeaderInfo_getAndroidBitmapFormat"),
        alpha: find!(c"AImageDecoderHeaderInfo_getAlphaFlags"),
        sampled: find!(c"AImageDecoder_computeSampledSize"),
        size: find!(c"AImageDecoder_setTargetSize"),
        colours: find!(c"AImageDecoder_setDataSpace"),
        decode: find!(c"AImageDecoder_decodeImage"),
    })
}

/// A file whose header was read.
pub struct Opened {
    decoder: Decoder,
    /// What the decoder reads, one of the two. It is dropped after the decoder.
    _bytes: Vec<u8>,
    _file: Option<OwnedFd>,
}

impl Opened {
    /// The picture is `bytes`, or what `file` has from where it stands. With it are its width and height,
    /// whether it is a JPEG (1) or a WebP (2), and whether each pixel is opaque. None if only Java's decoder can
    /// read it.
    pub fn new(bytes: Vec<u8>, file: Option<OwnedFd>) -> Option<(Box<Self>, [i32; 4])> {
        let api = api()?;
        let mut decoder = null_mut();
        // SAFETY: The bytes or the file are here as long as the decoder.
        let read = unsafe {
            match &file {
                Some(file) => (api.from_file)(file.as_raw_fd(), &mut decoder),
                None => (api.from_buffer)(bytes.as_ptr().cast(), bytes.len(), &mut decoder),
            }
        };
        if read != 0 {
            return None;
        }
        let opened = Box::new(Self {
            decoder,
            _bytes: bytes,
            _file: file,
        });
        // SAFETY: The header is the decoder's, which is here.
        unsafe {
            let header = (api.header)(decoder);
            // `ANDROID_BITMAP_FORMAT_RGBA_8888`.
            if (api.format)(header) != 1 {
                return None;
            }
            let kind = match CStr::from_ptr((api.mime)(header)).to_bytes() {
                b"image/jpeg" => 1,
                b"image/webp" => 2,
                _ => 0,
            };
            let opaque = i32::from((api.alpha)(header) == 1);
            let info = [(api.width)(header), (api.height)(header), kind, opaque];
            Some((opened, info))
        }
    }

    /// The size with only each `sample`-th row and column.
    pub fn sampled(&self, sample: c_int) -> [i32; 2] {
        let mut size = [0; 2];
        let [width, height] = &mut size;
        // SAFETY: The decoder is here.
        unsafe { (api().unwrap().sampled)(self.decoder, sample, width, height) };
        size
    }

    /// Writes all of it into a bitmap, and says whether it could.
    pub fn decode(&self, env: &mut Env, bitmap: &JObject) -> bool {
        let api = api().unwrap();
        Bitmap::write(env, bitmap, |[width, height], pixels, stride| {
            // SAFETY: The decoder is here, and the pixels are so many.
            unsafe {
                (api.size)(self.decoder, width as i32, height as i32) == 0
                    && (api.colours)(self.decoder, SRGB) == 0
                    && (api.decode)(
                        self.decoder,
                        pixels.as_mut_ptr().cast(),
                        stride,
                        pixels.len(),
                    ) == 0
            }
        })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: Nothing else has it.
        unsafe { (api().unwrap().delete)(self.decoder) };
    }
}
