//! What a host reads of one node beside the scene, and how it is read from the row.
use super::*;

/// Input method preferences carried alongside a field's value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldPreferences {
    pub autofocus: bool,
    pub autocorrect: Option<String>,
    pub spellcheck: Option<bool>,
    pub text_replacement: Option<bool>,
    pub input_mode: Option<String>,
    pub max_length: Option<u32>,
    pub capitalization: Option<String>,
    pub completion: Option<String>,
    pub enter_key: Option<String>,
    pub read_only: bool,
    pub invalid: Option<String>,
    pub placeholder_colour: Option<[u32; 2]>,
}

/// The start of `inserted` that a field's `maxlength` leaves room for between the two parts
/// of its text that stay. The limit counts UTF-16 units and never cuts inside a character.
pub fn fit_field<'a>(limit: Option<u32>, kept: [&str; 2], inserted: &'a str) -> &'a str {
    let Some(limit) = limit else { return inserted };
    let units = |s: &str| s.encode_utf16().count();
    let mut room = (limit as usize).saturating_sub(kept.into_iter().map(units).sum());
    let past = inserted.char_indices().find(|(_, c)| {
        let left = room.checked_sub(c.len_utf16());
        room = left.unwrap_or(0);
        left.is_none()
    });
    past.map_or(inserted, |(end, _)| &inserted[..end])
}

pub(super) fn preferences(
    row: &TextNode,
    control: Option<&str>,
    colour: Option<[u32; 2]>,
) -> Option<Box<FieldPreferences>> {
    let prefs = FieldPreferences {
        autofocus: carried_bool(row, PropId::Autofocus),
        autocorrect: carried_str(row, PropId::Autocorrect),
        spellcheck: carried_str(row, PropId::Spellcheck).and_then(|v| v.parse().ok()),
        text_replacement: row.properties.flag(PropId::TextReplacement as u16),
        input_mode: carried_str(row, PropId::InputMode),
        max_length: carried_int(row, PropId::Maxlength).and_then(|n| {
            let bound = carried_str(row, PropId::Type);
            let ty = bound.as_deref().or(control).unwrap_or("text");
            let limit = exact_schema::control::text_maxlength(&ty.to_ascii_lowercase(), n)?;
            u32::try_from(limit).ok()
        }),
        capitalization: carried_str(row, PropId::Autocapitalize),
        completion: carried_str(row, PropId::Autocomplete),
        enter_key: carried_str(row, PropId::EnterKeyHint),
        read_only: row.properties.flag(PropId::Editable as u16) == Some(false),
        invalid: carried_str(row, PropId::AccessibilityInvalid),
        placeholder_colour: colour,
    };
    (prefs != FieldPreferences::default()).then(|| Box::new(prefs))
}

/// Resolved paragraph facts for hosts using the compact scene catalogue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParagraphFacts {
    pub size: f32,
    pub family: u16,
    pub weight: u16,
    pub numeric: u8,
    pub line_height: Option<f32>,
    pub spacing: f32,
    pub clamp: u32,
    pub balance: bool,
    pub break_words: bool,
    pub rtl: Option<bool>,
}

impl ParagraphFacts {
    /// Resolve the ordered runs and emergency wrap policy together. Break-word
    /// keeps a word's intrinsic minimum, while anywhere can shrink it.
    pub fn measurement<'a>(request: &'a TextMeasureRequest<'_>) -> (Cow<'a, str>, bool) {
        let text = match request.runs {
            [run] => Cow::Borrowed(run.text.as_ref()),
            runs => Cow::Owned(runs.iter().map(|run| run.text.as_ref()).collect()),
        };
        let split = match request.paragraph.overflow_wrap {
            OverflowWrap::Normal => false,
            OverflowWrap::BreakWord => matches!(request.width, AxisOffer::Definite(_)),
            OverflowWrap::Anywhere => true,
        };
        (text, split)
    }

    /// Apply the same Markdown whitespace default when painting and measuring.
    pub fn wrapping(meta: Option<&TerminalNodeMeta>) -> (WhiteSpace, bool) {
        let Some(meta) = meta else {
            return Default::default();
        };
        let authored = viewport::compact_white_space(meta.white_space);
        let space = viewport::text_white_space(false, meta.markup_markdown, authored);
        (space, meta.paragraph.is_some_and(|p| p.break_words))
    }

    /// Hard lines with the same spaces for bitmap and platform labels.
    pub fn lines(text: &str, space: WhiteSpace) -> impl Iterator<Item = Cow<'_, str>> {
        let breaks = space.preserves() || space == WhiteSpace::PreLine;
        text.split(move |c| breaks && c == '\n').map(move |line| {
            if space.preserves() {
                return Cow::Borrowed(line);
            }
            let line = line.trim_ascii();
            // After trimming, every collapsible byte has a following byte.
            let collapse = line.as_bytes().windows(2).any(|pair| match pair[0] {
                b' ' => pair[1] == b' ',
                byte => byte.is_ascii_whitespace(),
            });
            if !collapse {
                return Cow::Borrowed(line);
            }
            let mut out = String::with_capacity(line.len());
            exact_core_plan::presentation::append_caption(&mut out, line, 0);
            Cow::Owned(out)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationFacts {
    pub bar: String,
    pub scroll: Option<String>,
}

pub(super) fn navigation(row: &TextNode) -> Option<Box<NavigationFacts>> {
    let bar = string(row, StringProperty::NavigationBar)?;
    let scroll = string(row, StringProperty::NavigationScroll);
    Some(Box::new(NavigationFacts { bar, scroll }))
}

pub(super) fn tint(
    row: &TextNode,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    source: Option<&str>,
) -> (Option<[u32; 2]>, Option<u8>) {
    use exact_core_plan::paint::Tint;
    match paint
        .and_then(|p| p.tint)
        .map(|t| crate::border::resolved_tint(row, t))
    {
        Some(Tint::Pair(pair)) => (Some(pair), None),
        // A symbol takes its ink from its artwork row, which a colour change repaints alone.
        Some(Tint::Role(id)) => {
            let picture = source.is_some_and(|source| !source.starts_with("symbol:"));
            (None, picture.then_some(id))
        }
        Some(Tint::Current) | None => (None, None),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapFacts {
    pub axes: (bool, bool, bool),
    pub align: [u8; 2],
    /// Whether this container's inline axis starts at the right.
    pub rtl: bool,
    pub margin: [i32; 4],
    pub padding: [i32; 4],
}

pub(super) fn presentation<const SPARSE: bool>(
    core: &exact_core::CoreSession,
    row: &TextNode,
    style: &exact_core::style_ir::ComputedStyle,
    typed: bool,
    meta: &mut TerminalNodeMeta,
) {
    use exact_core::style_ir::literal::{scroll_snap_align_along, scroll_snap_type_axes};
    let snap = style.snap();
    if snap != 0 {
        meta.snap = Some(SnapFacts {
            axes: scroll_snap_type_axes(snap & 15),
            margin: exact_core_plan::native_tables::scroll_edges(core, row.id, true),
            padding: exact_core_plan::native_tables::scroll_edges(core, row.id, false),
            align: [false, true].map(|y| scroll_snap_align_along(snap >> 4, y)),
            rtl: style.direction == exact_core_plan::Direction::Rtl,
        });
    }
    meta.sticky = row
        .layout
        .is_some_and(|l| l.sticky() && l.sticky_top_edge());
    meta.pointer_ignored = style.interactive() == Some(false);
    meta.font_slant = style.text.face.slant;
    meta.text_decoration_line = style.text_decoration_line();
    meta.white_space = style.white_space();
    meta.text_overflow = style.text_overflow();
    // A field needs the type for its placeholder and editor. An empty run can give its
    // paragraph the line height, and a paragraph of runs its wrapping.
    if let Some(layout) = row
        .layout
        .filter(|l| !SPARSE || typed || row.text != "" || l.parent.is_none() && l.text.directed())
    {
        let text = layout.text;
        let size = text.size(layout.font_size);
        let typo = style.measurement_typography().unwrap_or_default();
        meta.paragraph = Some(ParagraphFacts {
            size,
            family: text.face.family,
            weight: text.scene_weight(false),
            numeric: text.face.numeric,
            line_height: text.start.line_height(size),
            spacing: f32::from_bits(typo.spacing),
            clamp: typo.clamp,
            balance: typo.text_wrap_style != 0,
            break_words: typo.overflow_wrap != 0,
            rtl: text.directed().then_some(layout.direction as u32 != 0),
        });
    }
}

/// Per-node presentation facts read by `host/terminal` alongside `exact_scene::Snapshot`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalNodeMeta {
    pub id: Option<String>,
    pub test_id: Option<String>,
    pub href: Option<String>,
    pub head_title: Option<String>,
    pub live: Option<String>,
    pub dataset: Option<String>,
    pub has_gesture: bool,
    pub height_drag: bool,
    pub height_owner: bool,
    pub translation: Option<[f32; 2]>,
    pub scale: Option<f32>,
    pub controls: Option<String>,
    /// The id of the hint that hover or keyboard focus opens.
    pub interest: Option<String>,
    /// The ids of the elements whose text describes this one.
    pub described_by: Option<String>,
    pub navigation: Option<Box<NavigationFacts>>,
    pub background_material: Option<String>,
    pub glass_tint: Option<[u32; 2]>,
    pub tint: Option<[u32; 2]>,
    pub tint_role: Option<u8>,
    pub placeholder: Option<String>,
    pub preferences: Option<Box<FieldPreferences>>,
    pub destructive: bool,
    pub popover: Option<Box<terminal_menus::Popover>>,
    /// A popover can name this box.
    pub anchor_name: bool,
    #[cfg(feature = "shortcut-menu")]
    pub context_popover: Option<String>,
    #[cfg(feature = "shortcut-menu")]
    pub auto_menu: bool,
    /// A `contextmenu` action.
    #[cfg(feature = "shortcut-menu")]
    pub has_context: bool,
    pub dialog_command: Option<(String, String)>,
    pub toggle: bool,
    pub value: Option<String>,
    pub image_source: Option<String>,
    pub object_fit: u32,
    pub semantic_tag: Option<String>,
    pub aria_keyshortcuts: Option<String>,
    pub secure: bool,
    pub role_log: bool,
    pub aria_busy: bool,
    pub markup_markdown: bool,
    pub has_press: bool,
    pub mouse_press: bool,
    pub has_hover: bool,
    #[cfg(feature = "pointer-events")]
    pub pointer: PointerHandlers,
    pub sticky: bool,
    pub has_key: bool,
    pub has_submit: bool,
    pub negative_tab_index: bool,
    pub retain_focus: bool,
    pub border_style: [u8; 4],
    pub opacity: f32,
    /// The author drew the disabled state, so a host does not fade it.
    pub disabled_styled: bool,
    pub text_decoration_line: u8,
    pub font_slant: u8,
    pub white_space: u8,
    pub text_overflow: u8,
    pub content_bottom: Option<f32>,
    pub pointer_ignored: bool,
    pub paragraph: Option<ParagraphFacts>,
    pub snap: Option<SnapFacts>,
    pub motion: Option<Box<crate::MotionStyle>>,
    /// The place of this element in an app's own list, tree or grid.
    pub widget: Option<Box<carried::WidgetFacts>>,
}

/// The pointer events that an element handles.
#[cfg(feature = "pointer-events")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerHandlers {
    pub down: bool,
    pub moves: bool,
    pub up: bool,
}

/// A mouse over an element, in layout pixels.
#[cfg(feature = "pointer-events")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    /// From the corner of the element's border box.
    pub border: [f32; 2],
    /// From the corner of the window's content.
    pub client: [f32; 2],
    /// Whether the primary button is down.
    pub pressed: bool,
    /// Bits 0 through 3 are Shift, Control, Alt and Meta.
    pub modifiers: u8,
}

/// A scene command and the chords this owner wins on one desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopCommand<K> {
    pub node: u32,
    pub generation: u32,
    pub placement: String,
    pub help: String,
    pub title: String,
    pub enabled: bool,
    pub checked: bool,
    /// The shortcuts this owner can actually use, in declaration order.
    pub keys: Vec<K>,
}

impl TerminalNodeMeta {
    /// The field's `maxlength` in UTF-16 units.
    pub fn maxlength(&self) -> Option<u32> {
        self.preferences.as_ref()?.max_length
    }

    /// An opaque box omitted from a sparse display.
    pub fn plain() -> Self {
        Self {
            opacity: 1.0,
            ..Default::default()
        }
    }
}

#[cfg(feature = "desktop-audio")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioTrack {
    pub node: u32,
    pub generation: u32,
    pub source: String,
    pub paused: bool,
}

#[cfg(feature = "desktop-audio")]
pub enum AudioEvent {
    Ended,
    Error,
    RateChanged,
    RateRefused,
    TimeUpdate(f64),
    DurationChange(f64),
}

/// Companion snapshot locked to a specific `exact_scene::Revision` sequence number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalCompanion {
    pub revision: u64,
    pub open_modals: Vec<String>,
    /// Repeated sites can share equal facts while keeping distinct input targets.
    pub nodes: BTreeMap<u32, Arc<TerminalNodeMeta>>,
    #[cfg(feature = "desktop-audio")]
    pub audio: BTreeMap<u32, AudioTrack>,
    /// Effective level per media node, only for elements with volume or muted.
    #[cfg(feature = "desktop-audio")]
    pub audio_volume: BTreeMap<u32, f64>,
    /// Requested speed for elements with an explicit playbackRate.
    #[cfg(feature = "desktop-audio")]
    pub audio_rate: BTreeMap<u32, f64>,
    pub insets: BTreeMap<u32, [f32; 4]>,
    pub scopes: BTreeMap<u32, exact_core_plan::paint::ColourScope>,
}

impl TerminalCompanion {
    pub fn node(&self, id: u32) -> Option<&TerminalNodeMeta> {
        self.nodes.get(&id).map(Arc::as_ref)
    }

    /// Resolve neutral scene roles identically for a host and its drawing requests.
    #[cfg(not(any(target_os = "ios", exact_no_scene_colours)))]
    pub fn neutral_role(
        role: exact_scene::ColourRole,
        dark: bool,
        accent: Option<u32>,
    ) -> Option<u32> {
        let id = (role as u8).checked_sub(1)?;
        let r = exact_schema::metrics::role_of(id)?;
        let neutral = if dark {
            r.neutral_dark
        } else {
            r.neutral_light
        };
        if let Some(accent) = accent {
            use exact_scene::ColourRole::*;
            match role {
                AccentColor | LinkText | Link | Symbol | ButtonText => return Some(accent),
                Highlight => {
                    return Some((accent & !255) | ((accent & 255) * (neutral & 255) + 127) / 255)
                }
                AccentColorText => return Some(crate::border::contrast_ink(accent, dark)),
                _ => {}
            }
        }
        Some(neutral)
    }

    pub fn retains_focus(&self, scene: &exact_scene::Snapshot, node: u32) -> bool {
        core::iter::successors(Some(node), |&n| scene.parent(n))
            .any(|n| self.nodes.get(&n).is_some_and(|meta| meta.retain_focus))
    }
}

pub(super) fn string(row: &TextNode, field: StringProperty) -> Option<String> {
    row.properties.owned(field).ok().flatten()
}

pub(super) fn href(row: &TextNode) -> Option<String> {
    string(row, StringProperty::Href).filter(|s| !s.is_empty())
}

pub(super) fn carried_str(row: &TextNode, prop: PropId) -> Option<String> {
    carried::owned_text(&row.properties, prop)
}

pub(super) fn menu_action(row: &TextNode) -> Option<(Option<String>, bool)> {
    let set = row.properties.carried()?;
    let text = |key| carried::column_text(set.as_ref(), key);
    let target = text(PropId::Popovertarget).and_then(|s| s.try_string().ok());
    if target.is_none() {
        text(PropId::Popover)?;
    }
    let hide = text(PropId::Popovertargetaction).is_some_and(|s| s.with_str(|a| a == "hide"));
    Some((target, hide))
}

pub(super) fn carried_int(row: &TextNode, prop: PropId) -> Option<i64> {
    match row.properties.carried()?.get(prop as u16)? {
        Column::Int(n) => Some(*n),
        _ => None,
    }
}

pub(super) fn negative_tab_index(row: &TextNode) -> bool {
    carried_int(row, PropId::TabIndex).is_some_and(|n| n < 0)
}

#[cfg(feature = "desktop-audio")]
pub(super) fn audio_rate(row: &TextNode) -> Option<f64> {
    use exact_core::scene_delta::columns::Value;
    let rate = match row.properties.carried()?.get(PropId::PlaybackRate as u16)? {
        Value::Int(n) => *n as f64,
        Value::Float(bits) => f64::from_bits(*bits),
        _ => 1.,
    };
    Some(if rate.is_finite() {
        rate.clamp(0.25, 4.)
    } else {
        1.
    })
}

#[cfg(feature = "desktop-audio")]
pub(super) fn audio_volume(row: &TextNode) -> Option<f64> {
    use exact_core::scene_delta::columns::Value;
    let set = row.properties.carried()?;
    if carried_bool(row, PropId::Muted) {
        return Some(0.);
    }
    let level = match set.get(PropId::Volume as u16) {
        Some(Value::Int(n)) => *n as f64,
        Some(Value::Float(bits)) => f64::from_bits(*bits),
        None => return set.get(PropId::Muted as u16).map(|_| 1.),
        _ => return Some(0.),
    };
    Some(if level.is_finite() {
        level.clamp(0., 1.)
    } else {
        0.
    })
}

pub(super) fn carried_bool(row: &TextNode, prop: PropId) -> bool {
    let columns = row.properties.carried();
    match columns.as_ref().and_then(|set| set.get(prop as u16)) {
        Some(Column::Bool(value)) => *value,
        Some(Column::Str(text)) => text.with_str(|s| s.eq_ignore_ascii_case("true")),
        _ => false,
    }
}

/// The authored facts. The engine writes those of a virtualized list's own rows, whose
/// numbers a host reads with `widget_facts`.
pub(super) fn widget(row: &TextNode) -> Option<Box<carried::WidgetFacts>> {
    let set = row.properties.carried()?;
    if set.get(PropId::ListItemKey as u16).is_some() {
        return None;
    }
    carried::WidgetFacts::read(set.as_ref()).map(Box::new)
}

// List identity and accessibility ordinals belong to the scene. They do
// not carry extra companion fields. Unknown columns take the full path.
pub(super) fn carried_metadata(row: &TextNode, meta: &mut TerminalNodeMeta) -> bool {
    use PropId::{AccessibilityPosInSet, AccessibilitySetSize, ListItemKey};
    let Some(set) = row.properties.carried() else {
        return false;
    };
    meta.widget = widget(row);
    if set.rows().iter().all(|(id, _)| {
        matches!(
            PropId::from_wire(*id),
            Some(AccessibilityPosInSet | AccessibilitySetSize | ListItemKey)
        )
    }) {
        return false;
    }
    meta.controls = carried_str(row, PropId::AccessibilityControls);
    meta.interest = carried_str(row, PropId::Interestfor);
    meta.described_by = carried_str(row, PropId::AccessibilityDescribedBy);
    #[cfg(feature = "shortcut-menu")]
    {
        meta.context_popover = carried_str(row, PropId::ContextPopover);
        meta.auto_menu = row.properties.has_role_token("menu")
            && carried_str(row, PropId::Popover).as_deref() == Some("auto");
    }
    meta.live = carried_str(row, PropId::AccessibilityLive);
    meta.dataset = carried_str(row, PropId::Dataset);
    meta.height_drag = carried_str(row, PropId::HeightDragFor).is_some();
    meta.head_title = carried_str(row, PropId::HeadTitle);
    meta.aria_keyshortcuts = carried_str(row, PropId::AccessibilityKeyShortcuts);
    meta.negative_tab_index = negative_tab_index(row);
    meta.retain_focus = carried_bool(row, PropId::RetainFocus);
    meta.aria_busy = carried_bool(row, PropId::AccessibilityBusy);
    meta.markup_markdown = carried::markdown_in(Some(set.as_ref()));
    meta.background_material = carried_str(row, PropId::BackgroundMaterial);
    meta.dialog_command =
        carried_str(row, PropId::Command).zip(carried_str(row, PropId::Commandfor));
    meta.destructive = carried_bool(row, PropId::Destructive);
    meta.disabled_styled = carried_bool(row, PropId::DisabledStyled);
    meta.toggle = set.get(PropId::AccessibilityPressed as u16).is_some();
    true
}
