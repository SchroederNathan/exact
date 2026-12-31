use crate::{PaintOrder, Side};
use std::collections::BTreeMap;

type Frames = BTreeMap<String, [f64; 4]>;

/// What places a box in the window.
#[derive(Clone, Copy, PartialEq)]
pub enum Stand {
    /// Its parent, with its scroll and its transform.
    Parent,
    /// The layout alone. No scroll or transform around a box in the top layer moves it.
    Layout,
    /// The host, which shows its top left corner at this point of the window.
    Host([f64; 2]),
}

/// What the engine knows of a mounted node beside its scene rows.
pub struct Mounted<K> {
    pub key: K,
    pub parent: Option<K>,
    pub name: Option<String>,
    /// How far the content has scrolled.
    pub travel: [f64; 2],
    pub stand: Stand,
    /// The transform of the box, for a host that has no row of it.
    #[cfg(not(any(exact_native, exact_core_product)))]
    pub pose: Option<[f64; 6]>,
}

impl PaintOrder {
    /// Whether the box stays in place while the box that draws it scrolls.
    pub fn pinned(&self) -> bool {
        self.policy & 2 != 0
    }
}

impl crate::Tables {
    /// Project layout and transformed frames in scene order. `page` is how far the window has
    /// scrolled the roots. Without `LAYERS`, every box stands in its parent.
    pub fn action_frames<const LAYERS: bool, K: Copy + Eq>(
        &self,
        page: [f64; 2],
        mut read: impl FnMut(&crate::Node) -> Option<Mounted<K>>,
    ) -> (Frames, Frames) {
        struct Parent<K> {
            last: u32,
            key: K,
            origin: [f64; 2],
            flat: [f64; 2],
            map: Option<Placement>,
        }
        let mut parents: Vec<Parent<K>> = Vec::new();
        let mut layout = Frames::new();
        let mut transformed = Frames::new();
        for item in &self.items {
            let node = &item.node;
            // Items are in preorder. Retire each parent as we enter its last child,
            // even when that child has since unmounted and the read fails.
            let done = parents.pop_if(|p| p.last == node.node);
            let Some(mounted) = read(node) else {
                continue;
            };
            let Mounted { key, parent, name, travel: [across, down], mut stand, .. } = mounted;
            let name = name.filter(|id| !id.is_empty());
            // Only a named node has a frame, and only a parent places others.
            if name.is_none() && item.children.is_empty() {
                continue;
            }
            let above = done.as_ref().or_else(|| parents.last()).filter(|p| Some(p.key) == parent);
            let [mut px, mut py] = above.map_or([-page[0], -page[1]], |p| p.origin);
            let mut ancestor = above.and_then(|p| p.map);
            let flat = above.map_or([0.; 2], |p| p.flat);
            let [dx, dy, width, height] = [node.x, node.y, node.width, node.height].map(f64::from);
            if LAYERS {
                let order = PaintOrder::of(&self.sides).get(&u64::from(node.node));
                if stand == Stand::Parent && order.is_some_and(|(row, _)| row.pinned()) {
                    stand = Stand::Layout;
                }
                if stand != Stand::Parent {
                    ancestor = None;
                    [px, py] = flat;
                }
                if let Stand::Host([x, y]) = stand {
                    [px, py] = [x - dx, y - dy];
                }
            }
            let (x, y) = (px + dx, py + dy);
            let mut placement = match stand {
                Stand::Host(at) => self.sides.shown(node, at),
                _ => self.sides.placement(ancestor, node, [x, y]),
            };
            #[cfg(not(any(exact_native, exact_core_product)))]
            if let Some(pose) = mounted.pose.filter(|_| !matches!(stand, Stand::Host(_))) {
                placement.get_or_insert_with(|| Placement::at(x, y)).pose(pose);
            }
            if let Some(id) = name {
                let rect = [x, y, width, height];
                match placement.map(|map| map.frame(width, height)) {
                    Some(bounds) if bounds != rect => {
                        transformed.insert(id.clone(), bounds);
                    }
                    _ => {
                        transformed.remove(&id);
                    }
                }
                layout.insert(id, rect);
            }
            // Only descendants travel with the document, in the port's own axes.
            if let Some(&last) = item.children.last() {
                if let Some(map) = &mut placement {
                    map.shift(-across, -down);
                }
                parents.push(Parent {
                    last,
                    key,
                    origin: [x - across, y - down],
                    flat: [flat[0] + dx, flat[1] + dy],
                    map: placement,
                });
            }
        }
        (layout, transformed)
    }
}

impl crate::Snapshot {
    /// Undo the displayed placement, including each ancestor's scroll in its own axes.
    pub fn press_offset(
        &self,
        node: u32,
        [x, y]: [f64; 2],
        mut travel: impl FnMut(u32) -> [f64; 2],
    ) -> Option<[f64; 2]> {
        let path: Vec<_> = std::iter::successors(Some(node), |&n| self.parent(n)).collect();
        let mut map = Placement::at(0., 0.);
        for id in path.into_iter().rev() {
            let item = &self.item(id)?.node;
            map = self.sides.placement(Some(map), item, [0.; 2])?;
            if id != node && item.flags & crate::flag::SCROLLS != 0 {
                let [dx, dy] = travel(id);
                map.shift(-dx, -dy);
            }
        }
        let [x, y] = map.within([x, y]);
        let [left, top] = self.padding_edge(node);
        let offset = [x - left, y - top];
        offset.iter().all(|n| n.is_finite()).then_some(offset)
    }

    /// Android clips children at the padding edge, including its rounded corners.
    fn outside_clip(&self, node: &crate::Node, [x, y]: [f64; 2]) -> bool {
        let Some((clip, _)) = self.row::<crate::ClipRect>(node.node) else {
            return false;
        };
        let [left, top, w, h] = [clip.x, clip.y, clip.width, clip.height].map(f64::from);
        let (u, v) = (x - left, y - top);
        if u < 0. || v < 0. || u > w || v > h {
            return true;
        }
        let Some((p, _)) = self.row::<crate::Paint>(node.node) else {
            return false;
        };
        let [tlx, tly, trx, try_, brx, bry, blx, bly] = [
            p.top_left_x,
            p.top_left_y,
            p.top_right_x,
            p.top_right_y,
            p.bottom_right_x,
            p.bottom_right_y,
            p.bottom_left_x,
            p.bottom_left_y,
        ]
        .map(f64::from);
        let scale = 1_f64
            .min(f64::from(node.width) / (tlx + trx).max(blx + brx))
            .min(f64::from(node.height) / (tly + bly).max(try_ + bry));
        let corner = |x: f64, y: f64, rx: f64, ry: f64, bx: f32, by: f32| {
            let (rx, ry) = (rx * scale - f64::from(bx), ry * scale - f64::from(by));
            let square = |n: f64| n * n;
            x < rx && y < ry && square(1. - x / rx) + square(1. - y / ry) > 1.
        };
        corner(u, v, tlx, tly, p.left, p.top)
            || corner(w - u, v, trx, try_, p.right, p.top)
            || corner(w - u, h - v, brx, bry, p.right, p.bottom)
            || corner(u, h - v, blx, bly, p.left, p.bottom)
    }

    /// The innermost element at a point of the border box of `node`. `hears` is whether an
    /// element takes the pointer.
    pub fn innermost(
        &self,
        node: u32,
        point: [f64; 2],
        travel: impl FnMut(u32) -> [f64; 2],
        hears: impl Fn(u32) -> bool,
    ) -> u32 {
        self.hit_box::<false>(
            node,
            point,
            travel,
            hears,
            #[cfg(not(any(exact_native, exact_core_product)))]
            |_| None,
        )
    }

    /// A canvas pointer can leave its listener before capture and follows visible content.
    /// A host without transform rows supplies each child's pose.
    pub fn hit_box<const CANVAS_POINTER: bool>(
        &self,
        node: u32,
        mut point: [f64; 2],
        mut travel: impl FnMut(u32) -> [f64; 2],
        hears: impl Fn(u32) -> bool,
        #[cfg(not(any(exact_native, exact_core_product)))] pose: impl Fn(
            &crate::Node,
        ) -> Option<[f64; 6]>,
    ) -> u32 {
        let mut at = node;
        // A mouse can enter a sibling while the original box still hears the drag.
        if CANVAS_POINTER {
            loop {
                let Some(parent) = self.parent(at) else { break };
                let Some(item) = self.item(at) else { break };
                let n = &item.node;
                if (0.0..n.width.into()).contains(&point[0])
                    && (0.0..n.height.into()).contains(&point[1])
                {
                    break;
                }
                let Some(mut map) = self.sides.placement(Some(Placement::at(0., 0.)), n, [0.; 2])
                else {
                    break;
                };
                map.shift(point[0], point[1]);
                point = map.origin;
                at = parent;
                if self.item(at).is_some_and(|p| p.node.flags & crate::flag::SCROLLS != 0) {
                    let [dx, dy] = travel(at);
                    point = [point[0] - dx, point[1] - dy];
                }
            }
        }
        while let Some(item) = self.item(at) {
            if CANVAS_POINTER && self.outside_clip(&item.node, point) {
                break;
            }
            if item.node.flags & crate::flag::SCROLLS != 0 {
                let [dx, dy] = travel(at);
                point = [point[0] + dx, point[1] + dy];
            }
            let under = item.children.iter().filter_map(|&child| {
                let node = &self.item(child)?.node;
                #[allow(unused_mut)]
                let mut map = self.sides.placement(Some(Placement::at(0., 0.)), node, [0.; 2])?;
                #[cfg(not(any(exact_native, exact_core_product)))]
                if let Some(pose) = pose(node) {
                    map.pose(pose);
                }
                let local @ [x, y] = map.within(point);
                let inside =
                    (0.0..node.width.into()).contains(&x) && (0.0..node.height.into()).contains(&y);
                (inside && hears(child)).then_some((child, local))
            });
            // Of two at the same rank, the later one is in front.
            let Some(next) = under.max_by_key(|&(child, _)| self.paint_rank(child)) else {
                break;
            };
            (at, point) = next;
        }
        at
    }
}

/// Keep the local axes until the reader asks for a bounding box. Taking
/// bounds at each ancestor would inflate a child under opposite rotations.
#[derive(Clone, Copy)]
pub struct Placement {
    pub(crate) origin: [f64; 2],
    axes: [f64; 4],
}

impl Placement {
    pub(crate) fn at(x: f64, y: f64) -> Self {
        Self { origin: [x, y], axes: [1., 0., 0., 1.] }
    }

    fn vector(&self, x: f64, y: f64) -> [f64; 2] {
        let [a, b, c, d] = self.axes;
        [a * x + c * y, b * x + d * y]
    }

    /// The place of a point in the axes of this placement.
    pub(crate) fn within(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d] = self.axes;
        let det = a * d - b * c;
        let [ox, oy] = self.origin;
        let (u, v) = (x - ox, y - oy);
        [(u * d - v * c) / det, (v * a - u * b) / det]
    }

    pub fn shift(&mut self, x: f64, y: f64) {
        let [dx, dy] = self.vector(x, y);
        self.origin[0] += dx;
        self.origin[1] += dy;
    }

    /// Apply an affine `[a, b, c, d, x, y]` in the axes of this placement.
    #[cfg(not(any(exact_native, exact_core_product)))]
    pub(crate) fn pose(&mut self, [a, b, c, d, x, y]: [f64; 6]) {
        self.shift(x, y);
        let ([a, b], [c, d]) = (self.vector(a, b), self.vector(c, d));
        self.axes = [a, b, c, d];
    }

    #[cfg(exact_native)]
    fn transform(&mut self, row: &crate::Transform, width: f64, height: f64) {
        let tx = f64::from(row.tx) + f64::from(row.tx_pct) * 0.01 * width;
        let ty = f64::from(row.ty) + f64::from(row.ty_pct) * 0.01 * height;
        self.shift(tx, ty);
        if row.angle == 0. && [row.scale, row.scale_y] == [1.; 2] {
            return;
        }
        // The published translation already includes any noncentral scale pivot.
        let half = self.vector(width / 2., height / 2.);
        if row.angle != 0. {
            // Project the axis rotation onto the layer plane.
            let axis = [row.axis_x, row.axis_y, row.axis_z].map(f64::from);
            let length = axis.iter().map(|n| n * n).sum::<f64>().sqrt();
            let [x, y, z] = axis.map(|n| n / length);
            let (sin, cos) = (f64::from(row.angle) % 360.).to_radians().sin_cos();
            let k = 1. - cos;
            let [a, b] = self.vector(cos + k * x * x, k * x * y + sin * z);
            let [c, d] = self.vector(k * x * y - sin * z, cos + k * y * y);
            self.axes = [a, b, c, d];
        }
        let [a, b, c, d] = self.axes;
        let [x, y] = [row.scale, row.scale_y].map(f64::from);
        self.axes = [x * a, x * b, y * c, y * d];
        let next = self.vector(width / 2., height / 2.);
        self.origin[0] += half[0] - next[0];
        self.origin[1] += half[1] - next[1];
    }

    pub fn frame(&self, width: f64, height: f64) -> [f64; 4] {
        let [a, b, c, d] = self.axes;
        let (ax, ay) = (a * width, b * width);
        let (bx, by) = (c * height, d * height);
        [
            self.origin[0] + ax.min(0.) + bx.min(0.),
            self.origin[1] + ay.min(0.) + by.min(0.),
            ax.abs() + bx.abs(),
            ay.abs() + by.abs(),
        ]
    }
}

impl crate::Sides {
    /// The turn and scale of a layer whose top left corner the host shows at a point. The host
    /// leaves out its `translate`.
    pub(crate) fn shown(&self, _node: &crate::Node, _at: [f64; 2]) -> Option<Placement> {
        #[cfg(exact_native)]
        if let Some((row, _)) = self.transforms.get(&u64::from(_node.node)) {
            if row.angle != 0. || [row.scale, row.scale_y] != [1.; 2] {
                let row =
                    crate::Transform { tx: 0., ty: 0., tx_pct: 0., ty_pct: 0., ..row.clone() };
                let mut map = Placement::at(_at[0], _at[1]);
                map.transform(&row, _node.width.into(), _node.height.into());
                return Some(map);
            }
        }
        None
    }

    /// Compose a mounted node with its parent's transformed axes. The caller
    /// supplies the layout origin, including scroll travel up to this node.
    pub fn placement(
        &self,
        mut placement: Option<Placement>,
        node: &crate::Node,
        [x, y]: [f64; 2],
    ) -> Option<Placement> {
        let [dx, dy] = [node.x, node.y].map(f64::from);
        #[cfg(exact_native)]
        let [width, height] = [node.width, node.height].map(f64::from);
        #[cfg(not(exact_native))]
        let _ = (x, y);

        if let Some(map) = &mut placement {
            map.shift(dx, dy);
        }
        #[cfg(exact_native)]
        if let Some((transform, _)) = self.transforms.get(&u64::from(node.node)) {
            // A row can carry just the transition policy.
            if [transform.scale, transform.scale_y] != [1.; 2]
                || transform.angle != 0.
                || [transform.tx, transform.ty, transform.tx_pct, transform.ty_pct] != [0.; 4]
            {
                placement
                    .get_or_insert_with(|| Placement::at(x, y))
                    .transform(transform, width, height);
            }
        }
        placement
    }
}
