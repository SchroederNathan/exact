//! The fills and strokes of an `svg` element (SVG 2 §13).
use crate::{
    Fade, Manner, Page, Shape, Use,
    gradient::Painted,
    lower::INK,
    outline::{Clip, Matrix, Outline, then},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use exact_painted::VectorPart;
use exact_vector::{
    course::Course,
    record::{Align, Dynamic, Gradient, Moving, Paint, Record, Stop},
    shapes::{Drawing, Element, Now, ShapeValues},
};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// The drawings of an app.
#[derive(Clone, Debug, Default)]
pub struct Vectors {
    /// What the app's build made of its `svg` elements, each by the element's place in the app.
    elements: HashMap<u32, Drawing>,
    /// The symbols that the renderer draws, by name. None is one without a drawing.
    symbols: HashMap<String, Option<Drawing>>,
    /// Where what has a transition is. A host that does not seek it shows the ends.
    pub course: RefCell<Course>,
}

impl Vectors {
    pub fn insert(&mut self, site: u32, drawing: Drawing) {
        self.elements.insert(site, drawing);
    }

    /// Takes the drawing of a symbol from `of`, unless it is known. A symbol that no host gives here is
    /// one that the host shows itself.
    pub fn symbol(&mut self, name: &str, of: impl FnOnce(&str) -> Option<Drawing>) {
        if !self.symbols.contains_key(name) {
            self.symbols.insert(name.into(), of(name));
        }
    }

    pub(crate) fn element(&self, site: u32) -> Result<&Drawing, &'static str> {
        let drawing = self.elements.get(&site);
        drawing.ok_or("a vector that its host gave no drawing of")
    }

    pub(crate) fn named(&self, symbol: &str) -> Option<&Drawing> {
        self.symbols.get(symbol)?.as_ref()
    }
}

/// The map from a drawing's units to a box of this size (SVG 2 §8.2), or `None` when its view
/// box is empty and it draws nothing.
fn placed(record: &Record, [width, height]: [f64; 2]) -> Option<Matrix> {
    let Some(view_box) = record.view_box else {
        return Some([1., 0., 0., 1., 0., 0.]);
    };
    let [x, y, w, h] = view_box.map(f64::from);
    if w <= 0. || h <= 0. {
        return None;
    }
    let (across, down) = (width / w, height / h);
    let (scale, spare) = match (record.align, record.slice) {
        (Align::None, _) => ([across, down], [0.; 2]),
        (Align::Fit(ax, ay), slice) => {
            let scale = if slice {
                across.max(down)
            } else {
                across.min(down)
            };
            let spare = [(width - w * scale, ax), (height - h * scale, ay)];
            let before = spare.map(|(spare, part)| spare * f64::from(part) / 2.);
            ([scale; 2], before)
        }
    };
    let moved = [spare[0] - x * scale[0], spare[1] - y * scale[1]];
    Some([scale[0], 0., 0., scale[1], moved[0], moved[1]])
}

/// The most device pixels of a shape with a gradient, each of which takes four bytes of the atlas.
const MOST: i64 = 1 << 24;

/// The colour of a fill or a stroke, whose alpha is still exact.
#[derive(Clone, Copy)]
struct Colour([u8; 3], f32);

enum Ink<'a> {
    One(Colour),
    /// The colours of the gradient's stops.
    Along(&'a Gradient, Vec<Colour>),
}

/// Adds what the vector of a node draws in its box. The box is drawn from the whole device pixel nearest each
/// of its edges, as browsers do, so that equal vectors in equal boxes have one mask.
pub(crate) fn vector(
    (node, parts): (u32, &[VectorPart]),
    shape: Shape,
    (drawing, course): (&Drawing, &RefCell<Course>),
    Manner {
        scheme,
        scale,
        colours,
        ..
    }: Manner,
    group: u32,
    (out, fades): (&mut Page, &mut Vec<Fade>),
) -> Result<(), &'static str> {
    let shapes: Vec<_> = parts.iter().map(values).collect::<Result<_, _>>()?;
    let elements = parts.iter().zip(&shapes);
    let elements = elements.map(|(part, shape)| Element {
        node: part.node,
        parent: part.parent,
        site: part.site,
        shape,
    });
    let Now {
        record,
        clips,
        gradients,
        from,
        motions,
    } = drawing.on_course(&elements.collect::<Vec<_>>(), &mut course.borrow_mut());
    let whole = shape.edges.map(|edge| (edge + 0.5).floor() as i32);
    let size = [whole[2] - whole[0], whole[3] - whole[1]];
    let exact = [0, 1].map(|i| f64::from((shape.edges[i + 2] - shape.edges[i]) / scale));
    if size.iter().any(|side| *side <= 0) || exact.iter().any(|side| *side <= 0.) {
        return Ok(());
    }
    let Some(placed) = placed(&record, exact) else {
        return Ok(());
    };
    let fitted = [0, 1].map(|i| f64::from(size[i]) / exact[i]);
    let placed = then(placed, [fitted[0], 0., 0., fitted[1], 0., 0.]);
    let within = [0, 0, size[0], size[1]];
    let colour = |paint: Paint, opacity: f32| -> Result<Option<Colour>, &'static str> {
        let [set, light, dark] = match paint {
            Paint::None => return Ok(None),
            Paint::Current => parts.first().map_or([0; 3], |root| root.current),
            Paint::Color { light, dark } => [1, light, dark],
            Paint::System(role) => [2, role.into(), 0],
            Paint::Row(row) => {
                let row = usize::from(row);
                let part = from[row].ok_or("a vector whose part has no colour")?;
                let part = &parts[part];
                match record.rows[row].what {
                    Dynamic::Fill => part.fill,
                    Dynamic::Stroke => part.stroke,
                    _ => part.current,
                }
            }
        };
        let colour = match set {
            0 => colours.pair(node, Use::Ink, 0, INK)?,
            1 => colours.pair(node, Use::Own, 0, [light, dark])?,
            _ => colours.pair(node, Use::Own, light, [0; 2])?,
        };
        let [red, green, blue, alpha] = colour[scheme as usize].to_be_bytes();
        Ok(Some(Colour([red, green, blue], f32::from(alpha) * opacity)))
    };
    // The fill and the stroke of a node, where it has them. A gradient is that of the only one.
    let inks = |index: usize| {
        let Some(shape) = &record.nodes[index].shape else {
            return Ok([None, None]);
        };
        let gradient = gradients.binary_search_by_key(&index, |gradient| gradient.node.into());
        let ink = |what: Moving, paint: Paint, opacity: f32| {
            let shows = |colour: &Colour| colour.1 > 0.;
            let Ok(gradient) = gradient else {
                let mut moved = motions.iter();
                let moved = moved.find(|(_, it)| (usize::from(it.node), it.what) == (index, what));
                let mut ink = colour(paint, if moved.is_some() { 1. } else { opacity })?;
                if let (Some((mover, motion)), Some(Colour(parts, alpha))) = (moved, &mut ink) {
                    let [red, green, blue] = *parts;
                    let to = u32::from_be_bytes([red, green, blue, *alpha as u8]);
                    let mut course = course.borrow_mut();
                    let [red, green, blue, a] = course.colour(*mover, what, motion.timing, to);
                    *parts = [red, green, blue].map(|part| (part + 0.5) as u8);
                    *alpha = a * opacity;
                }
                return Ok(ink.filter(shows).map(Ink::One));
            };
            if paint == Paint::None {
                return Ok(None);
            }
            let gradient = &gradients[gradient];
            let stop = |stop: &Stop| {
                let colour = colour(stop.paint, stop.opacity * opacity)?;
                Ok(colour.unwrap_or(Colour([0; 3], 0.)))
            };
            let stops: Vec<_> = gradient
                .stops
                .iter()
                .map(stop)
                .collect::<Result<_, &'static str>>()?;
            Ok(stops
                .iter()
                .any(shows)
                .then_some(Ink::Along(gradient, stops)))
        };
        let stroke = match shape.width > 0. {
            true => ink(Moving::Stroke, shape.stroke, shape.stroke_opacity)?,
            false => None,
        };
        let fill = ink(Moving::Fill, shape.fill, shape.fill_opacity)?;
        Ok::<_, &'static str>([fill, stroke])
    };
    // What each node draws in: its map, the opacity that is left for each fill and stroke, and its clip path.
    let mut nodes: Vec<(Matrix, f32, Option<Arc<Clip>>)> = Vec::with_capacity(record.nodes.len());
    // The fades around the next node, each with the first node after it.
    let mut open: Vec<(usize, usize)> = vec![];
    for (index, node) in record.nodes.iter().enumerate() {
        while let Some((_, fade)) = open.pop_if(|(end, _)| *end <= index) {
            fades[fade].items.end = out.items.len();
        }
        let (around, opacity, clip) = node
            .parent
            .map_or((placed, 1., None), |node| nodes[usize::from(node)].clone());
        let own = node.transform.map(|matrix| matrix.map(f64::from));
        let matrix = own.map_or(around, |own| then(own, around));
        let clip = match clips.get(&(index as u16)) {
            Some(own) => Some(Arc::new(Clip::new(own, matrix, within, clip))),
            None => clip,
        };
        let mut opacity = opacity * node.opacity;
        let faded = (opacity * 255. + 0.5) as u8;
        if node.opacity < 1. && (1..255).contains(&faded) {
            // The nodes are in document order, so what is in this one follows it.
            let after = record.nodes[index + 1..].iter();
            let inside = after.take_while(|node| node.parent >= Some(index as u16));
            let inside = 1 + inside.count();
            let mut parts = 0;
            for node in index..index + inside {
                parts += inks(node)?.iter().flatten().count();
            }
            // Several parts are put together before the opacity applies (SVG 2 §3.6.3).
            if parts > 1 {
                let start = out.items.len();
                open.push((index + inside, fades.len()));
                fades.push(Fade {
                    items: start..start,
                    opacity: faded,
                    group,
                });
                opacity = 1.;
            }
        }
        nodes.push((matrix, opacity, clip.clone()));
        let Some(shape) = &node.shape else {
            continue;
        };
        let [fill, stroke] = inks(index)?;
        let fill = fill.map(|ink| (ink, Outline::fill(shape, matrix, within)));
        let stroke = stroke.map(|ink| (ink, Outline::stroke(shape, matrix, within)));
        for (ink, outline) in [fill, stroke].into_iter().flatten() {
            let outline = outline.inside(clip.clone());
            let origin = [whole[0], whole[1]];
            match ink {
                Ink::One(Colour([red, green, blue], alpha)) => {
                    let alpha = (alpha * opacity + 0.5) as u8;
                    if alpha > 0 {
                        out.push_pieces(outline, origin, group, [red, green, blue, alpha]);
                    }
                }
                Ink::Along(gradient, stops) => {
                    let edges = outline.bounds().unwrap_or_default().map(i64::from);
                    if (edges[2] - edges[0]) * (edges[3] - edges[1]) > MOST {
                        return Err("a gradient in a vector over more than 16 million pixels");
                    }
                    let offsets = gradient.stops.iter().map(|stop| stop.offset);
                    let stops = offsets.zip(stops).map(|(at, Colour(colour, alpha))| {
                        let [red, green, blue] = colour.map(f32::from);
                        [at, red, green, blue, alpha * opacity]
                    });
                    let matrix = then(gradient.matrix.map(f64::from), matrix);
                    let painted = Painted::new(outline, gradient.radial, matrix, stops);
                    for part in painted.into_iter().flat_map(|all| all.parts(origin, group)) {
                        out.push_gradient(part);
                    }
                }
            }
        }
    }
    for (_, fade) in open {
        fades[fade].items.end = out.items.len();
    }
    Ok(())
}

/// What state gives a part's shape.
fn values(part: &VectorPart) -> Result<ShapeValues, &'static str> {
    let (outline, dashes) = match part.shape.split_once(';') {
        Some((outline, dashes)) => (outline, Some(dashes.into())),
        None => (part.shape.as_str(), None),
    };
    Ok(ShapeValues {
        metrics: part.metrics.map(f32::to_bits),
        outline: STANDARD
            .decode(outline)
            .map_err(|_| "a vector whose outline cannot be read")?,
        dashes,
    })
}

#[cfg(test)]
#[path = "vector_tests.rs"]
mod tests;
