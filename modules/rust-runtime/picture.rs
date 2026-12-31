//! What a provider's `IMAGE_DECODER` takes and gives (LLP 1172.008.003 D3), on Linux, Windows and the
//! web. The build compiles this file into the provider's own crate, so it uses only `std`.

/// A still in straight-alpha sRGB, top row first, with the original upright size.
pub struct Srgb {
    pub natural: (u32, u32),
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Inspect the signature first. Return None for another format. The target is
/// the box in device pixels, 2048 on an axis that the layout does not know yet,
/// or u32::MAX on both axes for the original.
pub type ImageDecoder = fn(&[u8], (u32, u32)) -> Option<Result<Srgb, String>>;
