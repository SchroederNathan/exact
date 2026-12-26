//! Shared form controls for desktop presenters (LLP 1258.001 D1, LLP 1231.000 D22).
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn control_value(
        &self,
        id: exact_core::SlotId,
        value: &str,
    ) -> Option<(Value, Value)> {
        let session = self.session.as_ref()?;
        let node_kind = self.view.sites.site(session.core(), id).map(|(k, _)| k);
        crate::input::controls::control_args(node_kind, value, || {
            session.reader().get(id).map(|row| row.properties)
        })
    }
}

#[cfg(all(feature = "form-controls", not(exact_core_no_std)))]
mod desktop {
    use super::*;
    use exact_plan::EventKind;
    use exact_scene::Snapshot;

    /// What a file input's `error` action gets when the chosen files could not be copied.
    /// It names no path and no error of the system.
    pub(crate) const COPY_FAILED: &str = "copy-failed";

    /// The options for the next file dialog. As in a browser, a change leaves an open one alone.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct FileInput {
        pub accept: String,
        pub multiple: bool,
    }

    /// The binding and constraints that must survive while a desktop picker is open.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Picker {
        pub kind: Kind,
        pub value: String,
        pub min: Option<String>,
        pub max: Option<String>,
        pub read_only: bool,
        site: u32,
        row: Option<exact_core::keyed::Scalar>,
    }

    impl Picker {
        pub fn accepts(&self, text: &str) -> bool {
            use crate::input::controls::{accepts_time, time_units};
            accepts_time(self.kind, text, |id| {
                let limit = match id {
                    PropId::Min => &self.min,
                    PropId::Max => &self.max,
                    _ => return None,
                };
                time_units(self.kind, limit.as_deref()?)
            })
        }
    }

    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    {
        pub fn picker(&self, node: u32) -> Option<Picker> {
            use crate::input::controls::time_units;
            use exact_core::scene_delta::columns::Value;
            let target = self.form_target(node)?;
            let session = self.session.as_ref()?;
            let slot = session.shown_target(&self.view.numbers, node, target.generation)?;
            let (kind @ (Kind::Date | Kind::Time | Kind::File), _) =
                self.view.sites.site(session.core(), slot)?
            else {
                return None;
            };
            let reader = session.reader();
            let properties = reader.get(slot)?.properties;
            let carried = properties.carried();
            let bound = |id: PropId| {
                let Value::Str(value) = carried.as_ref()?.get(id as u16)? else {
                    return None;
                };
                value.with_str(|s| time_units(kind, s).map(|_| s.to_owned()))
            };
            let min = bound(PropId::Min);
            let max = bound(PropId::Max)
                .filter(|hi| kind == Kind::Time || min.as_ref().is_none_or(|lo| hi >= lo));
            Some(Picker {
                kind,
                value: properties
                    .owned(StringProperty::Value)
                    .ok()?
                    .unwrap_or_default(),
                min,
                max,
                read_only: properties.flag(PropId::Editable as u16) == Some(false),
                site: session.node_site(slot)?.0,
                row: session
                    .core()
                    .repeated_row(slot)
                    .and_then(|row| row.key(0))
                    .cloned(),
            })
        }

        pub fn file_input(&self, node: u32) -> Option<FileInput> {
            use exact_core::scene_delta::columns::Value;
            let target = self.form_target(node)?;
            let session = self.session.as_ref()?;
            let slot = session.shown_target(&self.view.numbers, node, target.generation)?;
            let reader = session.reader();
            let properties = reader.get(slot)?.properties;
            let carried = properties.carried();
            Some(FileInput {
                accept: match carried.as_ref().and_then(|v| v.get(PropId::Accept as u16)) {
                    Some(Value::Str(s)) => s.with_str(str::to_owned),
                    _ => String::new(),
                },
                multiple: properties.flag(PropId::Multiple as u16) == Some(true),
            })
        }
    }

    pub use exact_engine_api::FieldChoice as Choice;
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Choices {
        pub options: Vec<Choice>,
        pub selected: Option<usize>,
    }
    impl Choices {
        pub fn read(scene: &Snapshot, node: u32) -> Option<Self> {
            let control = scene.item(node)?;
            if Kind::of(control.node.kind) != Some(Kind::Select) {
                return None;
            }
            let text = |id| {
                scene
                    .row::<exact_scene::Text>(id)
                    .map_or("", |(_, text)| text)
            };
            let mut options = Vec::new();
            for &child in &control.children {
                let item = scene.item(child)?;
                let title = text(child);
                let label = scene.row::<exact_scene::Label>(child);
                let label = label.map_or(title, |(_, label)| label);
                let value = label.split_once('\0').map_or(label, |(value, _)| value);
                options.push(Choice {
                    node: child,
                    generation: item.node.generation,
                    title: title.to_owned(),
                    value: value.to_owned(),
                    // The host judges the select, so an option answers only for itself.
                    enabled: item.node.flags
                        & (exact_scene::flag::DISABLED | exact_scene::flag::AUTHOREDINERT)
                        == 0,
                });
            }
            let selected = options
                .iter()
                .position(|c| c.value == text(node))
                .or_else(|| options.iter().position(|c| c.enabled))
                .or_else(|| (!options.is_empty()).then_some(0));
            Some(Self { options, selected })
        }
    }
    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    {
        pub(crate) fn choice_target(
            &self,
            node: u32,
            choice: &Choice,
        ) -> Result<Option<Target>, String> {
            let scene = self.view.scene.snapshot();
            if !choice.enabled
                || scene.parent(choice.node) != Some(node)
                || scene.item(node).and_then(|i| Kind::of(i.node.kind)) != Some(Kind::Select)
            {
                return Ok(None);
            }
            let option = Target::new(scene.header.revision, choice.node, choice.generation);
            let Some(slot) = self.live_native_slot(option, true) else {
                return Ok(None);
            };
            // The engine retains topology. The displayed text lives in
            // the presenter's scene, so compare it to the live option.
            let reader = self.session.as_ref().unwrap().reader();
            let Some(row) = reader.get(slot) else {
                return Ok(None);
            };
            let prop = |key| {
                row.properties
                    .owned(key)
                    .map_err(|e| format!("option value: {e:?}"))
            };
            let value = prop(StringProperty::Value)?;
            let transform = (self.session.as_ref().unwrap().core())
                .computed_style(slot)
                .map_or(0, |style| style.text_transform());
            let shown = row.text.with_str(|text| {
                exact_core::style_ir::apply_text_transform(text, transform) == choice.title
            });
            if !shown || value.as_deref().unwrap_or(&choice.title) != choice.value {
                return Ok(None);
            }
            Ok(Some(Target::new(
                scene.header.revision,
                node,
                scene.item(node).unwrap().node.generation,
            )))
        }
    }
    impl CoreEngine {
        /// Import metadata travels through the same Picked decoder as native control events.
        /// An empty `value` reports a failed copy: `false` means that no action heard of it.
        pub fn pick_files(&mut self, node: u32, value: &str) -> Result<bool, String> {
            let Some(target) = self.form_target(node) else {
                return Ok(false);
            };
            if !self
                .picker(node)
                .is_some_and(|p| !p.read_only && p.kind == Kind::File)
            {
                return Ok(false);
            }
            if value.is_empty() {
                let kind = EventKind::Error;
                let listener = self
                    .live_native_slot(target, true)
                    .filter(|&id| self.session.as_ref().unwrap().handler(id, kind).is_some());
                let Some(id) = listener else {
                    return Ok(false);
                };
                self.dispatch_control(id, kind, &[Value::str(COPY_FAILED)])?;
                return Ok(true);
            }
            if self.change_control(target, value, &COMMITTED)? {
                return Ok(true);
            }
            // A file button can display its selection without an app handler.
            Ok(self
                .live_native_slot(target, true)
                .is_some_and(|slot| self.control_value(slot, value).is_some()))
        }
    }

    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    {
        pub fn choose(&mut self, node: u32, choice: &Choice) -> Result<bool, String> {
            let Some(target) = self.choice_target(node, choice)? else {
                return Ok(false);
            };
            self.change_control(target, &choice.value, &COMMITTED)
        }

        pub(super) fn change_control(
            &mut self,
            target: Target,
            value: &str,
            events: &[EventKind],
        ) -> Result<bool, String> {
            let mut delivered = false;
            for &kind in events {
                let Some(id) = self.live_native_slot(target, true) else {
                    break;
                };
                if self
                    .session
                    .as_ref()
                    .and_then(|s| s.handler(id, kind))
                    .is_none()
                {
                    continue;
                }
                let Some((payload, record)) = self.control_value(id, value) else {
                    break;
                };
                self.dispatch_control(id, kind, &[payload, record])?;
                delivered = true;
            }
            Ok(delivered)
        }

        fn dispatch_control(
            &mut self,
            id: exact_core::SlotId,
            kind: EventKind,
            args: &[Value],
        ) -> Result<(), String> {
            let sample = self.sample_turn_clock();
            let changed = self
                .session
                .as_mut()
                .unwrap()
                .dispatch_at_args(id, kind, args, sample)
                .map_err(|e| format!("control dispatch failed: {e:?}"))?;
            // Nothing on Android commits window requests and resets after this.
            #[cfg(exact_native)]
            {
                let windows = self.project_changes(&changed, false);
                self.apply_changes(windows);
            }
            #[cfg(not(exact_native))]
            self.after_companion_event(&changed);
            Ok(())
        }
    }
}
#[cfg(all(feature = "form-controls", exact_dynamic_host, not(exact_native)))]
pub(crate) use desktop::COPY_FAILED;
#[cfg(all(feature = "form-controls", not(exact_core_no_std)))]
pub use desktop::{Choice, Choices, FileInput, Picker};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FormState {
    Toggle {
        checked: bool,
        mixed: bool,
    },
    Range {
        value: f64,
        min: f64,
        max: f64,
        step: Option<f64>,
    },
}

#[cfg(all(feature = "form-controls", not(exact_core_no_std)))]
pub use exact_engine_api::ControlEdit;

/// What an edit that ends at once sends.
#[cfg(all(feature = "form-controls", not(exact_core_no_std)))]
pub(crate) const COMMITTED: [exact_plan::EventKind; 2] =
    [exact_plan::EventKind::Input, exact_plan::EventKind::Change];

#[cfg(all(feature = "form-controls", not(exact_core_no_std)))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn form_target(&self, node: u32) -> Option<Target> {
        let scene = self.view.scene.snapshot();
        Some(Target::new(
            scene.header.revision,
            node,
            scene.item(node)?.node.generation,
        ))
    }

    pub fn form_state(&self, node: u32) -> Option<FormState> {
        let target = self.form_target(node)?;
        let session = self.session.as_ref()?;
        let slot = session.shown_target(&self.view.numbers, node, target.generation)?;
        let (kind, _) = self.view.sites.site(session.core(), slot)?;
        let reader = session.reader();
        FormState::read(kind, &reader.get(slot)?.properties)
    }
    /// The value of an edit and the events that it sends.
    pub(super) fn control_edit(
        &self,
        node: u32,
        edit: ControlEdit,
    ) -> Option<(String, &'static [exact_plan::EventKind])> {
        use exact_plan::EventKind::Change;
        let (value, events): (f64, &[_]) = match (self.form_state(node)?, edit) {
            (FormState::Toggle { checked, .. }, ControlEdit::Toggle) => {
                return Some(((!checked).to_string(), &COMMITTED));
            }
            (FormState::Range { .. }, ControlEdit::Adjust { value, commit }) => {
                (value, &COMMITTED[..1 + usize::from(commit)])
            }
            (FormState::Range { .. }, ControlEdit::Commit(value)) => (value, &[Change]),
            _ => return None,
        };
        value.is_finite().then(|| (value.to_string(), events))
    }

    pub fn edit_control(&mut self, node: u32, edit: ControlEdit) -> Result<bool, String> {
        let Some(target) = self.form_target(node) else {
            return Ok(false);
        };
        let Some((value, events)) = self.control_edit(node, edit) else {
            return Ok(false);
        };
        self.change_control(target, &value, events)
    }
}

impl FormState {
    /// The nearest value that a range can hold.
    #[cfg(feature = "form-controls")]
    pub fn stop(&self, value: f64) -> f64 {
        match *self {
            Self::Range { min, max, step, .. } => {
                crate::carried::sanitize_range_value(min, max, step, value)
            }
            Self::Toggle { .. } => value,
        }
    }

    pub(super) fn read(
        kind: Kind,
        properties: &exact_core::scene_delta::Properties,
    ) -> Option<Self> {
        use exact_core::scene_delta::columns::Value;
        match kind {
            exact_scene::Kind::Checkbox | exact_scene::Kind::Switch => {
                let set = properties.carried();
                let checked = set.as_ref().is_some_and(|c| {
                    matches!(c.get(PropId::Checked as u16), Some(Value::Bool(true)))
                });
                let mixed = kind == exact_scene::Kind::Checkbox
                    && set.as_ref().is_some_and(|c| {
                        matches!(
                            c.get(PropId::AccessibilityChecked as u16),
                            Some(Value::Str(text)) if *text == "mixed"
                        )
                    });

                Some(Self::Toggle { checked, mixed })
            }
            exact_scene::Kind::Range | exact_scene::Kind::Stepper => {
                let (min, max, step) = crate::carried::range_bounds_from_props(properties);
                let text = properties.owned(StringProperty::Value).ok().flatten();
                let shown = crate::carried::shown_range_value(
                    min,
                    max,
                    step,
                    text.as_deref().unwrap_or_default(),
                );

                Some(Self::Range {
                    value: shown,
                    min,
                    max,
                    step,
                })
            }
            _ => None,
        }
    }
}
