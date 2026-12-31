//! Surfaces of a window. A frame is drawn into the surface's own buffer, so that showing it copies nothing.
use crate::{D3d11Device, LayerMemory, ffi, objects::Object};
use exact_gpu_device::*;
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;

impl D3d11Device {
    /// Makes a surface of `size` in `Rgba8Unorm`, which is the content of a visual of the system's compositor.
    /// What is behind it shows where its premultiplied pixels are `clear`.
    pub fn attach_surface(
        &mut self,
        surface: SurfaceId,
        size: Size,
        clear: bool,
    ) -> Result<IDXGISwapChain1, String> {
        let made = self.cx.swapchain([size.width, size.height], clear);
        let made = made.map_err(|e| ffi::failure("surface", &e))?;
        let content = made.content();
        self.surfaces.insert(surface.0, made);
        self.table.attach(surface);
        Ok(content)
    }

    /// The memory of the texture that every frame of a surface is drawn into and presents, for
    /// [`Self::draw_into`].
    pub fn surface_memory(&self, surface: SurfaceId) -> Result<LayerMemory, String> {
        let buffer = self.surface(surface)?.buffer();
        buffer
            .map(LayerMemory)
            .map_err(|e| ffi::failure("surface buffer", &e))
    }

    /// Gives a surface another size. Its texture was destroyed before, and nothing else has the memory.
    pub fn resize_surface(&mut self, surface: SurfaceId, size: Size) -> Result<(), String> {
        let resized = self.surface(surface)?.resize([size.width, size.height]);
        resized.map_err(|e| ffi::failure("surface size", &e))
    }

    /// Waits at most `ms` until a surface takes another frame, and says whether it does. To be called once
    /// before each frame is drawn.
    pub fn await_surface(&self, surface: SurfaceId, ms: u32) -> Result<bool, String> {
        Ok(self.surface(surface)?.takes(ms))
    }

    fn surface(&self, surface: SurfaceId) -> Result<&ffi::Swapchain, String> {
        let held = self.surfaces.get(&surface.0);
        held.ok_or_else(|| format!("surface {} is not attached", surface.0))
    }

    /// Shows what was drawn into a surface.
    pub(crate) fn present(&self, surface: SurfaceId, texture: u32) -> ffi::Result<()> {
        let surface = &self.surfaces[&surface.0];
        let Object::Texture(texture) = &self.objects[&(Kind::Texture as u32, texture)] else {
            unreachable!("validated texture")
        };
        surface.present(&texture.raw)
    }
}
