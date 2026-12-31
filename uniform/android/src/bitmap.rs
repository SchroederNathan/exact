//! The host's bitmaps, which it keeps and the renderer reads.
use exact_uniform::Bytes;
use jni::objects::JObject;
use jni::sys::{JNIEnv as RawEnv, jobject};
use jni::{Env, JavaVM, refs::Global};
use std::{
    ffi::{c_int, c_void},
    ops::Deref,
    ptr, slice,
    sync::Arc,
};

/// `AndroidBitmapInfo`.
#[repr(C)]
#[derive(Default)]
struct Info {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

/// `ANDROID_BITMAP_FORMAT_RGBA_8888`.
const RGBA: i32 = 1;

#[link(name = "jnigraphics")]
unsafe extern "C" {
    fn AndroidBitmap_getInfo(env: *mut RawEnv, bitmap: jobject, info: *mut Info) -> c_int;
    fn AndroidBitmap_lockPixels(env: *mut RawEnv, bitmap: jobject, at: *mut *mut c_void) -> c_int;
    fn AndroidBitmap_unlockPixels(env: *mut RawEnv, bitmap: jobject) -> c_int;
}

/// A bitmap that does not change, of red, green, blue and alpha, its colours multiplied by its alpha.
pub struct Bitmap {
    pub size: [u32; 2],
    opaque: bool,
    held: Arc<Global<JObject<'static>>>,
}

/// The pixels of a bitmap where the host has them.
struct Locked {
    held: Arc<Global<JObject<'static>>>,
    at: *const u8,
    count: usize,
}

// SAFETY: The pixels do not change while they are locked, and any thread may unlock them.
unsafe impl Send for Locked {}
// SAFETY: As above.
unsafe impl Sync for Locked {}

impl Deref for Locked {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: They are locked.
        unsafe { slice::from_raw_parts(self.at, self.count) }
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        let unlock = |env: &mut Env| -> jni::errors::Result<()> {
            // SAFETY: As it was locked, and nothing reads them any longer.
            unsafe { AndroidBitmap_unlockPixels(env.get_raw(), self.held.as_obj().as_raw()) };
            Ok(())
        };
        let _ = JavaVM::singleton().and_then(|vm| vm.attach_current_thread(unlock));
    }
}

impl Bitmap {
    /// None if it is not one with such pixels.
    pub fn of(env: &Env, bitmap: &JObject) -> jni::errors::Result<Option<Self>> {
        let info = info(env, bitmap).filter(|info| info.width != 0 && info.height != 0);
        let Some(info) = info else {
            return Ok(None);
        };
        Ok(Some(Self {
            size: [info.width, info.height],
            // `ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE` of the two bits for alpha.
            opaque: info.flags & 3 == 1,
            held: Arc::new(env.new_global_ref(bitmap)?),
        }))
    }

    /// Whether something reads the host's own pixels.
    pub fn is_read(&self) -> bool {
        Arc::strong_count(&self.held) > 1
    }

    /// The host's own pixels, if all are opaque and its rows have nothing between them. While something has them,
    /// [`Self::is_read`] says so.
    pub fn lend(&self) -> Option<Bytes> {
        if !self.opaque {
            return None;
        }
        let count = self.size[0] as usize * self.size[1] as usize * 4;
        let lock = |env: &mut Env| -> jni::errors::Result<_> {
            let (bitmap, mut at) = (self.held.as_obj(), ptr::null_mut());
            let row = self.size[0] * 4;
            if info(env, bitmap)
                .is_none_or(|info| info.stride != row || info.height != self.size[1])
            {
                return Ok(None);
            }
            // SAFETY: The environment is this thread's, and `held` is a bitmap.
            if unsafe { AndroidBitmap_lockPixels(env.get_raw(), bitmap.as_raw(), &mut at) } != 0 {
                return Ok(None);
            }
            Ok(Some(Locked {
                held: self.held.clone(),
                at: at.cast(),
                count,
            }))
        };
        let locked = JavaVM::singleton().and_then(|vm| vm.attach_current_thread(lock));
        Some(Bytes::lent(locked.ok().flatten()?))
    }

    /// Has `write` fill the pixels of a bitmap, of which it gets the size, all bytes and those of a row.
    pub fn write(
        env: &mut Env,
        bitmap: &JObject,
        write: impl FnOnce([u32; 2], &mut [u8], usize) -> bool,
    ) -> bool {
        let Some(info) = info(env, bitmap) else {
            return false;
        };
        let mut at = ptr::null_mut();
        // SAFETY: The environment is this thread's, and it is a bitmap.
        if unsafe { AndroidBitmap_lockPixels(env.get_raw(), bitmap.as_raw(), &mut at) } != 0 {
            return false;
        }
        let stride = info.stride as usize;
        // SAFETY: The locked pixels are rows that start `stride` bytes apart, and nothing else reads them.
        let pixels = unsafe { slice::from_raw_parts_mut(at.cast(), stride * info.height as usize) };
        let written = write([info.width, info.height], pixels, stride);
        // SAFETY: As it was locked.
        unsafe { AndroidBitmap_unlockPixels(env.get_raw(), bitmap.as_raw()) };
        written
    }

    /// A copy of its pixels, on any thread. Clear if the host has recycled it.
    pub fn pixels(&self) -> Vec<u8> {
        let row = self.size[0] as usize * 4;
        let all = row * self.size[1] as usize;
        let read = |env: &mut Env| -> jni::errors::Result<_> {
            let (bitmap, mut at) = (self.held.as_obj(), ptr::null_mut());
            let Some(info) = info(env, bitmap) else {
                return Ok(None);
            };
            // SAFETY: The environment is this thread's, and `held` is a bitmap.
            if unsafe { AndroidBitmap_lockPixels(env.get_raw(), bitmap.as_raw(), &mut at) } != 0 {
                return Ok(None);
            }
            // SAFETY: The locked pixels are rows that start `stride` bytes apart.
            let rows = unsafe {
                let stride = info.stride as usize;
                slice::from_raw_parts(at.cast::<u8>(), stride * info.height as usize).chunks(stride)
            };
            let mut pixels = Vec::with_capacity(all);
            rows.for_each(|it| pixels.extend_from_slice(&it[..row]));
            // SAFETY: As it was locked, and the rows are no longer read.
            unsafe { AndroidBitmap_unlockPixels(env.get_raw(), bitmap.as_raw()) };
            Ok(Some(pixels))
        };
        let pixels = JavaVM::singleton().and_then(|vm| vm.attach_current_thread(read));
        pixels.ok().flatten().unwrap_or_else(|| vec![0; all])
    }
}

fn info(env: &Env, bitmap: &JObject) -> Option<Info> {
    let mut info = Info::default();
    // SAFETY: The environment is this thread's, and it writes the information of a bitmap.
    let read = unsafe { AndroidBitmap_getInfo(env.get_raw(), bitmap.as_raw(), &mut info) };
    (read == 0 && info.format == RGBA).then_some(info)
}
