//! Draws a scene as the uniform renderer does (LLP 1172.023.007 D18) in tiles that a window of a Linux
//! toolkit shows. A [`Reader`], beside the engine, makes a [`Sheet`] of each scene, and a [`View`], on
//! the thread that has the window, draws the last one.
#![cfg(target_os = "linux")]
mod gpu;
mod view;

pub use exact_gpu_device::{Handle, Size, TextureView};
pub use exact_gpu_vulkan::LayerMemory;
pub use exact_uniform::{
    Bytes, Colours, Drawn, Encoded, Known, Layer, LetterKey, Lines, Look, Other, Picture, Place,
    RasterKey, Reader, RowLine, Scheme, Shape, Sheet, Shows, State, Tile, Use, Vectors, hovered,
};
pub use gpu::Memory;
pub use view::{Sight, View};
