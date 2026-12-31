//! A page without what the renderer does not draw.
use crate::{Colours, Look, Page, Pictures, RowLine, Scheme, Vectors, lower::lower_some};
use exact_painted::{Clipper, Drawing};

/// How a page is lowered, whatever is on it.
#[derive(Clone, Copy)]
pub struct Manner<'a> {
    pub scheme: Scheme,
    /// How many device pixels a point has.
    pub scale: f32,
    /// How far everything is shifted right and down, in points.
    pub by: [f32; 2],
    /// What states change, in the order of the nodes.
    pub looks: &'a [Look],
    /// Those under rows, in the order of the nodes.
    pub lines: &'a [RowLine],
    pub colours: Colours<'a>,
}

/// Lowers a page as [`crate::lower`] does, without the drawings that it refuses, and gives why it
/// refused them. It gives no reason for what the host's own views show: controls, a video and the
/// like, and shadows.
pub fn lower_rest(
    display: &[Drawing],
    clippers: &[Clipper],
    pictures: &Pictures,
    vectors: &Vectors,
    manner: Manner,
) -> (Page, Vec<String>) {
    lower_some(display, clippers, pictures, vectors, manner, true)
}
