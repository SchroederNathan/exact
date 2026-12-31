//! Direct3D 11 implementation of the device interface, for what draws flat pages (LLP 1187 D1): render
//! passes with one target, pictures without mips or layers, and draws from vertex buffers. Preflight refuses
//! the rest by name. The runtime orders the GPU's work, keeps what it still reads, and copies what a frame
//! writes, so a frame keeps nothing here but its readbacks and the mark that says it is done.
#![cfg(target_os = "windows")]
#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]

mod convert;
mod encode;
mod ffi;
mod objects;
mod preflight;
mod present;

pub use ffi::compile;

use exact_gpu_device::*;
use exact_gpu_manifest::dxil::{BakedDxilShader, ShaderModel};
use objects::Objects;
use std::{
    collections::{BTreeMap, VecDeque},
    rc::Rc,
};
use windows::Win32::Graphics::{
    Direct3D11::*,
    Dxgi::{Common::*, IDXGIDevice},
};

struct Flight {
    id: SubmissionId,
    mark: ID3D11Query,
    readbacks: Vec<encode::Readback>,
}

/// How long a wait for the GPU lasts before the device counts as lost.
const PATIENCE_MS: u32 = 10_000;
/// How many frames the GPU may have before the next one waits.
const FRAMES: usize = 3;

/// Memory for a texture that a later frame creates.
#[derive(Clone)]
pub struct LayerMemory(ID3D11Texture2D);

/// A device and its immediate context, for the thread that opened it.
pub struct D3d11Device {
    cx: ffi::Context,
    table: ResourceTable,
    shaders: BTreeMap<ShaderKey, Rc<BakedDxilShader>>,
    objects: Objects,
    flight: VecDeque<Flight>,
    /// Those that have passed, for the next frames.
    marks: Vec<ID3D11Query>,
    surfaces: BTreeMap<u32, ffi::Swapchain>,
    layer_memory: BTreeMap<u32, LayerMemory>,
    replies: Vec<Reply>,
    lost: bool,
}

impl D3d11Device {
    /// Opens the GPU that the display is on. `debug` turns on the runtime's checks, whose messages go to the
    /// debugger.
    pub fn open(debug: bool) -> Result<Self, String> {
        let cx = ffi::Context::open(debug)?;
        let adapter = AdapterIdentity {
            backend: 5,
            vendor: cx.vendor,
            device: cx.device_id,
        };
        Ok(Self {
            table: ResourceTable::new(1, Capabilities::BASE_INSTANCE).with_adapter(adapter),
            cx,
            shaders: BTreeMap::new(),
            objects: Objects::new(),
            flight: VecDeque::new(),
            marks: vec![],
            surfaces: BTreeMap::new(),
            layer_memory: BTreeMap::new(),
            replies: vec![],
            lost: false,
        })
    }

    /// The adapter's name, and whether it is the processor.
    pub fn adapter(&self) -> (&str, bool) {
        (&self.cx.name, self.cx.software)
    }

    /// Registers baked records together, or none of them. Each is checked for its seal, and holds bytecode
    /// of shader model 5.0.
    pub fn register_shaders(&mut self, artifacts: Vec<BakedDxilShader>) -> Result<(), String> {
        for artifact in &artifacts {
            artifact.verify()?;
            if artifact.model()? != ShaderModel::V5_0 {
                return Err(
                    "Direct3D 11 runs shader model 5.0; fix: bake the shaders with bake_dxbc"
                        .into(),
                );
            }
            let known = self.shaders.get(&artifact.reflection.key);
            if known.is_some_and(|known| **known != *artifact) {
                return Err("conflicting artifact for shader key; fix: bake one record with all vertex layouts".into());
            }
        }
        let keyed = artifacts.into_iter();
        self.shaders
            .extend(keyed.map(|artifact| (artifact.reflection.key, Rc::new(artifact))));
        Ok(())
    }

    /// Waits until the GPU has done everything that was given.
    pub fn finish(&mut self) {
        if !self.lost && !self.flight.is_empty() {
            match self.cx.wait(PATIENCE_MS) {
                Ok(true) => {}
                Ok(false) => self.lose("Direct3D 11 completion timed out".into()),
                Err(e) => self.lose(ffi::failure("wait", &e)),
            }
        }
        self.settle();
    }

    /// How many submitted frames the GPU has not done. [`Device::poll`] finds out what it has.
    pub fn frames_in_flight(&self) -> usize {
        self.flight.len()
    }

    /// The device, for the system's compositor to make textures with.
    pub fn dxgi(&self) -> IDXGIDevice {
        self.cx.dxgi()
    }

    /// Memory for pixels that the processor writes and frames only read, clear at first.
    pub fn pixel_memory(&self, size: [u32; 2]) -> Result<LayerMemory, String> {
        let made = self.memory(size, D3D11_BIND_SHADER_RESOURCE)?;
        let [width, height] = size;
        let clear = vec![0; width as usize * height as usize];
        self.write_pixels(&made, [0, 0, width, height], &clear, width as usize);
        Ok(made)
    }

    /// Memory that a frame draws into and later passes read, which two textures can have. What it has at
    /// first is not said.
    pub fn target_memory(&self, size: [u32; 2]) -> Result<LayerMemory, String> {
        let uses = D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0;
        self.memory(size, D3D11_BIND_FLAG(uses))
    }

    fn memory(
        &self,
        [width, height]: [u32; 2],
        uses: D3D11_BIND_FLAG,
    ) -> Result<LayerMemory, String> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: uses.0 as u32,
            ..Default::default()
        };
        let made = self.cx.texture(&desc);
        Ok(LayerMemory(
            made.map_err(|e| ffi::failure("pixel memory", &e))?,
        ))
    }

    /// Writes a box of [`Self::pixel_memory`], for the frames from the next on. Each pixel is `0xAARRGGBB`,
    /// and `row` of them are from the start of one row to that of the next.
    pub fn write_pixels(&self, memory: &LayerMemory, edges: [u32; 4], pixels: &[u32], row: usize) {
        let [left, top, right, bottom] = edges.map(|edge| edge as usize);
        assert!(right - left <= row && (bottom - top - 1) * row + right - left <= pixels.len());
        let bytes = ffi::bytes(pixels);
        self.cx.write(&memory.0, edges, bytes, row as u32 * 4);
    }

    /// Gives `memory` to the texture that a later frame creates as `texture`, which has its size, one level
    /// and one sample, and the format `Rgba8Unorm`.
    pub fn draw_into(&mut self, texture: Handle<Texture>, memory: &LayerMemory) {
        self.layer_memory.insert(texture.index, memory.clone());
    }

    fn reply(&mut self, id: SubmissionId, body: ReplyBody) {
        self.replies.push(Reply {
            submission: id,
            generation: self.table.generation,
            body,
        });
    }

    fn lose(&mut self, reason: String) {
        if std::mem::replace(&mut self.lost, true) {
            return;
        }
        if let Some(oldest) = self.flight.pop_front() {
            self.fault(oldest.id, reason);
        }
        self.flight.clear();
        let generation = self.table.generation;
        self.reply(SubmissionId(0), ReplyBody::DeviceLost { generation });
    }

    fn fault(&mut self, id: SubmissionId, reason: String) {
        self.reply(
            id,
            ReplyBody::Fault {
                command_index: None,
                reason,
            },
        );
    }

    /// Answers for the frames that the GPU has done, in their order.
    fn settle(&mut self) {
        if self.lost {
            return;
        }
        if let Some(e) = self.cx.removed_reason() {
            return self.lose(ffi::failure("device removed", &e));
        }
        while self.flight.front().is_some_and(|f| self.cx.passed(&f.mark)) {
            let done = self.flight.pop_front().expect("checked front");
            self.marks.push(done.mark);
            for readback in done.readbacks {
                match readback.read(&self.cx) {
                    Ok(body) => self.reply(done.id, body),
                    Err(e) => self.fault(done.id, ffi::failure("readback", &e)),
                }
            }
        }
    }

    fn refused(&mut self, command_index: u32, what: &str, error: &ffi::Error) -> Refusal {
        let reason = ffi::failure(what, error);
        if ffi::removed(error) {
            self.lose(reason.clone());
        }
        Refusal {
            command_index,
            reason,
        }
    }

    fn run(&mut self, id: SubmissionId, frame: &Frame) -> Result<(), Refusal> {
        if self.flight.len() == FRAMES {
            self.finish();
        }
        if self.lost {
            return Err(Refusal {
                command_index: 0,
                reason: "Direct3D 11 device lost; fix: open another".into(),
            });
        }
        let mut checks = preflight::Preflight::new(self, frame);
        let changes = validate_native(frame, &self.table, |c, view| checks.command(c, view))?;
        // What a frame makes is made before any of it is drawn, so a refused frame leaves no trace.
        let staged = match objects::stage(self, frame) {
            Ok(staged) => staged,
            Err((at, what, e)) => return Err(self.refused(at, what, &e)),
        };
        // The object holds the memory from here on.
        self.layer_memory
            .retain(|index, _| !staged.contains_key(&(Kind::Texture as u32, *index)));
        self.objects.extend(staged);
        self.table.commit(changes);
        let mut encoded = encode::Encoded::default();
        let failed = encode::run(self, frame, &mut encoded).err();
        for c in &frame.commands {
            match c {
                Command::Destroy(kind, h) => {
                    self.objects.remove(&(*kind as u32, h.index));
                }
                Command::CreateRenderPipeline(h, _) => self.reply(id, ReplyBody::PipelineReady(*h)),
                Command::BeginRenderPass(pass) => self.reply(
                    id,
                    ReplyBody::PassTime {
                        pass: pass.pass,
                        nanos: None,
                    },
                ),
                _ => {}
            }
        }
        if encoded.works {
            match self.cx.mark(self.marks.pop()) {
                Ok(mark) => self.flight.push_back(Flight {
                    id,
                    mark,
                    readbacks: encoded.readbacks,
                }),
                Err(e) => self.lose(ffi::failure("query", &e)),
            }
        }
        self.reply(id, ReplyBody::Committed);
        if frame.picture().is_some() {
            self.reply(id, ReplyBody::Presentation(Presentation::NotReported));
        }
        if let Some((what, e)) = failed {
            let reason = ffi::failure(what, &e);
            self.fault(id, reason.clone());
            if ffi::removed(&e) {
                self.lose(reason);
            }
        }
        Ok(())
    }
}

impl Device for D3d11Device {
    fn capabilities(&self) -> Capabilities {
        self.table.capabilities
    }
    fn generation(&self) -> u32 {
        self.table.generation
    }
    fn compiles_source(&self) -> bool {
        false
    }
    fn submit(&mut self, submission: SubmissionId, frame: &Frame) {
        if let Err(refusal) = self.run(submission, frame) {
            self.reply(submission, ReplyBody::Refused(refusal));
        }
    }
    fn poll(&mut self) -> Vec<Reply> {
        self.settle();
        std::mem::take(&mut self.replies)
    }
}
