//! The buttons that `aria-actions` names, as actions that a screen reader finds on the element
//! (LLP 1114.008).
use super::*;
use gtk4::{gio, subclass::prelude::ActionGroupImpl};

/// Each shown element that has actions, with the buttons it names and what they are called.
pub(super) type Actions = Vec<(Target, Vec<(Target, String)>)>;

pub(super) fn read(surface: &backend::Surface<'_>, controls: &[Control], modal: bool) -> Actions {
    let shown = controls.iter().map(|c| c.target.node);
    let named = (surface.view.companion).access_actions(surface.engine, shown);
    let places: HashMap<_, _> = controls.iter().map(|c| (c.target.node, c)).collect();
    let button = |node: &u32| {
        // What a dialog covers keeps its widget.
        let c = places.get(node).filter(|c| !c.hidden && c.modal == modal)?;
        let name = if c.name.is_empty() { &c.title } else { &c.name };
        (!name.trim().is_empty()).then(|| (c.target, name.trim().to_owned()))
    };
    let offers = |(owner, buttons): (u32, Vec<u32>)| {
        Some((
            places.get(&owner)?.target,
            buttons.iter().filter_map(&button).collect(),
        ))
    };
    named.into_iter().filter_map(offers).collect()
}

/// The actions that widgets have now. A widget can go to another element, so its own come off first.
#[derive(Default)]
pub(super) struct Offered(HashMap<Target, Held>);

/// A button and the name that its action has.
type Named = (glib::WeakRef<Button>, String);

struct Held {
    widget: glib::WeakRef<Widget>,
    buttons: Vec<Named>,
    groups: Vec<(String, Buttons)>,
}

impl Offered {
    pub fn show(&mut self, next: Actions, widgets: &Widgets) {
        let mut old = std::mem::take(&mut self.0);
        let mut fresh = Vec::new();
        for (owner, buttons) in next {
            let Some(native) = widgets.get(&owner) else {
                continue;
            };
            let widget = native::spoken(&native.widget).downgrade();
            let button = |(target, name)| {
                let button = widgets.get(&target)?.widget.downcast_ref::<Button>()?;
                Some((button.downgrade(), name))
            };
            let buttons: Vec<Named> = buttons.into_iter().filter_map(&button).collect();
            match old.remove(&owner) {
                Some(held) if held.is(&widget, &buttons) => {
                    self.0.insert(owner, held);
                }
                held => {
                    held.iter().for_each(Held::withdraw);
                    fresh.push((owner, widget, buttons));
                }
            }
        }
        old.values().for_each(Held::withdraw);
        for (owner, widget, buttons) in fresh {
            let groups = offer(&widget.upgrade().unwrap(), &buttons);
            let held = Held {
                widget,
                buttons,
                groups,
            };
            self.0.insert(owner, held);
        }
    }
}

impl Held {
    fn is(&self, widget: &glib::WeakRef<Widget>, buttons: &[Named]) -> bool {
        let pairs = || self.buttons.iter().zip(buttons);
        self.widget.upgrade() == widget.upgrade()
            && self.buttons.len() == buttons.len()
            && pairs().all(|((a, name), (b, next))| name == next && a.upgrade() == b.upgrade())
    }

    fn withdraw(&self) {
        if let Some(widget) = self.widget.upgrade() {
            for (prefix, _) in &self.groups {
                widget.insert_action_group(prefix, None::<&gio::ActionGroup>);
            }
        }
    }
}

/// GTK gives AT-SPI the full name of each action of a widget, as `prefix.name`. Dividing the
/// button's own name at its first dot keeps it whole. A name without a dot gets one at its end, where
/// a screen reader passes over it.
fn offer(widget: &Widget, buttons: &[Named]) -> Vec<(String, Buttons)> {
    let mut groups: Vec<(String, Vec<Named>)> = Vec::new();
    for (button, name) in buttons {
        let (prefix, rest) = name.split_once('.').unwrap_or((name, ""));
        let at = groups.iter().position(|(held, _)| held == prefix);
        let at = at.unwrap_or_else(|| {
            groups.push((prefix.to_owned(), Vec::new()));
            groups.len() - 1
        });
        let mut rest = rest.to_owned();
        // Two buttons of one name are two actions.
        while groups[at].1.iter().any(|(_, held)| *held == rest) {
            rest.push('.');
        }
        groups[at].1.push((button.clone(), rest));
    }
    let insert = |(prefix, buttons): (String, _)| {
        let group: Buttons = glib::Object::new();
        let _ = group.imp().0.set(buttons);
        widget.insert_action_group(&prefix, Some(&group));
        (prefix, group)
    };
    groups.into_iter().map(insert).collect()
}

glib::wrapper! {
    /// Actions that press buttons. GTK leaves out those that are not enabled each time a screen
    /// reader asks.
    struct Buttons(ObjectSubclass<ButtonsData>) @implements gio::ActionGroup;
}

#[derive(Default)]
struct ButtonsData(std::cell::OnceCell<Vec<Named>>);

#[glib::object_subclass]
impl ObjectSubclass for ButtonsData {
    const NAME: &'static str = "ExactElementActions";
    type Type = Buttons;
    type Interfaces = (gio::ActionGroup,);
}

impl ObjectImpl for ButtonsData {}

impl ButtonsData {
    fn button(&self, name: &str) -> Option<Button> {
        let (button, _) = self.0.get()?.iter().find(|(_, held)| held == name)?;
        let shown =
            |b: &Button| b.is_sensitive() && b.is_mapped() && !native::concealed(b.upcast_ref());
        button.upgrade().filter(shown)
    }
}

impl ActionGroupImpl for ButtonsData {
    fn list_actions(&self) -> Vec<String> {
        let all = self.0.get().into_iter().flatten();
        all.map(|(_, name)| name.clone()).collect()
    }

    fn query_action(
        &self,
        name: &str,
    ) -> Option<(
        bool,
        Option<glib::VariantType>,
        Option<glib::VariantType>,
        Option<glib::Variant>,
        Option<glib::Variant>,
    )> {
        let known = self.0.get()?.iter().any(|(_, held)| held == name);
        known.then(|| (self.button(name).is_some(), None, None, None, None))
    }

    fn activate_action(&self, name: &str, _: Option<&glib::Variant>) {
        if let Some(button) = self.button(name) {
            button.emit_clicked();
        }
    }
}

#[cfg(test)]
impl Offered {
    /// The names that GTK gives AT-SPI for this widget now.
    pub fn names(&self, widget: &Widget) -> Vec<String> {
        let mine = |held: &&Held| held.widget.upgrade().as_ref() == Some(widget);
        let shown = |(prefix, group): &(String, Buttons)| {
            let names = group.list_actions().into_iter();
            let shown = names.filter(|name| group.is_action_enabled(name));
            shown
                .map(|name| format!("{prefix}.{name}"))
                .collect::<Vec<_>>()
        };
        let groups = self.0.values().filter(mine).flat_map(|held| &held.groups);
        groups.flat_map(shown).collect()
    }
}
