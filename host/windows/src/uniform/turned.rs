//! What transforms and motion change of a frame: which boxes are turned, scaled or moved, and what each
//! node shows in place of what the scene says.
use super::uniform::{Look, Other, Pose, State};
use display::host::motion::Stated;
use display::paint::Effect;
use exact_scene::Snapshot;
use std::collections::{HashMap, HashSet};

/// The page of a box is drawn upright, with so many of its pixels for a CSS pixel, and moved by so many CSS
/// pixels first.
pub(crate) type Upright = (f32, [f32; 2]);

#[derive(Default)]
pub(crate) struct Turned {
    /// How each box goes from its place in the scene to the one in the page around it, in CSS pixels.
    pub poses: HashMap<u32, Pose>,
    pub upright: HashMap<u32, Upright>,
    /// In the order of the nodes.
    pub played: Vec<Look>,
}

/// Where a frame takes them from.
pub(crate) struct Changes<'a> {
    /// What transforms and motion change of a node, unless the page has none.
    pub effect: Option<&'a dyn Fn(u32) -> Effect>,
    /// Whether nothing plays.
    pub rests: bool,
}

/// What the states of elements make of each box while they are in them, for what plays to come from or go
/// to. `looks` are of `states`, in which a later one covers an earlier one, and `dark` says which colours a
/// node has.
pub(super) fn stated(
    looks: &[Look],
    states: &[(State, u32)],
    dark: impl Fn(u32) -> bool,
) -> HashMap<u32, Stated> {
    let mut stated: HashMap<u32, Stated> = HashMap::new();
    for state in states {
        let on = looks
            .iter()
            .filter(|look| (look.state, look.element) == *state);
        for look in on {
            let shows = stated.entry(look.node).or_default();
            match look.other {
                Other::Background(colours) => {
                    shows.background = Some(colours[usize::from(dark(look.node))]);
                }
                Other::Opacity(opacity) => shows.opacity = Some(opacity),
                Other::Scale(scale) => shows.scale = Some(scale),
                _ => {}
            }
        }
    }
    stated
}

impl Changes<'_> {
    /// `opacity` gives what the page has as a node's own when nothing plays, and what it has when that is
    /// played. `looks` is what the states of elements change, and `before` what the last frame had. A CSS
    /// pixel has `scale` of the display's. Each of `layers` is the top of a page. `apart` has other boxes with
    /// pages of their own, and how far below its place each is.
    pub fn find(
        &self,
        (scene, nodes): (&Snapshot, impl Iterator<Item = u32>),
        opacity: impl Fn(u32, Option<f32>) -> f32,
        looks: &[Look],
        before: &Turned,
        scale: f32,
        layers: &HashSet<u32>,
        apart: &[(u32, f64)],
    ) -> Turned {
        if self.effect.is_none() && apart.is_empty() {
            return Turned::default();
        }
        let (mut poses, mut played) = (HashMap::new(), vec![]);
        let changed = nodes.filter_map(|node| Some((node, self.effect?(node))));
        for (node, change) in changed {
            if let Some(colour) = change.background {
                played.push(Look::played(node, Other::Background([colour; 2])));
            }
            let rest = opacity(node, None);
            let own = change.opacity;
            let shown = own.map_or(rest, |own| opacity(node, Some(own)));
            // The page shows what a state says at once, unless what plays is on its way there.
            let fades = || looks.iter().any(|look| look.fades() == Some(node));
            if shown != rest || own.is_some() && fades() {
                played.push(Look::played(node, Other::Opacity(shown)));
            }
            let pose = match (change.pose, [change.dx, change.dy]) {
                (Some(pose), _) => {
                    let (x, y, ..) = scene.window_frame(node).unwrap_or_default();
                    let [x, y] = [x, y].map(f64::from);
                    let to = Pose(pose.matrix()).after(Pose::moved([-x, -y]));
                    Some(Pose::moved([x, y]).after(to))
                }
                // The top of a page is faded as a picture of it.
                (None, [0, 0]) => {
                    let fades = shown < 1. && layers.contains(&node);
                    fades.then(|| Pose::moved([0.; 2]))
                }
                (None, by) => Some(Pose::moved(by.map(f64::from))),
            };
            poses.extend(pose.map(|pose| (node, pose)));
        }
        for (node, by) in apart {
            let own = poses.remove(node).unwrap_or(Pose::moved([0.; 2]));
            poses.insert(*node, Pose::moved([0., *by]).after(own));
        }
        played.sort_by_key(|look| look.node);
        let mut upright = HashMap::new();
        for node in poses.keys() {
            let around = std::iter::successors(Some(*node), |node| {
                scene.parent(*node).filter(|_| !layers.contains(node))
            });
            let around: Vec<_> = around.filter(|node| poses.contains_key(node)).collect();
            let mut last = (scale, [0.; 2]);
            for node in around.iter().rev() {
                let pose = poses[node];
                // What only moves with the scroller around it is drawn once.
                let rests = self.rests || before.poses.get(node) == Some(&pose);
                let rests = rests && !apart.iter().any(|(other, _)| other == node);
                last = *upright
                    .entry(*node)
                    .or_insert_with(|| stand(pose, last, rests));
            }
        }
        Turned {
            poses,
            upright,
            played,
        }
    }
}

/// How to draw a box upright in a page that is drawn so itself. At rest the pixels of a box that is not turned
/// are those of the page around it.
fn stand(pose: Pose, (around, by): Upright, rests: bool) -> Upright {
    let scale = around * pose.density(rests) as f32;
    let Pose([a, b, c, d, e, f]) = pose;
    if !rests || [b, c] != [0.; 2] || a != d || a <= 0. {
        return (scale, [0.; 2]);
    }
    let to = [e + f64::from(by[0]), f + f64::from(by[1])];
    let part = to.map(|to| (to * f64::from(around)).rem_euclid(1.) / f64::from(scale));
    (scale, part.map(|part| part as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_that_rests_is_drawn_for_the_pixels_that_show_it() {
        // Half of a box, a third of a pixel to the right, on a display with 1.5 pixels for one of CSS.
        let pose = Pose([0.5, 0., 0., 0.5, 10. / 3., 8.]);
        let (scale, by) = stand(pose, (1.5, [0.; 2]), true);
        assert_eq!(scale, 0.75);
        let back = Pose::moved(by.map(|by| -f64::from(by))).after(Pose::scaled(1. / 0.75));
        let shown = Pose::scaled(1.5).after(pose.after(back));
        assert_eq!(shown.shift(), Some([5, 12]));
        // One that grows is drawn again only at each power of two, and one that is turned is not aligned.
        assert_eq!(stand(pose, (1.5, [0.; 2]), false), (0.75, [0.; 2]));
        let turned = Pose([0., 1., -1., 0., 0.5, 0.]);
        assert_eq!(stand(turned, (1., [0.; 2]), true), (2., [0.; 2]));
    }
}
