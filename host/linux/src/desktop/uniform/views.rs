//! The widgets that the stage shows between what the page has before them and what it has after them: a
//! video and a canvas, whose boxes the page draws, and a control of GTK's that something is over.
use super::*;
use graphene::Point;

/// Whether this control is one.
pub(super) fn shows(c: &Control) -> bool {
    match c.kind {
        #[cfg(feature = "videos")]
        Kind::Video => c.video.is_some(),
        #[cfg(feature = "surfaces")]
        Kind::Canvas => c.drawn.is_some(),
        _ => false,
    }
}

/// Such a control, as the worker knows it.
pub(super) struct View {
    pub node: u32,
    /// The dialog or popover that it is in.
    pub within: Option<u32>,
    /// Where the page has it or, if it is covered, the widget around it.
    pub at: [f32; 2],
    /// Whether it is one that GTK draws, and that something is over.
    pub covered: bool,
}

/// The class of a control of GTK's that its stage paints, and not the widget around it.
const COVERED: &str = "exact-covered";

/// The widgets that a stage shows, by their nodes.
#[derive(Default)]
pub(super) struct Views(HashMap<u32, (glib::WeakRef<Widget>, [f32; 2])>);

impl Views {
    /// Takes those that a new scene has. One that is gone stays while its widget plays an exit.
    pub fn take(
        &mut self,
        views: impl Iterator<Item = View>,
        widget: impl Fn(u32) -> Option<Widget>,
    ) {
        let mut before: Vec<Widget> = self.covered().collect();
        self.0.retain(|_, (widget, _)| {
            let widget = widget.upgrade();
            widget.is_some_and(|it| it.root().is_some() && !it.has_css_class(COVERED))
        });
        for view in views {
            let Some(widget) = widget(view.node) else {
                continue;
            };
            if view.covered {
                widget.add_css_class(COVERED);
                before.retain(|it| *it != widget);
            }
            self.0.insert(view.node, (widget.downgrade(), view.at));
        }
        for widget in before {
            widget.remove_css_class(COVERED);
        }
    }

    /// Those of GTK's.
    pub fn covered(&self) -> impl Iterator<Item = Widget> + '_ {
        let widgets = self.0.values().filter_map(|(widget, _)| widget.upgrade());
        widgets.filter(|widget| widget.has_css_class(COVERED))
    }

    /// Shows the picture of a node, if it is one of them.
    pub fn show(&self, snapshot: &gtk4::Snapshot, node: u32) {
        let Some((widget, [left, top])) = self.0.get(&node) else {
            return;
        };
        let Some(widget) = widget.upgrade().filter(|widget| widget.is_mapped()) else {
            return;
        };
        snapshot.save();
        snapshot.translate(&Point::new(*left, *top));
        #[cfg(feature = "videos")]
        if let Some(video) = widget.downcast_ref::<video::View>() {
            video.paint(snapshot);
        }
        #[cfg(feature = "surfaces")]
        if let Some(canvas) = widget.downcast_ref::<surface::View>() {
            canvas.paint(snapshot);
        }
        if let Some(around) = widget.parent().filter(|_| widget.has_css_class(COVERED)) {
            around.snapshot_child(&widget, snapshot);
        }
        snapshot.restore();
    }
}

glib::wrapper! {
    /// A container whose stage can paint what is in it.
    pub(in crate::desktop) struct Board(ObjectSubclass<BoardData>)
        @extends Fixed, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(in crate::desktop) struct BoardData;

#[glib::object_subclass]
impl ObjectSubclass for BoardData {
    const NAME: &'static str = "ExactUniformBoard";
    type Type = Board;
    type ParentType = Fixed;
}
impl ObjectImpl for BoardData {}
impl FixedImpl for BoardData {}
impl WidgetImpl for BoardData {
    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        paint_others(&*self.obj(), snapshot);
    }
}

/// Paints what is in a container, without what its stage paints.
pub(in crate::desktop) fn paint_others(around: &impl IsA<Widget>, snapshot: &gtk4::Snapshot) {
    let mut next = around.first_child();
    while let Some(child) = next {
        if !child.has_css_class(COVERED) {
            around.snapshot_child(&child, snapshot);
        }
        next = child.next_sibling();
    }
}

/// The stage that this widget is over.
pub(super) fn stage(widget: &Widget) -> Option<Stage> {
    let mut around = std::iter::successors(widget.parent(), |widget| widget.parent());
    around.find_map(|widget| widget.first_child()?.downcast().ok())
}

/// Shows the new picture of such a widget.
#[cfg(any(feature = "videos", feature = "surfaces"))]
pub(in crate::desktop) fn redraw(widget: &impl IsA<Widget>) {
    stage(widget.upcast_ref())
        .iter()
        .for_each(Stage::queue_draw);
}
