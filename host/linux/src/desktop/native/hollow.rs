//! A box that is hidden around something that still shows.
use super::*;

/// Whether the player hides this widget or a box around it now. It takes `can-focus` away for that
/// time.
pub(in crate::desktop) fn concealed(widget: &Widget) -> bool {
    let mut around = std::iter::successors(Some(widget.clone()), |w| w.parent());
    around.any(|w| !w.can_focus())
}

/// Whether this box can stay for what it holds while it is hidden itself.
pub(in crate::desktop) fn hollows(widget: &Widget) -> bool {
    widget.is::<Group>()
}

/// Take what the box draws over its style and its place under the pointer, or give them back.
pub(in crate::desktop) fn hollow(widget: &Widget, on: bool) {
    if let Some(group) = widget.downcast_ref::<Group>() {
        group.imp().hollow.set(on);
        group.queue_draw();
    }
}

/// Whether the box shows nothing itself.
pub(in crate::desktop) fn hollowed(widget: &Widget) -> bool {
    let group = widget.downcast_ref::<Group>();
    group.is_some_and(|group| group.imp().hollow.get())
}

/// Give a box this name, and take the focus from it or give it back.
pub(in crate::desktop) fn take_name(widget: &Widget, on: bool, name: &str, focusable: bool) {
    if focusable {
        widget.set_focusable(!on);
    }
    content::set_name(widget.upcast_ref(), name);
}
