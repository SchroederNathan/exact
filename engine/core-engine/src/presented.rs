//! Pane allocation belongs to the last scene the host accepted (LLP 1212.000 D2).
use super::*;
use exact_core_plan::host_facts::RouteAllocation;
use exact_scene::{Snapshot, Table};

#[derive(Default)]
pub(super) struct Presented {
    roots: Option<Vec<(u32, u64)>>,
    viewport: [f32; 2],
}

impl Presented {
    /// Keep the window size of a published scene. A resize can arrive before its receipt.
    fn observe(&mut self, revision: &Revision, viewport: [f32; 2]) {
        self.viewport = viewport;
        if revision.header.whole != 0
            || !revision.entries.is_empty()
            || revision
                .removals
                .iter()
                .any(|r| r.table == Table::Entry as u32)
        {
            self.roots = None;
        }
    }

    fn visible_roots(scene: &Snapshot) -> Vec<(u32, u64)> {
        let entries = scene.entries();
        let tabbed = entries.iter().any(|(e, _)| e.stack().is_some());
        let mut layers = BTreeMap::<_, Vec<_>>::new();
        let mut first = 0;
        for &(e, _) in entries {
            if e.visit & exact_route::PLACEHOLDER_VISIT_BIT != 0 || (tabbed && e.stack().is_none())
            {
                continue;
            }
            if e.presentation == Presentation::FullScreen as u32 {
                first = first.max(e.modal_group);
            }
            layers.entry(e.modal_group).or_default().push(e);
        }
        let mut result = Vec::new();
        // A sheet blocks the backdrop's input, but leaves its panes visible.
        for (_, layer) in layers.range(first..) {
            let hidden = Snapshot::covered_entry_roots(layer.iter().copied());
            for e in layer.iter().filter(|e| !hidden.contains(&e.node)) {
                result.push((e.node, e.visit));
            }
        }
        result
    }
}

/// Clip in each parent's coordinates. Even a sliver counts, and reports the whole pane width.
fn visible_width(
    scene: &Snapshot,
    node: u32,
    [width, height]: [f32; 2],
    travel: impl Fn(u32) -> [f64; 2],
) -> Option<f32> {
    if width <= 0. || height <= 0. {
        return None;
    }
    let mut at = &scene.item(node)?.node;
    let full = at.width;
    let (mut left, mut top, mut right, mut bottom) =
        (0., 0., f64::from(full), f64::from(at.height));
    loop {
        if scene.display_none(at.node) || left >= right || top >= bottom {
            return None;
        }
        let (x, y) = (f64::from(at.x), f64::from(at.y));
        left += x;
        right += x;
        top += y;
        bottom += y;
        let Some(parent) = scene.parent(at.node) else {
            return (left < width.into() && top < height.into() && right > 0. && bottom > 0.)
                .then_some(full);
        };
        at = &scene.item(parent)?.node;
        if at.flags & exact_scene::flag::SCROLLS != 0 {
            let [dx, dy] = travel(parent);
            left -= dx;
            right -= dx;
            top -= dy;
            bottom -= dy;
        }
        if let Some((clip, _)) = scene.row::<exact_scene::ClipRect>(parent) {
            left = left.max(clip.x.into());
            top = top.max(clip.y.into());
            right = right.min((clip.x + clip.width).into());
            bottom = bottom.min((clip.y + clip.height).into());
        }
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    fn presented(&mut self) -> Option<&mut Presented> {
        self.view.measured.as_mut()?.presented.as_mut()
    }

    pub(super) fn observe_route_allocations(&mut self, revision: &Revision) {
        let viewport = self.window.layout_env().viewport;
        if let Some(sample) = self.presented() {
            sample.observe(revision, viewport);
        }
    }

    /// A list inside a pane can coast without moving the pane. Only a scroll ancestor
    /// changes the area of a visit inside its clip.
    pub(super) fn scrolls_pane(&self, node: u32) -> bool {
        let measured = self.view.measured.as_ref();
        if !DATA || !ROUTES || !measured.is_some_and(|m| m.presented.is_some()) {
            return false;
        }
        let scene = self.view.scene.snapshot();
        scene
            .rows::<exact_scene::Entry>()
            .values()
            .any(|(entry, _)| {
                core::iter::successors(scene.parent(entry.node), |&at| scene.parent(at))
                    .any(|at| at == node)
            })
    }

    /// A fixed layout can cross the window edge without a new scene to acknowledge.
    pub(super) fn resize_presented_panes(&mut self) -> bool {
        if !self.view.scene.based() {
            return false;
        }
        let viewport = self.window.layout_env().viewport;
        let Some(sample) = self.presented() else {
            return false;
        };
        if sample.viewport == viewport {
            return false;
        }
        sample.viewport = viewport;
        self.publish_route_allocations()
    }

    /// The modal dialog on top. A page over the dialog's own page covers the dialog too.
    fn top_dialog(&self, _scene: &Snapshot) -> Option<u32> {
        #[cfg(all(exact_native, not(exact_core_no_std)))]
        return self
            .view
            .dialogs
            .presented
            .iter()
            .rev()
            .copied()
            .find(|&node| _scene.modal_dialog(node) && !_scene.navigation_covered(node));
        #[cfg(not(all(exact_native, not(exact_core_no_std))))]
        None
    }

    /// Measure the scene on screen with its live scroll offsets and open dialogs. While another
    /// scene waits, its receipt measures instead.
    pub(super) fn publish_route_allocations(&mut self) -> bool {
        if self.session.is_none() || !self.view.scene.based() {
            return false;
        }
        let Some(mut sample) = self.presented().map(core::mem::take) else {
            return false;
        };
        let next = self.measure_route_allocations(&mut sample);
        *self.presented().expect("the sample's place") = sample;
        let session = self.session.as_mut().expect("the measured session");
        if let Ok(true) = session.set_presented_visits(next) {
            self.publish_turn(false);
            return true;
        }
        false
    }

    fn measure_route_allocations(&self, sample: &mut Presented) -> Vec<RouteAllocation> {
        let session = self.session.as_ref().expect("the measured session");
        let numbers = &self.view.numbers;
        let travel = |node| {
            numbers
                .id(node)
                .map_or([0.; 2], |id| Self::travel(session, numbers, id))
        };
        let scene = self.view.scene.snapshot();
        let modal = self.top_dialog(&scene);
        let within = |node, dialog| {
            core::iter::successors(Some(node), |&at| scene.parent(at)).any(|at| at == dialog)
        };
        let roots = sample
            .roots
            .get_or_insert_with(|| Presented::visible_roots(&scene));
        let panes = roots.iter().filter_map(|&(node, visit)| {
            Some(RouteAllocation {
                visit,
                interactive: !scene.inert(node) && modal.is_none_or(|top| within(node, top)),
                width: visible_width(&scene, node, sample.viewport, travel)?,
            })
        });
        panes.collect()
    }
}
