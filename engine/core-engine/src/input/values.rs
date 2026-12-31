//! The event that a field action sends, and the values that go with it.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    #[cfg(any(feature = "contact-input", feature = "pointer-events"))]
    /// The innermost element under a point of the border box of `node`, also outside `node`.
    pub(crate) fn under(&self, node: u32, aim: [f32; 2]) -> Option<SlotId> {
        let (aim, session) = (aim.map(f64::from), self.session.as_ref()?);
        match self.points()?.over(node, aim) {
            Some(over) => self.view.numbers.resolve(&session.reader(), over?),
            // Only the host knows where it shows an open popover.
            None => Self::event_target::<false>(&self.view, session, node, Some(aim)),
        }
    }

    #[cfg(any(feature = "contact-input", feature = "windows-cursor"))]
    /// The `PointerEvent` of a `hover` action that takes one. Without a crossing the pointer has no
    /// place, and the record has zeros.
    fn crossing_record(
        &self,
        node: u32,
        crossing: Option<&exact_engine_api::Crossing>,
    ) -> Option<Value> {
        let (session, id) = self.mounted_node(node)?;
        let handler = session.handler_row(id, EventKind::Hover)?;
        if !self.plan.hover_pointer(&handler) {
            return None;
        }
        let at = crossing.map(|c| c.at);
        let offset = at.map_or([0.; 2], |at| {
            Self::release_offset(&self.view, session, node, at)
        });
        let flags = at.map_or(0, |at| at.modifiers);
        let buttons = crossing.map_or(0, |c| c.buttons);
        // A mouse has no sensor, and reports half while a button is down.
        let pressure = if buttons == 0 { 0. } else { 0.5 };
        Some(pointer_record(
            ("mouse", 1.),
            offset,
            at.map_or([0.; 2], |at| at.client.map(f64::from)),
            -1.,
            buttons.into(),
            pressure,
            flags,
            session.pointer_facts(|| Some(id), [0.; 2], offset, flags),
        ))
    }

    /// Whether the mouse is over an element, and the record that its `hover` action takes.
    pub(crate) fn hover_args(
        &self,
        _node: u32,
        bounds: Option<[f32; 4]>,
        _crossing: Option<&exact_engine_api::Crossing>,
    ) -> [Value; 2] {
        let over = Value::Bool(bounds.is_some());
        #[cfg(any(feature = "contact-input", feature = "windows-cursor"))]
        if let Some(record) = self.crossing_record(_node, _crossing) {
            return [over, record];
        }
        let bounds = bounds.unwrap_or_default().into_iter();
        let mut record: Vec<_> = bounds.map(|v| Value::Number(v.into())).collect();
        record.push(Value::str("mouse"));
        [over, Value::record(record)]
    }
}

/// The Contract record `MarkdownSelection`. A host without pills has no selected atom.
#[cfg(feature = "contact-input")]
pub(crate) fn markdown_selection(selection: &exact_engine_api::MarkdownSelection) -> Value {
    Value::record(vec![
        Value::str(&selection.formats),
        Value::Bool(selection.mixed),
        Value::str(&selection.link),
        Value::str(&selection.unavailable),
        Value::str(""),
    ])
}

pub(crate) fn field_kind(action: &FieldAction) -> EventKind {
    use exact_engine_api::FieldAction::*;
    match action {
        Focus(_) => EventKind::Focus,
        Hover(..) => EventKind::Hover,
        #[cfg(feature = "contact-input")]
        Contact(contact) => match contact.edge {
            exact_engine_api::ContactEdge::Down => EventKind::Pointerdown,
            exact_engine_api::ContactEdge::Move | exact_engine_api::ContactEdge::Over => {
                EventKind::Pointermove
            }
            exact_engine_api::ContactEdge::Up => EventKind::Pointerup,
            exact_engine_api::ContactEdge::Cancel => EventKind::Pointercancel,
        },
        #[cfg(feature = "contact-input")]
        Select(_) => EventKind::Selectionchange,
        #[cfg(feature = "context-input")]
        ContextMenu => EventKind::Contextmenu,
        #[cfg(feature = "intersections")]
        Intersect { .. } => EventKind::Intersect,
        #[cfg(feature = "intersections")]
        Resize => EventKind::Resize,
        #[cfg(feature = "intersections")]
        Truncation => EventKind::Truncationchange,
        Dialog(input) if input.command.is_none() => EventKind::Cancel,
        Dialog(_) => EventKind::Press,
        Control(ControlEdit::Adjust { commit: false, .. }) => EventKind::Input,
        Files(None) => EventKind::Cancel,
        Files(Some(wire)) if wire.is_empty() => EventKind::Error,
        Change(_) | Control(_) | Choose(_) | Files(_) => EventKind::Change,
        Blur(_) => EventKind::Blur,
        Submit => EventKind::Submit,
        #[cfg(feature = "contact-input")]
        Formats(_) => EventKind::Select,
    }
}
