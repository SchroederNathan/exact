//! The boxes of nodes: their colours, their borders, and what one that is drawn elsewhere hides.
use super::*;

pub(super) fn corners(paint: &Paint) -> Radii {
    [
        (paint.top_left_x, paint.top_left_y),
        (paint.top_right_x, paint.top_right_y),
        (paint.bottom_right_x, paint.bottom_right_y),
        (paint.bottom_left_x, paint.bottom_left_y),
    ]
    .map(|(rx, ry)| (pixel(rx), pixel(ry)))
}

/// Queue a box of one colour as a quad, or tell that the caller has to draw it.
pub(super) fn solid(
    quads: &mut Vec<Quad>,
    rect: Rect,
    radii: Radii,
    clip: Clip,
    rgba: u32,
) -> bool {
    let seen = rect.intersect(clip.rect);
    if seen.is_empty() {
        return true;
    }
    let square = radii == SQUARE;
    // Keep doubled distances and their squared sum within signed 32 bits.
    if rgba & 255 != 255
        || clip.round.is_some()
        || radii != [(radii[0].0, radii[0].0); 4]
        || (!square && rect.w.max(rect.h) > MAX_EDGE)
        || quads.len() >= MAX_QUADS
    {
        return false;
    }
    quads.push(Quad {
        rect: if square { seen } else { rect },
        clip: seen,
        rgba,
        glyph: None,
        // All eight radii are equal. The shorter side bounds their diameter.
        radius: radii[0].0.clamp(0, rect.w.min(rect.h) / 2) as u16,
    });
    true
}

/// Whether the box around what a node shows is drawn here too, where other boxes are drawn elsewhere.
pub(super) fn has_own_box(kind: Kind) -> bool {
    kind.drawn_by_role() || matches!(kind, Kind::Canvas | Kind::WebView | Kind::Video)
}

/// Whether such a node is in a box, or is the box.
#[cfg(all(feature = "drawn-elsewhere", feature = "poses"))]
pub(super) fn paints(scene: &Snapshot, id: u32) -> bool {
    scene.item(id).is_some_and(|item| {
        Kind::of(item.node.kind).is_some_and(has_own_box)
            || item.children.iter().any(|child| paints(scene, *child))
    })
}

/// Takes away what is under a box that is drawn elsewhere, below the frame.
#[cfg(feature = "drawn-elsewhere")]
pub(super) fn hide<const HARDWARE: bool>(
    frame: &mut Frame,
    (rect, radii): (Rect, Radii),
    clip: Clip,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    let grid = native.grid();
    let (area, clip) = (grid.rect(rect), grid.clip(clip));
    let seen = area.intersect(clip.rect).intersect(frame.bounds());
    if seen.is_empty() {
        return;
    }
    let mut quads = batch.iter().flat_map(|quads| quads.iter());
    let waits = quads.any(|quad| !quad.rect.intersect(quad.clip).intersect(seen).is_empty());
    if waits || native.waits(seen) {
        finish::<HARDWARE>(frame, batch, native);
    }
    if frame.drawn.has(seen) {
        frame.clear(area, grid.radii(radii), clip);
    }
}

pub(super) fn boxed<const HARDWARE: bool>(
    frame: &mut Frame,
    paint: &Paint,
    (rect, radii, widths): (Rect, Radii, [i32; 4]),
    clip: Clip,
    alpha: u32,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    let grid = native.grid();
    let area = grid.rect(rect);
    let corners = grid.radii(radii);
    let clip = grid.clip(clip);
    let rgba = faded(paint.background_light, alpha);
    if let Some(quads) = batch {
        let handled = if widths == [0; 4] {
            rgba & 255 == 0 || solid(quads, area, corners, clip, rgba)
        } else {
            area.intersect(clip.rect).is_empty()
        };
        if handled {
            return;
        }
        finish::<HARDWARE>(frame, batch, native);
    }
    if widths == [0; 4] {
        frame.fill(area, corners, clip, rgba);
    } else {
        let colours = [
            paint.top_light,
            paint.right_light,
            paint.bottom_light,
            paint.left_light,
        ]
        .map(|colour| faded(colour, alpha));
        let widths = grid.widths(rect, widths);
        frame.bordered(area, corners, rgba, widths, colours, clip);
    }
}
