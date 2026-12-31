//! What the page paints over the views that show their nodes themselves.
use super::{Clipper, Drawing, Figure, Frame, Read, APART, POSED, SYMBOL, VIEWS};
use std::collections::{BTreeSet, HashMap};

impl Drawing {
    /// Whether a view of its own shows the node, so that the page draws nothing for it.
    pub fn has_own_view(&self) -> bool {
        self.drawn_by_role.is_some() || self.unread.is_some_and(|what| VIEWS.contains(&what))
    }

    /// Whether it is a symbol, which a view shows over what the page draws of the node.
    fn is_symbol(&self) -> bool {
        matches!(self.figure.as_deref(), Some(Figure::Picture(picture)) if picture.kind == SYMBOL)
    }

    fn is_view(&self) -> bool {
        self.has_own_view() || self.is_symbol()
    }

    /// Whether the page draws the box of the node or what is in it.
    fn is_painted(&self) -> bool {
        let has_box = self.paint.is_some() || self.decor.is_some();
        !self.has_own_view() && (has_box || !self.is_symbol() && self.shows())
    }

    /// Whether it has a box or anything in it.
    fn shows(&self) -> bool {
        let has_box = self.paint.is_some() || self.decor.is_some();
        has_box || self.glyphs.is_some() || self.figure.is_some()
    }
}

impl Read {
    /// Gives a node that a view of its own shows, or a symbol, a place in the list with [`APART`] too,
    /// if something is painted over it. That comes after the place, and all else in the same scroller
    /// before. So what is over many such views is together, in one layer over all of them. A view that
    /// is over what is in such a layer can have a place too, as [`Ends`] says.
    pub fn raise(&mut self) {
        self.place(&Views {
            is_view: &Drawing::is_view,
            is_painted: &Drawing::is_painted,
            over_all: false,
            each: false,
        });
    }

    /// As [`Self::raise`], for a host that shows `views`, in order, over all layers. A view in a scroller
    /// comes to be under what is over that scroller, wherever it is at rest, and a part of the page that
    /// moves by itself can come to be over any view before it. In such a part, `each` view has a place, as
    /// what is over the part is not in this list.
    pub fn raise_over_all(&mut self, views: &[u32], each: bool) {
        let is_view = |drawing: &Drawing| views.binary_search(&drawing.node).is_ok();
        self.place(&Views {
            is_view: &is_view,
            is_painted: &|drawing| !is_view(drawing) && drawing.shows(),
            over_all: true,
            each,
        });
    }

    fn place(&mut self, views: &Views) {
        if !self.display.iter().any(views.is_view) {
            return;
        }
        // The scrollers around what is within each clipper, the outermost first, with their ports.
        let mut around: HashMap<u32, Vec<(u32, Frame)>> = HashMap::new();
        for clipper in &self.clippers {
            let within = clipper.within.and_then(|node| around.get(&node));
            let mut scrollers = within.cloned().unwrap_or_default();
            scrollers.extend(clipper.content.map(|_| (clipper.node, clipper.clip)));
            around.insert(clipper.node, scrollers);
        }
        let scrollers = |drawing: &Drawing| {
            let within = drawing.within.and_then(|node| around.get(&node));
            within.map_or(&[][..], Vec::as_slice)
        };
        // Where a drawing can come to be, seen from what is in the same scrollers as `other`.
        let reach = |drawing: &Drawing, other: &Drawing| {
            let shared = scrollers(other);
            let mut own = scrollers(drawing).iter();
            let own = own.find(|scroller| !shared.contains(scroller));
            own.map_or(drawing.rectangle, |(_, port)| *port)
        };
        // Each drawing by its place in the list, and whether this is only the place of its view.
        let mut order = Vec::with_capacity(self.display.len());
        let mut first = 0;
        for list in self.display.chunk_by(|one, next| {
            !is_apart(one) && !is_apart(next) && scrollers(one).last() == scrollers(next).last()
        }) {
            let (levels, mut covered) = levels(list, views);
            if views.over_all {
                let later = &self.display[first + list.len()..];
                let is_under = |nth: &usize| {
                    let view = &list[*nth];
                    let covers = |over: &Drawing| meets(reach(over, view), reach(view, over));
                    let covers = |over| is_apart(over) || (views.is_painted)(over) && covers(over);
                    (views.is_view)(view) && (views.each || later.iter().any(covers))
                };
                covered.extend((0..list.len()).filter(is_under));
            }
            for level in 0..=levels.iter().copied().max().unwrap_or(0) {
                let drawn = (0..list.len()).filter(|nth| levels[*nth] == level);
                order.extend(drawn.map(|nth| (first + nth, false)));
                let views = covered.iter().filter(|nth| levels[**nth] == level);
                order.extend(views.map(|nth| (first + nth, true)));
            }
            first += list.len();
        }
        let mut clippers = self.clippers.iter();
        if !views.over_all && clippers.any(|clipper| clipper.content.is_none()) {
            order = Ends::of(self).add(order);
        }
        if order.len() == self.display.len() {
            return;
        }
        let list = std::mem::take(&mut self.display);
        let faded = |it: &Drawing| it.faded.clone().filter(|_| views.over_all);
        let places = list.iter().map(|it| (it.node, it.within, faded(it)));
        let mut places: Vec<_> = places.collect();
        let mut list: Vec<_> = list.into_iter().map(Some).collect();
        self.display
            .extend(order.into_iter().filter_map(|(nth, is_place)| {
                let (node, within, faded) = &mut places[nth];
                match is_place {
                    true => Some(Drawing::apart(*node, *within, faded.take(), APART)),
                    false => list[nth].take(),
                }
            }));
    }
}

/// What a host shows of the list in views of its own.
struct Views<'a> {
    is_view: &'a dyn Fn(&Drawing) -> bool,
    is_painted: &'a dyn Fn(&Drawing) -> bool,
    over_all: bool,
    each: bool,
}

fn is_apart(drawing: &Drawing) -> bool {
    matches!(drawing.unread, Some(APART | POSED))
}

/// Where a layer over a scroller or a view ends because of the boxes that cut off what is in them. A host
/// puts the layer over the outermost such box around that view, and so over what else is in the box. But it
/// stays in a box that holds the next place in the list. So where the drawings leave such a box, a view in it
/// that is over some of them has a place.
struct Ends<'a> {
    list: &'a [Drawing],
    clippers: HashMap<u32, &'a Clipper>,
    /// The scroller that the layer is in, and the boxes there that cut the view under it, the nearest first.
    scroller: Option<u32>,
    cuts: Vec<u32>,
    /// What is painted in the layer.
    painted: Vec<Frame>,
    /// How many of `cuts` the last drawing is outside of, and the most of those before it.
    outside: usize,
    most: usize,
    /// The last view in the same box, if one there is over what is painted.
    view: Option<usize>,
}

impl<'a> Ends<'a> {
    fn of(read: &'a Read) -> Self {
        let clippers = read.clippers.iter();
        Self {
            list: &read.display,
            clippers: clippers.map(|clipper| (clipper.node, clipper)).collect(),
            scroller: None,
            cuts: vec![],
            painted: vec![],
            outside: 0,
            most: 0,
            view: None,
        }
    }

    /// The scroller that a box is or is in.
    fn scroller(&self, mut node: Option<u32>) -> Option<u32> {
        while let Some(clipper) = node.map(|node| self.clippers[&node]) {
            if clipper.content.is_some() {
                break;
            }
            node = clipper.within;
        }
        node
    }

    /// The boxes in a scroller that cut a drawing, or the scroller there that holds it. None if it is not
    /// in that scroller.
    fn cuts(&self, mut node: Option<u32>, scroller: Option<u32>) -> Option<Vec<u32>> {
        let mut cuts = vec![];
        while node != scroller {
            let clipper = self.clippers[&node?];
            match clipper.content {
                Some(_) => cuts.clear(),
                None => cuts.push(clipper.node),
            }
            node = clipper.within;
        }
        Some(cuts)
    }

    /// How many of the boxes around the view under the layer do not hold what these ones cut.
    fn outside(&self, cuts: Option<&[u32]>) -> usize {
        let holds = |cut: &u32| cuts.is_some_and(|cuts| cuts.contains(cut));
        let nearest = self.cuts.iter().position(holds);
        nearest.unwrap_or(self.cuts.len())
    }

    /// Ends the layer before what is outside of so many of the boxes, if a view needs that.
    fn end(&mut self, outside: usize) -> Option<usize> {
        // What is already in the layer has to stay in the box too.
        let stays = self.outside < self.cuts.len() && self.outside == self.most;
        let view = self.view.filter(|_| stays && outside != self.outside);
        if let Some(view) = view {
            let cuts = self.cuts(self.list[view].within, self.scroller);
            self.start(self.scroller, cuts.unwrap_or_default());
        }
        view
    }

    fn start(&mut self, scroller: Option<u32>, cuts: Vec<u32>) {
        (self.scroller, self.cuts) = (scroller, cuts);
        self.painted.clear();
        (self.outside, self.most, self.view) = (0, 0, None);
    }

    /// The same order with these places. Each has the number of a drawing, and whether it is a place.
    fn add(mut self, order: Vec<(usize, bool)>) -> Vec<(usize, bool)> {
        let mut out = Vec::with_capacity(order.len());
        let mut before: Option<&Drawing> = None;
        for (nth, is_place) in order {
            let drawing = &self.list[nth];
            let scroller = self.scroller(drawing.within);
            if scroller != self.scroller {
                let outside = self.outside(self.cuts(drawing.within, self.scroller).as_deref());
                out.extend(self.end(outside).map(|view| (view, true)));
                // What is before is a scroller in this one, or what this one is over.
                let under = before.and_then(|before| self.cuts(before.within, scroller));
                self.start(scroller, under.unwrap_or_default());
            }
            before = Some(drawing);
            let is_apart = is_place || is_apart(drawing);
            if self.cuts.is_empty() && !is_apart {
                out.push((nth, is_place));
                continue;
            }
            let cuts = self.cuts(drawing.within, scroller).unwrap_or_default();
            let outside = self.outside(Some(&cuts));
            if outside != self.outside || is_apart {
                out.extend(self.end(outside).map(|view| (view, true)));
                let outside = self.outside(Some(&cuts));
                self.view = self.view.filter(|_| outside == self.outside);
                (self.outside, self.most) = (outside, self.most.max(outside));
            }
            out.push((nth, is_place));
            if is_apart {
                self.start(scroller, cuts);
                continue;
            }
            if drawing.is_painted() {
                self.painted.push(drawing.rectangle);
            }
            let covers = |under: &_| meets(*under, drawing.rectangle);
            if drawing.is_view() && (self.view.is_some() || self.painted.iter().any(covers)) {
                self.view = Some(nth);
            }
        }
        out.extend(self.end(usize::MAX).map(|view| (view, true)));
        out
    }
}

fn meets((x, y, width, height): Frame, (left, top, w, h): Frame) -> bool {
    x < left + w && left < x + width && y < top + h && top < y + height
}

/// The views in the list that something is painted over, and for each drawing how many of those are
/// under it and over each other.
fn levels(list: &[Drawing], views: &Views) -> (Vec<usize>, BTreeSet<usize>) {
    let (mut levels, mut covered) = (Vec::with_capacity(list.len()), BTreeSet::new());
    // The views and what is over one, by their upper edges, and the height of the tallest.
    let (mut below, mut tallest) = (BTreeSet::new(), 0);
    for (nth, drawing) in list.iter().enumerate() {
        let (_, y, _, height) = drawing.rectangle;
        let (is_view, paints) = ((views.is_view)(drawing), (views.is_painted)(drawing));
        let mut level = 0;
        if is_view || paints {
            let from = (y.floor() as i32).saturating_sub(tallest);
            let to = (y + height).ceil() as i32;
            for &(_, other) in below.range((from, 0)..(to, 0)) {
                let under: &Drawing = &list[other];
                if !meets(drawing.rectangle, under.rectangle) {
                    continue;
                }
                let covers = paints && (views.is_view)(under);
                if covers {
                    covered.insert(other);
                }
                level = level.max(levels[other] + usize::from(covers));
            }
        }
        levels.push(level);
        if is_view || level > 0 {
            below.insert((y.floor() as i32, nth));
            tallest = tallest.max(height.ceil() as i32 + 1);
        }
    }
    (levels, covered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clipper, Paint, Picture};

    /// A drawing of a node at `y`, of 10 by 10.
    fn at(node: u32, y: f32, change: impl Fn(&mut Drawing)) -> Drawing {
        let mut drawing = Drawing::apart(node, None, None, "");
        (drawing.unread, drawing.rectangle) = (None, (0., y, 10., 10.));
        change(&mut drawing);
        drawing
    }

    fn painted(drawing: &mut Drawing) {
        drawing.paint = Some(Paint::default());
    }

    fn video(drawing: &mut Drawing) {
        drawing.unread = Some(VIEWS[3]);
    }

    fn symbol(drawing: &mut Drawing) {
        drawing.figure = Some(Box::new(Figure::Picture(Picture {
            kind: SYMBOL,
            source: "star".into(),
            fit: 0,
            tint: None,
            stand_in: None,
        })));
    }

    /// The nodes in the order of the list after it was raised. The place of a view is negative.
    fn raised(display: Vec<Drawing>, clippers: Vec<Clipper>) -> Vec<i64> {
        raised_by(display, clippers, Read::raise)
    }

    fn raised_by(
        display: Vec<Drawing>,
        clippers: Vec<Clipper>,
        raise: impl Fn(&mut Read),
    ) -> Vec<i64> {
        let mut read = Read {
            revision: 0,
            accessibility: vec![],
            display,
            clippers,
            covered: vec![],
            layers: vec![],
            hidden: vec![],
            owned: vec![],
        };
        raise(&mut read);
        let place = |drawing: &Drawing| match drawing.unread {
            Some(APART) => -i64::from(drawing.node),
            _ => drawing.node.into(),
        };
        read.display.iter().map(place).collect()
    }

    #[test]
    fn what_is_over_views_is_together_after_all_of_them() {
        let list = vec![
            at(1, 0., |ground| {
                painted(ground);
                ground.rectangle.3 = 100.;
            }),
            at(2, 0., video),
            at(3, 5., painted),
            at(4, 20., painted),
            at(5, 40., symbol),
            at(6, 45., painted),
            at(7, 60., symbol),
        ];
        // Nothing is over 7, and 4 is over none.
        assert_eq!(raised(list, vec![]), [1, 2, 4, 5, 7, -2, -5, 3, 6]);
    }

    #[test]
    fn a_page_with_nothing_over_a_view_stays_as_it_is() {
        let list = vec![at(1, 0., painted), at(2, 0., symbol), at(3, 10., painted)];
        assert_eq!(raised(list, vec![]), [1, 2, 3]);
    }

    #[test]
    fn a_view_over_what_is_over_another_has_the_next_layer_over_it() {
        let list = vec![
            at(1, 0., video),
            at(2, 5., painted),
            at(3, 8., symbol),
            at(4, 12., painted),
        ];
        assert_eq!(raised(list, vec![]), [1, -1, 2, 3, -3, 4]);
    }

    #[test]
    fn what_a_scroller_holds_stays_together() {
        let clipper = |node, content| Clipper {
            node,
            within: None,
            clip: (0., 0., 100., 100.),
            content,
        };
        let within = |node| {
            move |drawing: &mut Drawing| {
                painted(drawing);
                drawing.within = Some(node);
            }
        };
        let list = vec![
            at(1, 0., |drawing| {
                symbol(drawing);
                drawing.within = Some(10);
            }),
            at(2, 0., within(10)),
            at(3, 20., within(10)),
            at(4, 0., within(11)),
            at(5, 0., painted),
        ];
        // The box 11 only clips, and what is over the scroller is over the symbol too.
        let clippers = vec![clipper(10, Some((100., 200.))), clipper(11, None)];
        assert_eq!(raised(list, clippers), [1, 3, -1, 2, 4, 5]);
    }

    #[test]
    fn what_is_over_a_scroller_ends_with_the_views_in_the_box_that_cuts_that() {
        let clipper = |node, within, content| Clipper {
            node,
            within,
            clip: (0., 0., 100., 100.),
            content,
        };
        let list = |cut: Option<u32>, y| {
            let inside = |change: fn(&mut Drawing), within| {
                move |drawing: &mut Drawing| {
                    change(drawing);
                    drawing.within = within;
                }
            };
            vec![
                at(1, 0., inside(painted, Some(10))),
                at(2, 0., inside(painted, cut)),
                at(3, y, inside(video, cut)),
                at(4, 20., inside(video, cut)),
                at(5, 40., inside(painted, cut)),
                at(6, 60., painted),
            ]
        };
        let scroller = |within| clipper(10, within, Some((100., 200.)));
        let cut = vec![clipper(11, None, None), scroller(Some(11))];
        // What is outside of the box is in the next layer, over the views.
        assert_eq!(
            raised(list(Some(11), 5.), cut.clone()),
            [1, 2, 3, 4, 5, -4, 6]
        );
        // Nothing in the layer is under a view.
        assert_eq!(raised(list(Some(11), 12.), cut.clone()), [1, 2, 3, 4, 5, 6]);
        // The views are not in the box, or it does not cut the scroller.
        assert_eq!(raised(list(None, 5.), cut), [1, 2, 3, 4, 5, 6]);
        let beside = vec![clipper(11, None, None), scroller(None)];
        assert_eq!(raised(list(Some(11), 5.), beside), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn a_view_over_all_layers_has_a_place_under_what_a_scroll_brings_over_it() {
        let scroller = Clipper {
            node: 10,
            within: None,
            clip: (0., 0., 10., 50.),
            content: Some((10., 200.)),
        };
        let inside = |change: fn(&mut Drawing)| {
            move |drawing: &mut Drawing| {
                change(drawing);
                drawing.within = Some(10);
            }
        };
        let raise = |read: &mut Read| read.raise_over_all(&[2, 4, 6], false);
        // The head 5 is where 2 and 4 scroll to, and nothing comes over 6.
        let list = |foot: fn(&mut Drawing)| {
            vec![
                at(1, 0., inside(painted)),
                at(2, 20., inside(|_| ())),
                at(3, 40., inside(painted)),
                at(4, 90., inside(|_| ())),
                at(5, 0., painted),
                at(6, 60., |_| ()),
                at(7, 70., foot),
            ]
        };
        let still = raised_by(list(painted), vec![scroller], raise);
        assert_eq!(still, [1, 2, 3, 4, -2, -4, 5, 6, 7]);
        // One that moves by itself comes over any.
        let moves = |drawing: &mut Drawing| drawing.unread = Some(POSED);
        let moving = raised_by(list(moves), vec![scroller], raise);
        assert_eq!(moving, [1, 2, 3, 4, -2, -4, 5, 6, -6, 7]);
        // What is over a part that moves is not in its list.
        let part = raised_by(vec![at(2, 0., |_| ())], vec![], |read| {
            read.raise_over_all(&[2], true);
        });
        assert_eq!(part, [2, -2]);
    }
}
