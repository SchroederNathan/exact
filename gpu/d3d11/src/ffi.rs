//! Direct3D 11 calls. The device and its immediate context belong to the thread that opened them. A safety
//! comment names what a block relies on: interface pointers are the `windows` crate's reference-counted
//! wrappers, so an object lives while a Rust value holds it, and the runtime keeps what the GPU still reads
//! (<https://learn.microsoft.com/windows/win32/direct3d11/overviews-direct3d-11-devices-intro>).
#![allow(unsafe_code)]

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HMODULE, RECT, WAIT_OBJECT_0},
        Graphics::{
            Direct3D::{Fxc::*, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::Threading::{CreateEventW, WaitForSingleObject},
    },
    core::{Interface, PCSTR, PCWSTR},
};

pub(crate) use windows::core::Error;
pub(crate) type Result<T> = windows::core::Result<T>;

/// How many buffers a surface has, and how many frames of it may wait to be shown.
const BUFFERS: u32 = 2;
const LATENCY: u32 = 1;
const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

pub(crate) fn failure(what: &str, error: &Error) -> String {
    format!("Direct3D 11 {what}: {error}")
}

pub(crate) fn removed(error: &Error) -> bool {
    [
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DEVICE_HUNG,
    ]
    .contains(&error.code())
}

/// What a creating call wrote, which is there when it succeeded.
fn made<T>(result: Result<()>, out: Option<T>) -> Result<T> {
    result.and_then(|()| out.ok_or_else(|| Error::from(windows::Win32::Foundation::E_POINTER)))
}

pub(crate) struct Context {
    pub device: ID3D11Device,
    context: ID3D11DeviceContext,
    dxgi: IDXGIDevice2,
    event: HANDLE,
    pub name: String,
    pub vendor: u32,
    pub device_id: u32,
    /// The driver runs on the processor, for want of one for the GPU.
    pub software: bool,
}

/// The vertex or pixel stage of a pipeline and how it is fed and blended.
pub(crate) struct Pipeline {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    inputs: Option<ID3D11InputLayout>,
    blend: ID3D11BlendState,
    raster: ID3D11RasterizerState,
    topology: D3D_PRIMITIVE_TOPOLOGY,
}

impl Context {
    /// The GPU that the display is on, or the processor when that has no driver of feature level 11.0.
    pub fn open(debug: bool) -> std::result::Result<Self, String> {
        let flags = match debug {
            true => D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_DEBUG,
            false => D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        } | D3D11_CREATE_DEVICE_SINGLETHREADED;
        let open = |driver| {
            let (mut device, mut context) = (None, None);
            // SAFETY: Every out pointer is to a local that outlives the call.
            let opened = unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    flags,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            Ok::<_, Error>((made(opened.clone(), device)?, made(opened, context)?))
        };
        let (opened, software) = match open(D3D_DRIVER_TYPE_HARDWARE) {
            Ok(opened) => (Ok(opened), false),
            Err(_) => (open(D3D_DRIVER_TYPE_WARP), true),
        };
        let (device, context) = opened.map_err(|e| failure("device", &e))?;
        let rest = || {
            let dxgi: IDXGIDevice2 = device.cast()?;
            // SAFETY: Queries of the live device, and an unnamed event of this process.
            let (desc, event) = unsafe {
                let event = CreateEventW(None, false, false, PCWSTR::null())?;
                (dxgi.GetAdapter()?.GetDesc()?, event)
            };
            Ok((dxgi, desc, event))
        };
        let (dxgi, desc, event) = rest().map_err(|e| failure("adapter", &e))?;
        let name = String::from_utf16_lossy(&desc.Description);
        Ok(Self {
            device,
            context,
            dxgi,
            event,
            name: name.trim_end_matches('\0').into(),
            vendor: desc.VendorId,
            device_id: desc.DeviceId,
            software,
        })
    }

    /// Why the device is gone, if it is.
    pub fn removed_reason(&self) -> Option<Error> {
        // SAFETY: A query of the live device.
        unsafe { self.device.GetDeviceRemovedReason() }.err()
    }

    /// A buffer that `write` fills in part, or, for constants, that `constants` fills whole.
    pub fn buffer(&self, size: u32, constants: bool) -> Result<ID3D11Buffer> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size,
            Usage: match constants {
                true => D3D11_USAGE_DYNAMIC,
                false => D3D11_USAGE_DEFAULT,
            },
            BindFlags: match constants {
                true => D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                false => D3D11_BIND_VERTEX_BUFFER.0 as u32,
            },
            CPUAccessFlags: match constants {
                true => D3D11_CPU_ACCESS_WRITE.0 as u32,
                false => 0,
            },
            ..Default::default()
        };
        let mut out = None;
        // SAFETY: The description is complete and the out pointer is to a local.
        made(
            unsafe { self.device.CreateBuffer(&desc, None, Some(&mut out)) },
            out,
        )
    }

    pub fn texture(&self, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
        let mut out = None;
        // SAFETY: The description is complete and the out pointer is to a local.
        made(
            unsafe { self.device.CreateTexture2D(desc, None, Some(&mut out)) },
            out,
        )
    }

    pub fn target(&self, texture: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
        let mut out = None;
        // SAFETY: The texture is live and may be drawn into, and the out pointer is to a local.
        made(
            unsafe {
                self.device
                    .CreateRenderTargetView(texture, None, Some(&mut out))
            },
            out,
        )
    }

    pub fn shown(&self, texture: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
        let mut out = None;
        // SAFETY: The texture is live and may be read, and the out pointer is to a local.
        made(
            unsafe {
                self.device
                    .CreateShaderResourceView(texture, None, Some(&mut out))
            },
            out,
        )
    }

    pub fn sampler(&self, desc: &D3D11_SAMPLER_DESC) -> Result<ID3D11SamplerState> {
        let mut out = None;
        // SAFETY: The description is complete and the out pointer is to a local.
        made(
            unsafe { self.device.CreateSamplerState(desc, Some(&mut out)) },
            out,
        )
    }

    /// `inputs` are the slot, stride step, format, offset and location of each vertex attribute. The
    /// translator names the attribute of location `n` `LOCn`.
    pub fn pipeline(
        &self,
        [vertex, pixel]: [&[u8]; 2],
        inputs: &[(u32, bool, DXGI_FORMAT, u32, u32)],
        blend: &D3D11_BLEND_DESC,
        raster: &D3D11_RASTERIZER_DESC,
        topology: D3D_PRIMITIVE_TOPOLOGY,
    ) -> Result<Pipeline> {
        let elements = inputs
            .iter()
            .map(
                |&(slot, instance, format, offset, location)| D3D11_INPUT_ELEMENT_DESC {
                    SemanticName: PCSTR(c"LOC".as_ptr().cast()),
                    SemanticIndex: location,
                    Format: format,
                    InputSlot: slot,
                    AlignedByteOffset: offset,
                    InputSlotClass: match instance {
                        true => D3D11_INPUT_PER_INSTANCE_DATA,
                        false => D3D11_INPUT_PER_VERTEX_DATA,
                    },
                    InstanceDataStepRate: instance.into(),
                },
            );
        let elements: Vec<_> = elements.collect();
        let (mut vs, mut ps, mut layout, mut blending, mut rastering) =
            (None, None, None, None, None);
        // SAFETY: The bytecode was checked when it was registered, the semantic names are static, and each
        // out pointer is to a local.
        unsafe {
            let device = &self.device;
            device.CreateVertexShader(vertex, None, Some(&mut vs))?;
            device.CreatePixelShader(pixel, None, Some(&mut ps))?;
            if !elements.is_empty() {
                device.CreateInputLayout(&elements, vertex, Some(&mut layout))?;
            }
            device.CreateBlendState(blend, Some(&mut blending))?;
            device.CreateRasterizerState(raster, Some(&mut rastering))?;
        }
        Ok(Pipeline {
            vertex: made(Ok(()), vs)?,
            pixel: made(Ok(()), ps)?,
            inputs: layout,
            blend: made(Ok(()), blending)?,
            raster: made(Ok(()), rastering)?,
            topology,
        })
    }

    /// Replaces the start of a constant buffer that `constants` made; what follows it is undefined.
    pub fn constants(&self, buffer: &ID3D11Buffer, bytes: &[u8]) -> Result<()> {
        let mut at = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: The caller's bytes fit the buffer, which is written only here, and the memory that the map
        // gives is written before it is unmapped.
        unsafe {
            self.context
                .Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut at))?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.pData.cast(), bytes.len());
            self.context.Unmap(buffer, 0);
        }
        Ok(())
    }

    /// Writes a part of a buffer or a texture, whose rows are `row` bytes apart in `bytes`. The caller has
    /// checked that `bytes` holds the part and that the resource does.
    pub fn write<'a>(
        &self,
        into: impl Into<&'a ID3D11Resource>,
        [left, top, right, bottom]: [u32; 4],
        bytes: &[u8],
        row: u32,
    ) {
        let part = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        // SAFETY: The call copies the part before it returns, from bytes that the caller checked.
        unsafe {
            self.context.UpdateSubresource(
                into.into(),
                0,
                Some(&part),
                bytes.as_ptr().cast(),
                row,
                0,
            )
        };
    }

    pub fn copy(
        &self,
        source: &ID3D11Texture2D,
        [left, top, right, bottom]: [u32; 4],
        into: &ID3D11Texture2D,
        [x, y]: [u32; 2],
    ) {
        let part = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        // SAFETY: Both textures are live, and the caller has checked that both hold the part.
        unsafe {
            self.context
                .CopySubresourceRegion(into, 0, x, y, 0, source, 0, Some(&part))
        };
    }

    pub fn dxgi(&self) -> IDXGIDevice {
        let device: &IDXGIDevice = &self.dxgi;
        device.clone()
    }

    /// Starts to draw into a texture of this size.
    pub fn begin(
        &self,
        target: &ID3D11RenderTargetView,
        [width, height]: [u32; 2],
        clear: Option<[f32; 4]>,
    ) {
        // SAFETY: The view is live, and the context holds what it has bound.
        unsafe {
            self.context
                .OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            if let Some(clear) = clear {
                self.context.ClearRenderTargetView(target, &clear);
            }
        }
        self.viewport([0., 0., width as f32, height as f32, 0., 1.]);
        self.scissor([0, 0, width, height]);
    }

    /// Ends drawing, so that a later pass may read the target and draw into what this one read.
    pub fn end(&self, read: &[u32]) {
        // SAFETY: Unbinding takes no object.
        unsafe {
            self.context.OMSetRenderTargets(None, None);
            for slot in read {
                self.context.PSSetShaderResources(*slot, Some(&[None]));
            }
        }
    }

    pub fn viewport(&self, [x, y, width, height, near, far]: [f32; 6]) {
        // SAFETY: The call reads one viewport, which preflight has checked.
        unsafe {
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: x,
                TopLeftY: y,
                Width: width,
                Height: height,
                MinDepth: near,
                MaxDepth: far,
            }]))
        };
    }

    pub fn scissor(&self, [left, top, right, bottom]: [u32; 4]) {
        let [left, top, right, bottom] = [left, top, right, bottom].map(|edge| edge as i32);
        // SAFETY: The call reads one rectangle.
        unsafe {
            self.context.RSSetScissorRects(Some(&[RECT {
                left,
                top,
                right,
                bottom,
            }]))
        };
    }

    pub fn pipe(&self, pipeline: &Pipeline, constant: [f32; 4]) {
        let context = &self.context;
        // SAFETY: Every object is live and of this device, and the context holds what it has bound.
        unsafe {
            context.IASetPrimitiveTopology(pipeline.topology);
            context.IASetInputLayout(pipeline.inputs.as_ref());
            context.VSSetShader(&pipeline.vertex, None);
            context.PSSetShader(&pipeline.pixel, None);
            context.RSSetState(&pipeline.raster);
            context.OMSetBlendState(&pipeline.blend, Some(&constant), u32::MAX);
        }
    }

    pub fn bind_constants(
        &self,
        slot: u32,
        buffer: &[Option<ID3D11Buffer>; 1],
        [vertex, pixel]: [bool; 2],
    ) {
        // SAFETY: The buffer is live and may be read as constants.
        unsafe {
            if vertex {
                self.context.VSSetConstantBuffers(slot, Some(buffer));
            }
            if pixel {
                self.context.PSSetConstantBuffers(slot, Some(buffer));
            }
        }
    }

    pub fn bind_texture(&self, slot: u32, view: &[Option<ID3D11ShaderResourceView>; 1]) {
        // SAFETY: The view is live.
        unsafe { self.context.PSSetShaderResources(slot, Some(view)) };
    }

    pub fn bind_sampler(&self, slot: u32, sampler: &[Option<ID3D11SamplerState>; 1]) {
        // SAFETY: The sampler is live.
        unsafe { self.context.PSSetSamplers(slot, Some(sampler)) };
    }

    pub fn vertices(&self, slot: u32, buffer: &ID3D11Buffer, stride: u32, offset: u32) {
        let buffer = Some(buffer.clone());
        // SAFETY: Each pointer is to one value that outlives the call.
        unsafe {
            self.context
                .IASetVertexBuffers(slot, 1, Some(&buffer), Some(&stride), Some(&offset))
        };
    }

    pub fn draw(&self, vertices: u32, instances: exact_gpu_device::Span) {
        let count = instances.end - instances.start;
        // SAFETY: Validation has checked that the bound buffers hold what the draw reads.
        unsafe {
            self.context
                .DrawInstanced(vertices, count, 0, instances.start)
        };
    }

    /// Marks the end of what was given so far, with a mark that has passed if there is one.
    pub fn mark(&self, passed: Option<ID3D11Query>) -> Result<ID3D11Query> {
        let desc = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut mark = passed;
        // SAFETY: The description is complete, the out pointer is to a local, and the query is this device's.
        unsafe {
            if mark.is_none() {
                self.device.CreateQuery(&desc, Some(&mut mark))?;
            }
            let mark = made(Ok(()), mark)?;
            self.context.End(&mark);
            self.context.Flush();
            Ok(mark)
        }
    }

    /// Whether the GPU has done all that came before a mark.
    pub fn passed(&self, mark: &ID3D11Query) -> bool {
        let mut done = windows::core::BOOL(0);
        // SAFETY: The query answers with one truth value, into a local. It says so while it has none by a
        // success code that is not zero, which leaves the local as it was.
        let answered = unsafe {
            self.context.GetData(
                mark,
                Some((&raw mut done).cast()),
                size_of_val(&done) as u32,
                D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32,
            )
        };
        answered.is_ok() && done.as_bool()
    }

    /// Waits at most `ms` for the GPU to have done all that was given.
    pub fn wait(&self, ms: u32) -> Result<bool> {
        // SAFETY: The event is this context's, and only this waits for it.
        unsafe {
            self.dxgi.EnqueueSetEvent(self.event)?;
            Ok(WaitForSingleObject(self.event, ms) == WAIT_OBJECT_0)
        }
    }

    /// The pixels of a texture that the processor may read, in rows without gaps.
    pub fn read(&self, texture: &ID3D11Texture2D, row: usize, rows: usize) -> Result<Vec<u8>> {
        let mut at = D3D11_MAPPED_SUBRESOURCE::default();
        let mut out = Vec::with_capacity(row * rows);
        // SAFETY: The texture has `rows` rows of at least `row` bytes, `RowPitch` apart, and the memory is
        // read before it is unmapped.
        unsafe {
            self.context
                .Map(texture, 0, D3D11_MAP_READ, 0, Some(&mut at))?;
            for nth in 0..rows {
                let from = at.pData.cast::<u8>().add(nth * at.RowPitch as usize);
                out.extend_from_slice(std::slice::from_raw_parts(from, row));
            }
            self.context.Unmap(texture, 0);
        }
        Ok(out)
    }

    /// A surface of the flip model for a visual, which its owner waits for before each frame.
    pub fn swapchain(&self, [width, height]: [u32; 2], clear: bool) -> Result<Swapchain> {
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: BUFFERS,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: match clear {
                true => DXGI_ALPHA_MODE_PREMULTIPLIED,
                false => DXGI_ALPHA_MODE_IGNORE,
            },
            Flags: FLAGS.0 as u32,
            ..Default::default()
        };
        // SAFETY: The description is complete, and the factory is that of the device.
        unsafe {
            let factory: IDXGIFactory2 = self.dxgi.GetAdapter()?.GetParent()?;
            let chain = factory.CreateSwapChainForComposition(&self.device, &desc, None)?;
            let chain: IDXGISwapChain2 = chain.cast()?;
            chain.SetMaximumFrameLatency(LATENCY)?;
            let ready = chain.GetFrameLatencyWaitableObject();
            Ok(Swapchain { chain, ready })
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: The event is this context's, and nothing waits for it any longer.
        unsafe {
            let _ = CloseHandle(self.event);
        }
    }
}

pub(crate) struct Swapchain {
    chain: IDXGISwapChain2,
    ready: HANDLE,
}

impl Swapchain {
    pub fn content(&self) -> IDXGISwapChain1 {
        let chain: &IDXGISwapChain1 = &self.chain;
        chain.clone()
    }

    /// Waits at most `ms` until the surface takes another frame.
    pub fn takes(&self, ms: u32) -> bool {
        // SAFETY: The handle is the surface's.
        unsafe { WaitForSingleObject(self.ready, ms) == WAIT_OBJECT_0 }
    }

    /// The buffer that every frame is drawn into. The system changes the memory behind it.
    pub fn buffer(&self) -> Result<ID3D11Texture2D> {
        // SAFETY: A query of the live surface.
        unsafe { self.chain.GetBuffer(0) }
    }

    pub fn present(&self, drawn: &ID3D11Texture2D) -> Result<()> {
        assert!(
            self.buffer()? == *drawn,
            "a frame of the surface's own texture"
        );
        // SAFETY: A call on the live surface.
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)) }.ok()
    }

    pub fn resize(&self, [width, height]: [u32; 2]) -> Result<()> {
        let format = DXGI_FORMAT_UNKNOWN;
        // SAFETY: A call on the live surface, which fails while something else has its buffer.
        unsafe { self.chain.ResizeBuffers(0, width, height, format, FLAGS) }
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        // SAFETY: The surface gave the handle, and nothing waits for it any longer.
        unsafe {
            let _ = CloseHandle(self.ready);
        }
    }
}

/// The bytes of some pixels.
pub fn bytes(pixels: &[u32]) -> &[u8] {
    // SAFETY: Every byte of a number may be read as one, and the slice covers the same memory.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), size_of_val(pixels)) }
}

/// Compiles HLSL to the bytecode of a profile such as `vs_5_0`
/// (<https://learn.microsoft.com/windows/win32/api/d3dcompiler/nf-d3dcompiler-d3dcompile>).
pub fn compile(text: &str, entry: &str, profile: &str) -> std::result::Result<Vec<u8>, String> {
    let bytes = |blob: ID3DBlob| {
        // SAFETY: A blob gives the start and the length of the memory that it owns.
        unsafe {
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
                .to_vec()
        }
    };
    let [entry, profile] = [entry, profile].map(|name| std::ffi::CString::new(name).unwrap());
    let (mut code, mut errors) = (None, None);
    // SAFETY: The text is given with its length, the names end in a zero, and the blobs go to locals.
    let compiled = unsafe {
        D3DCompile(
            text.as_ptr().cast(),
            text.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry.as_ptr().cast()),
            PCSTR(profile.as_ptr().cast()),
            D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    match (compiled, code) {
        (Ok(()), Some(code)) => Ok(bytes(code)),
        (why, _) => Err(format!(
            "{why:?}: {}",
            String::from_utf8_lossy(&errors.map(bytes).unwrap_or_default())
        )),
    }
}
