//! Which components draw their `children` in a `list` or a `scroll`, and which calls of one lower
//! by the scroller around their `children` (`LLP 1243.002` D4).

use crate::components_admit_sites::{attrs_of, holding, holding_slot_wrappers};
use crate::components_frames::is_scroller;
use contract_syntax::{Attr, Component, Expr, File, Node};
use exact_kernel_style::StyleId;
use std::collections::{BTreeMap, BTreeSet};

/// The components with `children` in a scroller or a sized box, of their own or of a component that
/// they call.
pub(crate) struct Scrolled<'a> {
    scrollers: BTreeSet<&'a str>,
    /// Those whose scroller can be a list with the platform's rows.
    lists: BTreeSet<&'a str>,
    /// Those with `children` in a box that the call sizes.
    sized: BTreeSet<&'a str>,
    /// In a native build, those with `children` in boxes that place an element with a `position`
    /// differently, and those that have such an element.
    repeated: BTreeSet<&'a str>,
    positioned: BTreeSet<&'a str>,
    windows: std::cell::OnceCell<BTreeSet<&'a str>>,
    file: &'a File,
}

impl<'a> Scrolled<'a> {
    pub(crate) fn new(file: &'a File, native: bool) -> Self {
        let components = if native { &file.components[..] } else { &[] };
        let slots = |c: &Component| {
            Node::walk(&c.view)
                .filter(|n| matches!(n, Node::Children { .. }))
                .count()
        };
        let style = |name: &str| style_of(file, name);
        let mut repeated = holding_slot_wrappers(components, |c| slots(c) > 1);
        repeated.retain(|name| {
            let c = components.iter().find(|c| c.name == *name);
            let places = c.map(|c| places(c, components, &style)).unwrap_or_default();
            let mut heights = places.iter().map(|place| place.height);
            let first = heights.next().flatten();
            first.is_none() || !heights.all(|height| height == first)
        });
        let positioned = if repeated.is_empty() {
            BTreeSet::new()
        } else {
            holding(components, |c| {
                Node::walk(&c.view).any(|n| has_position(n, file))
            })
        };
        let components = &file.components;
        let around = |holds: fn(&Component, &str, &[Attr]) -> bool| {
            holding_slot_wrappers(components, |c| {
                Node::walk(&c.view).any(|n| {
                    matches!(n, Node::Element { tag, attrs, children, .. }
                        if holds(c, tag, attrs) && draws(children))
                })
            })
        };
        Self {
            scrollers: around(|_, tag, _| is_scroller(tag)),
            lists: around(|_, tag, attrs| {
                tag == "list" && !attrs.iter().any(|a| a.name == "listStyle")
            }),
            sized: around(|c, _, attrs| crate::scroll_bounds::sized_by_call(c, attrs)),
            repeated,
            positioned,
            windows: std::cell::OnceCell::new(),
            file,
        }
    }

    pub(crate) fn in_sized_box(&self, name: &str) -> bool {
        self.sized.contains(name)
    }

    /// Whether the `children` of `name` can be the platform's rows. A component there stays
    /// inline, as it does in such a list without the call.
    pub(crate) fn in_list(&self, name: &str) -> bool {
        self.lists.contains(name)
    }

    /// Keep nested windows visible to the depth check in collection lowering.
    pub(crate) fn has_window(&self, name: &str) -> bool {
        self.windows
            .get_or_init(|| holding(&self.file.components, |c| Node::walk(&c.view).any(windowed)))
            .contains(name)
    }

    /// Whether the scroller of `name` lowers by these `children`, or they by the scroller: a row
    /// with `delete=`, a `section` that ends the platform's rows, or a virtualized list, which
    /// scrolls with the page only where no box around it scrolls. A native host checks an element
    /// with a `position` by the boxes around it, at the first place of the `children` only.
    pub(crate) fn reads_children(&self, name: &str, children: &[Node]) -> bool {
        let positioned = |n: &Node| match n {
            Node::Use { name, .. } => self.positioned.contains(name.as_str()),
            _ => has_position(n, self.file),
        };
        self.scrollers.contains(name)
            && (children.iter().any(crate::swipe_rows::says)
                || self.in_list(name) && crate::cells::sectioned(children)
                || Node::walk(children).any(windowed)
                || self.repeated.contains(name) && Node::walk(children).any(positioned))
    }
}

fn windowed(n: &Node) -> bool {
    matches!(n, Node::Element { tag, attrs, .. }
        if crate::collection::is_virtual_list(tag, attrs))
}

fn style_of<'a>(file: &'a File, name: &str) -> Option<&'a [Attr]> {
    let style = file.styles.iter().find(|s| s.name == name)?;
    Some(&style.attrs[..])
}

/// Whether `n` has a `position` other than a literal `static`, also from its class. The others are
/// attributes that lower to one.
fn has_position(n: &Node, file: &File) -> bool {
    let style = |name: &str| style_of(file, name);
    let attrs: Vec<_> = attrs_of(n).cloned().collect();
    let class = crate::class::rows(&attrs, &style, &[]).ok().flatten();
    let class = class.into_iter().flat_map(|(_, rows)| rows);
    attrs.iter().cloned().chain(class).any(|a| {
        let name = a.name.rsplit(' ').next();
        matches!(name, Some("multiple" | "toolbarPlacement"))
            || name == Some("position") && !matches!(&a.value, Expr::Str(v, _) if v == "static")
    })
}

/// Whether one lowering of the `children` of `c` fits every scroller that holds them: they are the
/// platform's rows at each place or at none.
pub(crate) fn one_scroller(
    c: &Component,
    components: &[Component],
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    alike(&places(c, components, &|name| styles.get(name).copied()))
}

fn alike(places: &BTreeSet<Place>) -> bool {
    places.iter().all(|place| place.rows) || !places.iter().any(|place| place.rows)
}

/// Whether a native host can read the `children` of `c` at one place. It gives a declaration one
/// inset, from the first place (`Plan::layout_parents`), and checks the rows of a list by the
/// first element there that holds them.
pub(crate) fn one_place(
    c: &Component,
    components: &[Component],
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    let places = places(c, components, &|name| styles.get(name).copied());
    let mut held = BTreeMap::new();
    let mut once = |place: &Place| {
        (place.list).is_none_or(|list| *held.entry(list).or_insert(place.element) == place.element)
    };
    alike(&places) && places.iter().all(&mut once)
}

fn draws(nodes: &[Node]) -> bool {
    Node::walk(nodes).any(|n| matches!(n, Node::Children { .. }))
}

/// What is directly around one `children` of a component.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place<'n> {
    /// The element, or `None` where that is the one around the call.
    tag: Option<&'n str>,
    /// Whether it is a list with the platform's rows.
    pub(crate) rows: bool,
    /// The element itself, and the outermost list around the place.
    element: Option<*const Node>,
    list: Option<*const Node>,
    /// Whether the element has a fixed height, if it is a scroller without a `position`. Such a
    /// scroller contains the absolute children of a shared call.
    height: Option<bool>,
}

/// Each place where `c` draws its `children`, also through a component that it calls.
pub(crate) fn places<'n, 's>(
    c: &'n Component,
    components: &'n [Component],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> BTreeSet<Place<'n>> {
    let mut found = BTreeSet::new();
    let outside = Place {
        tag: None,
        rows: false,
        element: None,
        list: None,
        height: None,
    };
    let calls = &mut vec![c.name.as_str()];
    visit(&c.view, outside, components, style, calls, &mut found);
    found
}

/// The parent that the `children` of a call under `call` lower by. Where the places differ, no
/// element that needs a certain parent fits them all, so it is one that none needs.
pub(crate) fn parent<'n>(places: &BTreeSet<Place<'n>>, call: Option<&'n str>) -> Option<&'n str> {
    let mut tags = places.iter().map(|place| place.tag.or(call));
    let first = tags.next().unwrap_or(call);
    if tags.all(|tag| tag == first) {
        first
    } else {
        Some("view")
    }
}

fn visit<'n, 's>(
    nodes: &'n [Node],
    place: Place<'n>,
    components: &'n [Component],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
    calls: &mut Vec<&'n str>,
    found: &mut BTreeSet<Place<'n>>,
) {
    for node in nodes {
        match node {
            Node::Children { .. } => {
                found.insert(place);
            }
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } if draws(children) => {
                let class = crate::class::rows(attrs, style, &[]).ok().flatten();
                let mut all = class.map_or_else(Vec::new, |(_, rows)| rows);
                all.extend(attrs.iter().cloned());
                let place = Place {
                    tag: Some(tag),
                    rows: crate::cells::rows(tag, &all, children, false),
                    element: Some(node),
                    list: place.list.or((tag == "list").then_some(node)),
                    height: (is_scroller(tag) && !all.iter().any(|a| a.name == "position"))
                        .then(|| {
                            all.iter()
                                .rfind(|a| crate::tags::rows(a).contains(&StyleId::Height))
                        })
                        .and_then(|a| match a.map(|a| &a.value) {
                            None => Some(false),
                            Some(Expr::Number(..)) => Some(true),
                            Some(_) => None,
                        }),
                };
                visit(children, place, components, style, calls, found);
            }
            Node::Element { .. } => {}
            Node::Use { name, children, .. } if draws(children) => {
                let callee = components.iter().find(|c| c.name == *name);
                let Some(callee) = callee.filter(|_| !calls.contains(&name.as_str())) else {
                    continue;
                };
                let mut inner = BTreeSet::new();
                calls.push(name);
                visit(&callee.view, place, components, style, calls, &mut inner);
                calls.pop();
                for place in inner {
                    visit(children, place, components, style, calls, found);
                }
            }
            Node::Use { .. } => {}
            region => {
                for list in region.child_lists() {
                    visit(list, place, components, style, calls, found);
                }
            }
        }
    }
}
