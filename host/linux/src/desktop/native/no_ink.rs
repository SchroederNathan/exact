//! A window built without `field-decorations` opens no app with `decorations`, so it links nothing
//! that paints them.
use super::*;

#[derive(Default)]
pub(super) struct Shown;

/// Made only where a field `differs`, which none does here.
#[allow(dead_code)]
pub(super) enum Editor<'a> {
    Area(&'a gtk4::TextBuffer),
    Entry(&'a Entry),
}

impl Shown {
    pub fn any(&self, _: &Control) -> bool {
        false
    }

    pub fn differs(&self, _: &Control) -> bool {
        false
    }

    pub fn show(&mut self, _: &Editor, _: &Control, _: &Rc<fields::FieldEdit>) {}
}
