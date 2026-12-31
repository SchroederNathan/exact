//! What a level shows of all that is under it, blurred (LLP 1172.023.007 D19).
use crate::{
    host::{Host, Lacks, Level},
    view::Stage,
};
use exact_gpu_device::{Frame, Size};

/// How a level blurs what is under it.
#[derive(Clone, Copy)]
pub struct Blur {
    /// In device pixels.
    pub by: f32,
    /// Blurs so many columns and rows of pixels, each `[r, g, b, a]`, by that.
    pub with: fn(Vec<u8>, [u32; 2], f32) -> Vec<u8>,
}

/// What a level showed of those under it: each with its version, its corner and its colour.
#[derive(PartialEq)]
pub(crate) struct Under(Size, Vec<(Level, u64, [i32; 2], Option<[u8; 3]>)>);

impl Host {
    /// Has each level that blurs what is under it show that as it is now. The pixels come from the GPU for
    /// it, so nothing of this happens while what is under the level stays the same.
    pub(crate) fn blur(
        &mut self,
        (size, scale): (Size, f32),
        stages: &mut [Stage],
        turned: &mut [Stage],
        scrolled: &dyn Fn(u32) -> [i32; 2],
    ) -> Result<Lacks, String> {
        let mut all = vec![];
        for at in 0..stages.len() {
            let Some(blur) = stages[at].blur else {
                continue;
            };
            let (under, stage) = stages.split_at_mut(at);
            // A page whose turned boxes show something else has another version after this.
            let (frame, lacks) =
                self.posed((size, scale), under, turned, scrolled, Frame::default())?;
            if !frame.commands.is_empty() {
                self.submit(&frame)?;
            }
            all.extend(lacks);
            let of = |stage: &Stage| (stage.level, stage.version, stage.corner, stage.ground);
            let now = Under(size, under.iter().map(of).collect());
            let stage = &mut stage[0];
            if stage.under.as_ref() == Some(&now) {
                continue;
            }
            let (pixels, lacks) = self.picture((size, scale), under, turned, scrolled)?;
            all.extend(lacks);
            let sides = [size.width, size.height];
            let pixels = (blur.with)(pixels, sides, blur.by);
            let pixels = pixels.chunks_exact(4);
            let pixels = pixels.map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]]));
            let pixels: Vec<u32> = pixels.collect();
            let edges = [0, 0, sides[0] as i32, sides[1] as i32];
            let whole = std::iter::once((edges, &pixels[..]));
            self.write(stage.level, sides, whole)?;
            stage.under = Some(now);
            stage.version += 1;
        }
        Ok(all)
    }
}
