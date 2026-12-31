//! Memory that a layer of the window system shows and the GPU draws into (LLP 1187 D4.2), or that the
//! CPU writes and the GPU reads.
use super::{encode::describe, *};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::CGColorSpace;
use objc2_io_surface::{
    IOSurfacePurgeabilityState as Purgeable, IOSurfaceRef, kIOSurfaceBytesPerElement,
    kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::CALayer;

/// A picture with 8 bits a channel. The host keeps it while a layer or a texture uses it, and lets
/// the GPU draw into it again only when [`LayerMemory::is_in_use`] says that the window system has
/// finished with it.
#[derive(Clone)]
pub struct LayerMemory(CFRetained<IOSurfaceRef>, Holds);

/// What a texture in this memory is.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// Pixels that the GPU draws, blue first.
    Drawn,
    /// Pixels that the CPU has written, red first.
    Written,
}

// SAFETY: An IOSurface may be used on any thread. Its owner orders what is written and read.
unsafe impl Send for LayerMemory {}
unsafe impl Sync for LayerMemory {}

impl LayerMemory {
    pub fn new(pixels: [u32; 2]) -> Result<Self, String> {
        Self::of(pixels, Holds::Drawn)
    }

    /// Memory for a picture of 8-bit red, green, blue and alpha that a texture only reads. `write`
    /// gets its rows and how many bytes each has, and writes them all.
    pub fn written(pixels: [u32; 2], write: impl FnOnce(&mut [u8], usize)) -> Result<Self, String> {
        use objc2_io_surface::IOSurfaceLockOptions as Lock;
        let memory = Self::of(pixels, Holds::Written)?;
        let (surface, mut seed) = (&memory.0, 0);
        let row = surface.bytes_per_row();
        // SAFETY: The memory is this function's own, and mapped and as long as it says while it is
        // locked.
        unsafe {
            if surface.lock(Lock::empty(), &mut seed) != 0 {
                return Err("no access to a picture's memory; fix: try again".into());
            }
            let start = surface.base_address().cast::<u8>().as_ptr();
            write(
                std::slice::from_raw_parts_mut(start, row * pixels[1] as usize),
                row,
            );
            surface.unlock(Lock::empty(), &mut seed);
        }
        Ok(memory)
    }

    pub(crate) fn surface(&self) -> &IOSurfaceRef {
        &self.0
    }

    pub(crate) fn is_written(&self) -> bool {
        self.1 == Holds::Written
    }

    fn of(pixels: [u32; 2], holds: Holds) -> Result<Self, String> {
        let format = match holds {
            Holds::Drawn => *b"BGRA",
            Holds::Written => *b"RGBA",
        };
        let numbers = [pixels[0], pixels[1], 4, u32::from_be_bytes(format)]
            .map(|number| CFNumber::new_i64(number.into()));
        let values: [&CFType; 4] = std::array::from_fn(|i| numbers[i].as_ref());
        // SAFETY: These are IOSurface's public keys, which live as long as the process.
        let keys: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let wanted = CFDictionary::from_slices(&keys, &values);
        // SAFETY: Each key has a value of the type that the SDK documents for it.
        let surface = unsafe { IOSurfaceRef::new(wanted.as_ref()) }
            .ok_or("no memory for a layer's picture; fix: reduce its size")?;
        Ok(Self(surface, holds))
    }

    /// Says which colours its pixels are in, to a layer that it is shown in afterwards. Without this
    /// they are in those of the layer's window.
    pub fn label(&self, space: &CGColorSpace) -> Result<(), String> {
        let space = space
            .property_list()
            .ok_or("no description of a color space; fix: use one of a display or a named one")?;
        // SAFETY: The value is a colour space's property list, as the key wants.
        unsafe { self.0.set_value(kIOSurfaceColorSpace, &space) };
        Ok(())
    }

    /// Whether the window system, or a layer of this process, still reads it.
    pub fn is_in_use(&self) -> bool {
        self.0.is_in_use()
    }

    /// Lets the system take the memory when it is short of it, and counts it no longer as the
    /// process's own. Until [`Self::hold`] nothing may draw into it or read it. False if the
    /// system refuses.
    pub fn let_go(&self) -> bool {
        self.set(Purgeable::PurgeableVolatile).is_some()
    }

    /// Keeps the memory from now on. Whether it has the pixels that it had at [`Self::let_go`].
    pub fn hold(&self) -> bool {
        self.set(Purgeable::PurgeableNonVolatile) == Some(Purgeable::PurgeableVolatile)
    }

    /// Takes the memory that was let go, as the system does when it is short of it.
    #[doc(hidden)]
    pub fn lose(&self) -> bool {
        self.set(Purgeable::PurgeableEmpty).is_some()
    }

    /// The rows of its picture, once the CPU or the GPU has written it.
    pub fn pixels(&self) -> Vec<u8> {
        use objc2_io_surface::IOSurfaceLockOptions as Lock;
        let (surface, mut seed) = (&self.0, 0);
        let (row, width) = (surface.bytes_per_row(), surface.width() * 4);
        // SAFETY: The memory is mapped and as long as it says while it is locked, and nothing writes.
        unsafe {
            assert_eq!(surface.lock(Lock::ReadOnly, &mut seed), 0);
            let start = surface.base_address().cast::<u8>().as_ptr();
            let all = std::slice::from_raw_parts(start, row * surface.height());
            let rows = all
                .chunks(row)
                .flat_map(|line| &line[..width])
                .copied()
                .collect();
            surface.unlock(Lock::ReadOnly, &mut seed);
            rows
        }
    }

    /// The state before, or none if the system refuses.
    fn set(&self, state: Purgeable) -> Option<Purgeable> {
        let mut before = 0;
        // SAFETY: `before` is a number of its own.
        let answer = unsafe { self.0.set_purgeable(state.bits(), &mut before) };
        (answer == 0).then_some(Purgeable::from_bits_retain(before))
    }

    /// Makes `layer` show it. The caller waits until the GPU has drawn it.
    pub fn show_in(&self, layer: &CALayer) {
        // SAFETY: The SDK documents an IOSurface as a layer's contents on macOS, iOS and tvOS.
        unsafe { layer.setContents(Some(self.0.as_ref())) };
    }

    pub(crate) fn texture(
        &self,
        device: &ProtocolObject<dyn MTLDevice>,
        d: &TextureDesc,
        levels: u32,
    ) -> Option<Obj<dyn MTLTexture>> {
        let size = [d.size.width, d.size.height].map(|side| side as usize);
        let format = match self.1 {
            Holds::Drawn => Format::Bgra8Unorm,
            Holds::Written => Format::Rgba8Unorm,
        };
        if d.format != format
            || d.samples != SampleCount::One
            || d.layers != 0
            || levels != 1
            || size != [self.0.width(), self.0.height()]
        {
            return None;
        }
        let t = describe(d, 1)?;
        // Only a Mac has managed memory. The iOS simulator reports no unified one either.
        let managed = cfg!(target_os = "macos") && !device.hasUnifiedMemory();
        t.setStorageMode(match managed {
            true => MTLStorageMode::Managed,
            false => MTLStorageMode::Shared,
        });
        device.newTextureWithDescriptor_iosurface_plane(&t, &self.0, 0)
    }
}
