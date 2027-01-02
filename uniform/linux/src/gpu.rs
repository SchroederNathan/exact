//! The GPU queue, which is on a thread of its own: what makes, fills and frees memory takes
//! milliseconds of a refresh.
use exact_gpu_device::*;
use exact_gpu_vulkan::{LayerMemory, PhysicalDeviceType, VulkanDevice, read_saved_pipeline_cache};
use exact_uniform::Renderer;
use std::{
    fs::{self, File},
    mem,
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

/// The first handles of the renderers, each of which has a range, and those of the tiles.
const FIRST: u32 = 16;
const RANGE: u32 = 1 << 20;
const TILES: u32 = 1 << 30;
/// Those of the pipelines that all of them draw with.
const KIT: u32 = 1;
/// How many frames are kept for their memory, and at most how many bytes they have in all. One that
/// writes large pictures has more.
const FRAMES: usize = 3;
const KEPT: usize = 1 << 20;
const MANIFEST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/page.shader"));

/// What a window shows of a texture that the GPU has drawn into.
pub enum Memory {
    /// The memory of the texture.
    Shared(LayerMemory),
    /// The size and a copy of the pixels, for a window or a GPU that shares no memory. They are red, green,
    /// blue and alpha, and the colours are multiplied by the alpha.
    Copied([u32; 2], Pixels),
}

/// Bytes that a window keeps while it shows them, without a copy of its own.
#[derive(Clone)]
pub struct Pixels(Arc<Vec<u8>>);

impl AsRef<[u8]> for Pixels {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Memory {
    pub fn size(&self) -> [u32; 2] {
        match self {
            Self::Shared(memory) => memory.size(),
            Self::Copied(size, _) => *size,
        }
    }
}

/// The textures that a frame draws into, and which of them it creates, with their sizes.
#[derive(Default)]
pub struct Targets {
    pub all: Vec<(u32, [u32; 2])>,
    pub new: Vec<u32>,
}

enum Work {
    Close,
    Draw {
        number: u64,
        frame: Frame,
        into: Targets,
    },
    /// Keep the shaders that were compiled for the next launch.
    Save,
}

enum Told {
    /// The device is open, and whether a GPU is behind it.
    Open(bool),
    /// The thread gave the device this frame, whose memory can be used again.
    Given(Frame),
    /// The GPU has done the frame of this number, and the window shows this of the textures it drew into,
    /// unless it has that already.
    Done(u64, Vec<(u32, Memory)>),
    /// It draws nothing any longer, and why.
    Lost(String),
}

/// The shaders that this device has compiled, in the driver's form (LLP 1187 D3).
struct Cache {
    file: PathBuf,
    bytes: Vec<u8>,
    /// How many pipelines there were when they were last looked at.
    created: u64,
}

impl Cache {
    fn read(file: PathBuf) -> Self {
        let bytes = File::open(&file).ok();
        let bytes = bytes.and_then(|file| read_saved_pipeline_cache(&file).ok());
        Self {
            file,
            bytes: bytes.unwrap_or_default(),
            created: 0,
        }
    }

    /// Writes them if there are others than the file has. A launch without the file compiles them again.
    fn save(&mut self, device: &VulkanDevice) {
        let created = device.pipeline_cache().created;
        if mem::replace(&mut self.created, created) == created {
            return;
        }
        let Ok(bytes) = device.save_pipeline_cache() else {
            return;
        };
        if bytes != self.bytes {
            // Whoever reads the file finds all of it.
            let part = self.file.with_extension("part");
            let written = fs::write(&part, &bytes).and_then(|()| fs::rename(&part, &self.file));
            match written {
                Ok(()) => self.bytes = bytes,
                Err(why) => eprintln!("The compiled shaders are not kept: {why}"),
            }
        }
    }
}

pub struct Gpu {
    work: Sender<Work>,
    told: Receiver<Told>,
    /// The numbers of the last frame given, and of the last that the GPU has done.
    given: u64,
    done: u64,
    /// Whether a GPU is behind the device, once that is open.
    real: Option<bool>,
    frames: Vec<Frame>,
    next: u32,
    /// The memory of each texture that the GPU has drawn into.
    pub drawn: exact_uniform::QuickMap<u32, Memory>,
    pub lost: Option<String>,
    page: ShaderKey,
    renderers: u32,
}

/// The number of a frame that the GPU has not done, the new memory that it draws into, and its targets.
type Flying = (u64, Vec<(u32, Memory)>, Targets);

fn draw(
    device: &mut VulkanDevice,
    works: &Receiver<Work>,
    tell: &Sender<Told>,
    kept: &mut Cache,
    read: &[u64],
) -> Result<(), String> {
    let mut submissions = Submissions::default();
    let shares = device.layer_memory([1; 2], read).is_ok();
    if !shares {
        // The window then shows copies that the processor makes.
        device.prefer_readback();
    }
    let mut flying: Vec<Flying> = vec![];
    let mut copies: Vec<(ReadbackId, Memory)> = vec![];
    loop {
        let mut done = false;
        let work = match flying.is_empty() {
            true => works.recv().map_err(|_| TryRecvError::Disconnected),
            false => works.try_recv(),
        };
        match work {
            Ok(Work::Close) => return Ok(()),
            Ok(Work::Save) => kept.save(device),
            Ok(Work::Draw {
                number,
                mut frame,
                into,
            }) => {
                let mut drawn = vec![];
                let new = into.all.iter().filter(|(at, _)| into.new.contains(at));
                let new: Vec<_> = new.copied().collect();
                if shares {
                    for &(at, size) in &new {
                        let memory = device.layer_memory(size, read)?;
                        device.draw_into(Handle::new(at, 1), &memory);
                        drawn.push((at, Memory::Shared(memory)));
                    }
                } else {
                    let copy = |&(at, _): &(u32, _)| Command::ReadTexture {
                        texture: Handle::new(at, 1),
                        into: at.into(),
                    };
                    frame.commands.extend(into.all.iter().map(copy));
                }
                frame.commands.splice(0..0, made(&new, shares));
                submissions.submit(device, &frame);
                flying.push((number, drawn, into));
                if frame.bytes.capacity() > 0 {
                    let _ = tell.send(Told::Given(frame));
                }
            }
            Err(TryRecvError::Empty) => {
                device.finish();
                done = true;
            }
            Err(TryRecvError::Disconnected) => return Ok(()),
        }
        for reply in device.poll() {
            match reply.body {
                ReplyBody::Committed | ReplyBody::PassTime { .. } | ReplyBody::PipelineReady(_) => {
                }
                ReplyBody::Readback {
                    id,
                    width,
                    height,
                    bytes,
                    ..
                } => {
                    let pixels = Pixels(Arc::new(bytes));
                    copies.push((id, Memory::Copied([width, height], pixels)));
                }
                failed => return Err(format!("the GPU failed: {failed:?}")),
            }
        }
        if done {
            for (number, mut drawn, into) in flying.drain(..) {
                for (at, _) in into.all {
                    if let Some(copy) = copies.iter().position(|(of, _)| *of == u64::from(at)) {
                        drawn.push((at, copies.remove(copy).1));
                    }
                }
                let _ = tell.send(Told::Done(number, drawn));
            }
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        self.close(Duration::from_secs(1));
    }
}

impl Gpu {
    // The worker owns the only reply sender. It releases the Vulkan device before
    // dropping that sender. Let it finish before the driver's process exit handlers
    // run, but bound the wait in case the driver stops answering.
    fn close(&self, wait: Duration) -> bool {
        let _ = self.work.send(Work::Close);
        let until = Instant::now() + wait;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.told.recv_timeout(left) {
                Ok(_) => {}
                Err(RecvTimeoutError::Disconnected) => return true,
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
        false
    }

    /// Opens the device with the shaders that an earlier launch compiled and kept in `cache`, a file that
    /// only this person can write. `read` are the ways that the window reads a picture's memory, as
    /// `VulkanDevice::layer_memory` takes them.
    pub fn open(cache: PathBuf, read: Vec<u64>) -> Result<Self, String> {
        let shaders = exact_gpu_manifest::decode_vulkan_manifest(MANIFEST)?;
        let has_page = |at: &usize| {
            let mut entries = shaders[*at].reflection.entries.iter();
            entries.any(|entry| entry.name == "fs_main")
        };
        let page = (0..shaders.len()).find(has_page);
        let page = page.ok_or("the build has no shader for a page")?;
        let page = shaders[page].reflection.key;
        let ((work, works), (tell, told)) = (channel(), channel());
        let thread = std::thread::Builder::new().name("uniform GPU".into());
        let started = thread.spawn(move || {
            let mut kept = Cache::read(cache);
            let mut run = || {
                // SAFETY: The host names a file in the app's own directory for compiled code, and only
                // `Cache::save` writes it.
                let mut device = unsafe {
                    VulkanDevice::with_trusted_pipeline_cache(
                        Capabilities::BASE_INSTANCE,
                        &kept.bytes,
                    )
                }?;
                let _ = tell.send(Told::Open(device.device_type() != PhysicalDeviceType::CPU));
                device.register_manifest(MANIFEST)?;
                draw(&mut device, &works, &tell, &mut kept, &read)
            };
            if let Err(why) = run() {
                let _ = tell.send(Told::Lost(why));
            }
        });
        started.map_err(|why| why.to_string())?;
        let mut gpu = Self {
            work,
            told,
            given: 0,
            done: 0,
            real: None,
            frames: vec![],
            next: TILES,
            drawn: Default::default(),
            lost: None,
            page,
            renderers: 0,
        };
        // Compiled now, as the first page is to come.
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        Renderer::make(&mut frame, page, Format::Rgba8Unorm, KIT, false);
        gpu.give(frame, Targets::default());
        Ok(gpu)
    }

    /// A renderer whose frames this draws.
    pub fn renderer(&mut self) -> Renderer {
        let first = FIRST + self.renderers * RANGE;
        self.renderers += 1;
        Renderer::new(self.page, Format::Rgba8Unorm, first)
            .with(KIT)
            .on(Capabilities::BASE_INSTANCE)
    }

    pub fn texture(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    /// Gives the thread a frame that draws into these textures, and gives its number.
    pub fn give(&mut self, frame: Frame, into: Targets) -> u64 {
        self.given += 1;
        let number = self.given;
        // A thread that has ended has told why.
        let _ = self.work.send(Work::Draw {
            number,
            frame,
            into,
        });
        number
    }

    pub fn end(&mut self, textures: &[u32]) {
        if textures.is_empty() {
            return;
        }
        for at in textures {
            self.drawn.remove(at);
        }
        let commands = textures.iter().flat_map(|&at| {
            let texture = Command::Destroy(Kind::Texture, Handle::new(at, 1));
            [
                Command::Destroy(Kind::TextureView, Handle::new(at, 1)),
                texture,
            ]
        });
        let frame = Frame {
            commands: commands.collect(),
            bytes: vec![],
        };
        self.give(frame, Targets::default());
    }

    /// A frame that was given, for its memory.
    pub fn used(&mut self) -> Option<Frame> {
        self.frames.pop()
    }

    /// Has the thread keep the shaders that it compiled since the last time, and lets go of what only the
    /// next frames could use.
    pub fn calm(&mut self) {
        self.frames.clear();
        let _ = self.work.send(Work::Save);
    }

    fn hear(&mut self, told: Told) {
        match told {
            Told::Open(real) => self.real = Some(real),
            Told::Given(frame) => {
                let kept = self.frames.iter().chain([&frame]);
                let bytes: usize = kept.map(|frame| frame.bytes.capacity()).sum();
                if self.frames.len() < FRAMES && bytes <= KEPT {
                    self.frames.push(frame);
                }
            }
            Told::Done(number, memory) => {
                self.done = number;
                self.drawn.extend(memory);
            }
            Told::Lost(why) => self.lost = Some(why),
        }
    }

    /// Takes what the thread has told, and gives the number of the last frame that the GPU has done.
    pub fn done(&mut self) -> u64 {
        while let Ok(told) = self.told.try_recv() {
            self.hear(told);
        }
        self.done
    }

    /// Waits until the device is open, and gives whether a GPU draws and not the processor.
    pub fn real(&mut self) -> bool {
        while self.real.is_none() && self.lost.is_none() {
            match self.told.recv() {
                Ok(told) => self.hear(told),
                Err(_) => break,
            }
        }
        self.real == Some(true)
    }

    /// Waits until the GPU has done all that was given, or draws no more.
    pub fn finish(&mut self) {
        while self.done < self.given && self.lost.is_none() {
            match self.told.recv() {
                Ok(told) => self.hear(told),
                Err(_) => return,
            }
        }
    }
}

fn made(new: &[(u32, [u32; 2])], shared: bool) -> Vec<Command> {
    let usage = match shared {
        true => TextureUsage::RENDER_ATTACHMENT,
        false => TextureUsage::RENDER_ATTACHMENT | TextureUsage::COPY_SRC,
    };
    let made = new.iter().flat_map(|&(at, [width, height])| {
        let texture = Handle::new(at, 1);
        let desc = TextureDesc {
            size: Size { width, height },
            format: Format::Rgba8Unorm,
            usage,
            samples: SampleCount::One,
            layers: 0,
        };
        [
            Command::CreateTexture(texture, desc),
            Command::CreateTextureView(Handle::new(at, 1), texture),
        ]
    });
    made.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue() -> (Gpu, Receiver<Work>, Sender<Told>) {
        let (work, works) = channel();
        let (tell, told) = channel();
        let gpu = Gpu {
            work,
            told,
            given: 0,
            done: 0,
            real: None,
            frames: vec![],
            next: TILES,
            drawn: Default::default(),
            lost: None,
            page: ShaderKey([0; 32]),
            renderers: 0,
        };
        (gpu, works, tell)
    }

    #[test]
    fn closing_drains_the_queue_and_waits_for_the_device() {
        let (mut gpu, works, tell) = queue();
        for _ in 0..64 {
            gpu.calm();
        }
        let worker = std::thread::spawn(move || {
            for _ in 0..64 {
                assert!(matches!(works.recv(), Ok(Work::Save)));
            }
            assert!(matches!(works.recv(), Ok(Work::Close)));
            assert!(tell.send(Told::Lost("device closed".into())).is_ok());
        });
        drop(gpu);
        worker.join().unwrap();
    }

    #[test]
    fn closing_can_give_up_or_find_the_worker_already_gone() {
        let (gpu, works, tell) = queue();
        assert!(!gpu.close(Duration::ZERO));
        assert!(matches!(works.try_recv(), Ok(Work::Close)));
        drop(works);
        assert!(tell.send(Told::Lost("device lost".into())).is_ok());
        drop(tell);
        assert!(gpu.close(Duration::from_secs(1)));
    }
}
