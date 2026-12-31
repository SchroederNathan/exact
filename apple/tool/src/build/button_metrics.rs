use super::SwiftFiles;
use crate::root;
use exact_core::style_ir::apply_text_transform;
use exact_core_plan::{node_bindings, BindingKey};
use exact_plan::{NodesId, Plan};
use exact_schema::{NodeType, PropId, StyleId};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

pub(crate) use exact_core_plan::needs_button_metrics as sized;

/// Swift files for the button title and its accompanying content.
pub(super) fn link_faces(plan: &Plan, reloadable: bool, sources: &mut Vec<PathBuf>) {
    let subtitle = reloadable || exact_core_plan::button_subtitles(plan);
    sources.swift(subtitle, "glass/ButtonSubtitle");
    let fit = reloadable || exact_core_plan::shrinking_titles(plan);
    sources.swift(fit, "glass/ButtonFit");
    let ink = reloadable || exact_core_link::plan_uses_prominent_glass(plan);
    sources.swift(ink, "glass/ButtonInk");
    let spinner = reloadable || exact_core_plan::button_spinner(plan);
    sources.swift(spinner, "glass/ButtonSpinner");
    sources.swift(spinner, "scene/SpinnerWords");
}

/// Capture the sizes and styles each metrics-eligible button can select.
fn configurations_for(plan: &Plan, node: &exact_plan::NodesRow) -> Vec<(u32, u32)> {
    let mut sizes = BTreeSet::new();
    let mut styles = Vec::new();
    for binding in node_bindings(plan, node) {
        if exact_core_plan::button_size_binding(&binding)
            && !exact_core_plan::button_sizes(plan, &binding, |size| {
                sizes.insert(exact_core_plan::measured_button_size(size as u8, 0));
            })
        {
            return Vec::new();
        }
        if binding.is_prop(PropId::ButtonStyle) {
            exact_core_plan::closed_string_words(plan, &binding, |word| {
                if let Some(style) = exact_core_plan::measured_button_style(word) {
                    styles.push(style);
                }
            });
        }
    }
    if styles.is_empty() {
        styles.push(1);
    }
    styles
        .into_iter()
        .flat_map(|style| sizes.iter().map(move |&size| (style, size)))
        .collect()
}

#[derive(Default)]
pub(super) struct Content {
    shared: bool,
    checkbox: bool,
    options: BTreeMap<u32, BTreeSet<String>>,
    date_languages: BTreeSet<String>,
    symbols: BTreeSet<(String, String)>,
    pub(super) limits: BTreeSet<u8>,
    pub(super) titles: BTreeMap<(u32, u32), BTreeSet<String>>,
}

/// A plain translation has a fixed title for each table. Placeholder values can be live.
fn translated_titles(plan: &Plan, binding: &exact_plan::BindingsRow, mut add: impl FnMut(&str)) {
    use exact_plan::{bytecode::instructions, Opcode, Stdlib, StrId};
    let bytes = plan.code_at(binding.expr);
    let mut code = instructions(&bytes).flatten();
    let (Some(slot), Some(key), Some(args), Some(call)) =
        (code.next(), code.next(), code.next(), code.next())
    else {
        return;
    };
    if slot.op != Opcode::LoadSlot
        || key.op != Opcode::Str
        || args.op != Opcode::List
        || args.args[0] != 0
        || call.op != Opcode::Call
        || call.args[0] != Stdlib::T as u64
    {
        return;
    }
    let key = plan.str(StrId(key.args[0] as u32));
    for table in &plan.locales {
        if let Some(text) = plan.localized(plan.str(table.name), key) {
            if let Some(title) = exact_plan::strings::fill(text, |_| None, usize::MAX) {
                add(&title);
            }
        }
    }
}

/// Cases a caption can set itself or inherit.
fn transforms(plan: &Plan, caption: &exact_plan::NodesRow, ancestors: &[NodesId]) -> BTreeSet<u8> {
    use exact_core::style_ir::{literal, StylePropId, StyleValue};
    let mut transforms = BTreeSet::new();
    let inherited = ancestors
        .iter()
        .flat_map(|&id| node_bindings(plan, &plan.node(id)));
    for binding in node_bindings(plan, caption).chain(inherited) {
        if !binding.is_style(StyleId::TextTransform) {
            continue;
        }
        let known = exact_core_plan::binding_closed_values(plan, &binding, |value| {
            let word = literal::Literal::Str(value.as_str()?);
            let value = literal::value(StylePropId::TEXT_TRANSFORM, word)?;
            let StyleValue::Keyword(transform) = value else {
                return None;
            };
            transforms.insert(transform as u8);
            Some(())
        });
        if known.is_none() {
            return (1..=3).collect();
        }
    }
    transforms
}

/// Collect pre-capture faces, titles, and symbols for buttons that qualify for `ButtonMetrics`
/// (`LLP 1258.004`). Buttons with custom face overrides or runtime text fall back to `CoreLeaf`.
pub(super) fn content(plan: &Plan) -> Content {
    let mut cache = Default::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut cache);
    let eligible = mounts.button_metrics_eligible_nodes(true);
    let mut content = Content {
        checkbox: exact_core_plan::needs_checkbox(plan),
        date_languages: exact_apple_stamp::kinds::date_languages(plan),
        limits: exact_apple_stamp::kinds::control_limits(plan, &mounts, |i, node| {
            use exact_scene_images::Kind;
            match exact_apple_stamp::kinds::native_kind(plan, node) {
                Some(Kind::Date) => exact_apple_stamp::kinds::single_date(plan, node),
                Some(Kind::Select) => exact_core_plan::popup_button(plan, node),
                Some(Kind::Checkbox) => true,
                _ => eligible[i],
            }
        }),
        ..Default::default()
    };
    let popups = exact_core_plan::needs_popup(plan);
    return_if!(!popups && !eligible.contains(&true) => content);
    let mut by_node = vec![Vec::new(); eligible.len()];
    for index in (0..eligible.len()).filter(|&i| eligible[i]) {
        let id = NodesId(index as u32);
        let faces = configurations_for(plan, &plan.node(id));
        for &face in &faces {
            content.titles.entry(face).or_default();
        }
        by_node[index] = faces;
    }
    if popups {
        for (index, node) in plan.nodes.iter().enumerate() {
            if exact_core_plan::popup_button(plan, &node) {
                let sizes = configurations_for(plan, &node);
                let faces = &mut by_node[index];
                faces.extend(sizes.into_iter().map(|(_, size)| (0, size)));
                if faces.is_empty() {
                    faces.push((0, 0));
                }
            }
        }
    }
    for node in plan.nodes.iter() {
        let prop = match NodeType::from_wire(node.node_type) {
            Some(NodeType::Text) => PropId::Text,
            Some(NodeType::Image) => PropId::ImageSource,
            _ => continue,
        };
        let ancestors = mounts.ancestors(&node);
        let faces: Vec<_> = ancestors
            .iter()
            .flat_map(|id| &by_node[id.0 as usize])
            .collect();
        if faces.is_empty() {
            continue;
        }
        let transforms = transforms(plan, &node, &ancestors);
        for binding in node_bindings(plan, &node) {
            // The other titles of the button, one to a line.
            let listed = prop == PropId::Text && binding.is_prop(PropId::TextReservation);
            if !listed && !binding.is_prop(prop) {
                continue;
            }
            let mut add = |word: &str| {
                if prop == PropId::Text {
                    // Core Text metrics alone do not identify UIKit's caption insets.
                    let cased = transforms.iter().map(|&t| apply_text_transform(word, t));
                    let shown: Vec<_> = std::iter::once(word.into()).chain(cased).collect();
                    let titles = shown.iter().flat_map(|s| s.split(|c| listed && c == '\n'));
                    let words = titles.flat_map(|title| title.trim().split(' '));
                    let words = words.filter(|s| !s.is_empty());
                    for &face in &faces {
                        if face.0 == 0 {
                            for label in &shown {
                                let title = label.split("\t\n").next().unwrap_or_default();
                                if !title.is_empty() {
                                    content
                                        .options
                                        .entry(face.1)
                                        .or_default()
                                        .insert(title.to_owned());
                                }
                            }
                            continue;
                        }
                        let parts = content.titles.get_mut(face).unwrap();
                        parts.extend(words.clone().map(str::to_owned));
                    }
                } else if let Some((role, key)) = exact_core_plan::button_symbol(word) {
                    content.symbols.insert((role.to_owned(), key.to_owned()));
                }
            };
            if !exact_core_plan::closed_string_words(plan, &binding, &mut add)
                && !plan.locales.is_empty()
                && faces.iter().any(|face| face.0 == 0)
            {
                translated_titles(plan, &binding, add);
            }
        }
    }
    content
}

/// The first sized glass button. All four glass configurations use a different factory before
/// iOS 26. The other titles a button names change its size and not its face.
fn sized_glass(plan: &Plan) -> Option<NodesId> {
    let mut cache = Default::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut cache);
    let eligible = mounts.button_metrics_eligible_nodes(false);
    let buttons = (0..eligible.len()).filter(|&i| eligible[i]);
    let mut buttons = buttons.map(|i| NodesId(i as u32));
    buttons.find(|&id| {
        let faces = configurations_for(plan, &plan.node(id));
        faces.iter().any(|face| (9..=12).contains(&face.0))
    })
}

pub(crate) fn target_error(
    plan: &Plan,
    manifest: &contract::Manifest,
) -> Option<(NodesId, &'static str)> {
    if let Some(owner) = sized_glass(plan) {
        let Ok(version) = exact_apple_stamp::plist::minimum_os(manifest, Some("16.0")) else {
            return Some((owner, "Set host.ios.minimumOS to a valid version of 26.0 or later for sized glass buttons."));
        };
        if version
            .split('.')
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_none_or(|major| major < 26)
        {
            return Some((owner, "A sized glass button needs host.ios.minimumOS of 26.0 or later. Use bordered on earlier systems."));
        }
    }
    None
}

fn emit_categories(
    limits: &BTreeSet<u8>,
    sources: &mut Vec<PathBuf>,
    registry: &mut String,
    category: &str,
) {
    if limits.is_empty() {
        *registry += &format!("typealias SessionButtonSnapshot = {category}\n");
    } else {
        sources.swift(true, "glass/ButtonTextSizes");
        *registry += r#"extension ButtonTextSizes {
  @MainActor convenience init?(faces: [ButtonFace: [String]], traits: UITraitCollection, symbols: [String: UIImage]) {
    self.init(traits: traits, limits: admittedButtonLimits) {
      CategorySnapshot(faces: faces, traits: $0, symbols: symbols)
    }
  }
}
"#;
        let limits: Vec<_> = limits.iter().copied().collect();
        *registry += &format!(
            "typealias CategorySnapshot = {category}\n\
             typealias SessionButtonSnapshot = ButtonTextSizes\n\
             let admittedButtonLimits: [UInt32] = {limits:?}\n"
        );
    }
}

/// Generate the same snapshot registry for the independent UIKit comparison as for the app.
pub fn emit_snapshots(plan: &Plan, sources: &mut Vec<PathBuf>, registry: &mut String) {
    content(plan).emit_snapshots(sources, registry);
}

pub(super) fn select(plan: &Plan, shared: bool, fixed: bool) -> Option<Content> {
    if shared {
        Some(Content {
            shared: true,
            ..Default::default()
        })
    } else {
        fixed.then(|| content(plan))
    }
}

impl Content {
    /// One snapshot per effective text size, containing only the controls the app uses.
    fn emit_snapshots(&self, sources: &mut Vec<PathBuf>, registry: &mut String) {
        use exact_core_plan::{CHECKBOX_FACE, SELECT_FACE, SELECT_RTL_FACE};
        let mut category = "ButtonSnapshot";
        if self.shared || !self.date_languages.is_empty() {
            sources.swift(true, "glass/DateMetrics");
            if self.shared {
                sources.swift(true, "glass/SessionDates");
                sources.swift(true, "glass/ButtonTextSizes");
                return;
            }
            let tags: Vec<_> = self.date_languages.iter().collect();
            *registry += &format!("let dateLanguages = {tags:?}\n");
            *registry += r#"extension DateMetrics {
  @MainActor convenience init?(faces: [ButtonFace: [String]], traits: UITraitCollection, symbols: [String: UIImage]) {
    self.init(faces: faces, traits: traits, symbols: symbols, languages: dateLanguages)
  }
}
"#;
            category = "DateMetrics";
        }
        if self.checkbox || !self.options.is_empty() {
            sources.swift(true, "glass/FormMetrics");
            *registry += &format!("typealias FormBase = {category}\n");
            *registry += "@MainActor func captureFormButtons(_ fit: (UInt32, Bool, String, UIButton.Configuration) -> Void) {\n";
            if self.checkbox {
                *registry +=
                    &format!("  fit({CHECKBOX_FACE}, false, \"\", checkboxConfiguration(false))\n");
            }
            for (&size, titles) in &self.options {
                let titles: Vec<_> = titles.iter().collect();
                let key = u32::from(SELECT_FACE) | size;
                let rtl = u32::from(SELECT_RTL_FACE) | size;
                *registry += &format!(
                    "  for title in {titles:?} {{
    var face = buttonConfiguration(style: 1, size: {size})
    setPopupTitle(&face, title, menu: true)
    fit({key}, false, title, face)
    fit({rtl}, true, title, face)
  }}
"
                );
            }
            *registry += "}\n";
            category = "FormMetrics";
        }
        emit_categories(&self.limits, sources, registry, category);
        *registry += r#"@MainActor func buttonCapture(_: UnsafeMutableRawPointer) throws -> ButtonEnvironment.Capture? {
  { SessionButtonSnapshot(faces: admittedButtons, traits: $0, symbols: $1) }
}
"#;
    }

    pub(super) fn emit(
        self,
        worker: bool,
        sources: &mut Vec<PathBuf>,
        header: &mut String,
        registry: &mut String,
    ) {
        sources.push(root().join("apple/glass/ButtonMetrics.swift"));
        sources.push(root().join("apple/glass/ButtonEnvironment.swift"));
        let prefix = if worker {
            "exact_worker"
        } else {
            "exact_session"
        };
        *header += &format!(
            "typedef void (*ExactButtonMeasure)(void *, uint32_t, uint32_t, const uint8_t *, size_t, int32_t, int32_t, int32_t, ExactSceneMetrics *);\n\
             typedef void (*ExactButtonSymbol)(void *, const uint8_t *, size_t, ExactSceneMetrics *);\n\
             bool {prefix}_button_metrics(void *, uint64_t, void *, ExactButtonMeasure, ExactButtonSymbol, void (*)(void *));\n"
        );
        *registry += "@MainActor func refreshMeasuredFaces(_ view: SessionView) {\n";
        if !self.titles.is_empty() {
            *registry += "  view.refreshButtonAppearance()\n";
        }
        if self.shared || !self.date_languages.is_empty() {
            *registry +=
                "  for (id, face) in view.views { (face as? SceneDatePicker)?.apply(view, id) }\n";
        }
        *registry += "}\n";
        if self.shared {
            *header += "bool exact_session_date_languages(void *, uint32_t *, void *, void (*)(void *, const uint8_t *, size_t));\n";
        }
        self.emit_snapshots(sources, registry);
        let faces = self
            .titles
            .into_iter()
            .map(|((style, size), titles)| {
                let titles: Vec<_> = titles.into_iter().collect();
                format!("ButtonFace(style: {style}, size: {size}): {titles:?}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let faces = if faces.is_empty() { ":" } else { &faces };
        let symbols = self
            .symbols
            .into_iter()
            .map(|(role, key)| format!("({role:?}, {key:?})"))
            .collect::<Vec<_>>()
            .join(", ");
        *registry += &format!(
            "let publishButtonMetrics = {prefix}_button_metrics\n\
             let admittedButtonSymbols: [(String, String)] = [{symbols}]\n\
             let admittedButtons: [ButtonFace: [String]] = [{faces}]\n\
             @MainActor func buttonOpening(_ view: SessionView, _ open: Bool) -> Bool {{ false }}\n\
             @MainActor func prepareButtonMetrics(_ view: SessionView, _ raw: UnsafeMutableRawPointer, _ open: Bool) throws {{ try ButtonEnvironment.install(view, raw, open) }}\n\
             @MainActor func refreshButtonMetrics(_ view: SessionView) {{ ButtonEnvironment.refresh(view) }}\n"
        );
    }
}

#[test]
fn popup_measures_the_case_it_shows() {
    for (attribute, local, expected) in [
        ("", "", vec!["Straße", "ab"]),
        (
            "",
            r#"text-transform="uppercase""#,
            vec!["STRASSE", "Straße", "ab"],
        ),
        (
            r#"text-transform="uppercase""#,
            "",
            vec!["AB", "STRASSE", "Straße", "ab"],
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    select {attribute} aria-label="Street":
      option "Straße" value="street" {local}
      option "ab" value="other"
"#
        ))
        .unwrap();
        let options = content(&plan).options;
        assert_eq!(
            options.into_values().flatten().collect::<Vec<_>>(),
            expected
        );
    }
}
