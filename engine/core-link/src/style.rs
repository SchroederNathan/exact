//! The current engine's style parser, answering for one declaration. A generated
//! product never links it: the generator bakes its answers into the product's style
//! link, and only the dynamic loader calls it at run time.
//!
//! The kernel's row setter reads what a metric column decides from the process's one
//! switch (`exact_kernel_style::style::metrics::column`): a metric the compiler names
//! (`metrics::of`, `metrics::text`) and a base length (`scale::text`, under the theme
//! reader). No answer here comes from that read. [`parse`] refuses a value a column
//! decides; [`metric`], and the parser of a session's links, first write it as a named
//! column has it ([`in_column`]), and the setter then reads a value no column decides.
use super::{Declaration, Direction, StyleValue};
use exact_core_plan::supports_colour_roles;
use exact_kernel_style::style::{calc::PixelInput, metrics::Column};
use exact_plan::{BindingsRow, Plan, Value};

#[path = "box_values.rs"]
mod box_values;
#[path = "math.rs"]
pub mod math;
#[path = "paint_values.rs"]
pub(crate) mod paint_values;
#[path = "theme_batch.rs"]
pub(crate) mod theme_batch;

pub(crate) fn line_height_reader(p: &Plan) -> &'static str {
    if exact_core_plan::LineHeights::needs_theme(p) {
        "Some(exact_core_plan::LineHeights::with_theme(exact_core_plan::themed_line_height))"
    } else {
        "Some(exact_core_plan::LineHeights::PLAIN)"
    }
}

/// Parse represented fields with the same row setter as the current engine.
/// A valid row with additional context or precision stays outside the admission domain,
/// and so does a value a metric column decides: no column is given here.
pub fn parse(plan: &Plan, binding: &BindingsRow, value: &Value) -> Option<Declaration> {
    parse_with_roles(plan, binding, value, supports_colour_roles(None))
}

/// Resolve roles to their Apple colour pairs for literal products (LLP 1252 D2.2).
pub fn parse_literal_colours(plan: &Plan, b: &BindingsRow, value: &Value) -> Option<Declaration> {
    parse_with_roles(plan, b, value, false)
}

// A bound disabled state can select a grouped colour metric as well as a role.
pub(super) fn ios_literal(plan: &Plan, b: &BindingsRow, value: &Value) -> Option<Declaration> {
    use exact_kernel_style::StyleId;
    parse_literal_colours(plan, b, value).or_else(|| match StyleId::from_bit(b.id.into())? {
        StyleId::TextColor | StyleId::TintColor if !b.written => {
            metric_literal_colours(plan, b, value, Column::Ios)
        }
        _ => None,
    })
}

pub(crate) fn parse_with_roles_and_themes(
    plan: &Plan,
    binding: &BindingsRow,
    value: &Value,
    allow_roles: bool,
) -> Option<(Declaration, Vec<Box<str>>)> {
    use exact_kernel_style::style::{metrics, scale, theme};
    // The setter reads a metric's name in the process's column, whoever wrote the row.
    if value.as_str().and_then(metrics::named).is_some() {
        return None;
    }
    // Reject any fallback to the process scale. The column reader substitutes
    // lengths before the setter runs.
    let (declaration, read) = theme::recorded(|| set(plan, binding, value, allow_roles));
    if read.iter().any(|name| scale::is_base(name)) {
        return None;
    }
    declaration.map(|decl| (decl, read))
}

pub(crate) fn parse_with_roles(
    plan: &Plan,
    binding: &BindingsRow,
    value: &Value,
    allow_roles: bool,
) -> Option<Declaration> {
    parse_with_roles_and_themes(plan, binding, value, allow_roles).map(|(decl, _)| decl)
}

/// `value` as `column` has it, where a column decides it: a metric the compiler names on
/// a row it implied, or the base lengths a row that takes a length names, whole or inside
/// a math function. `None` where no column decides the value or `column` gives it none.
pub(super) fn in_column(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    column: Column,
) -> Option<Value> {
    use exact_kernel_style::style::{metrics, scale, theme, StyleValue as K};
    let id = exact_kernel_style::StyleId::from_bit(u32::from(b.id))?;
    let text = value.as_str()?;
    if let Some(row) = metrics::named(text) {
        if b.written {
            return None;
        }
        let val = match (column, row.name) {
            (Column::Ios, "grouped-row-inset" | "grouped-row-padding-end") => {
                metrics::MetricValue::Number(
                    exact_core_plan::presentation::UIKIT_GROUPED_ROW_INSET as _,
                )
            }
            _ => metrics::value(row, column),
        };
        if column == Column::Mac && id == exact_kernel_style::StyleId::BackgroundColor {
            // The named Mac surface is a tint over the window or sheet. Its
            // opaque fallback is for hosts that cannot resolve the name.
            let surface = match row.name {
                "grouped-card-fill" => Some((
                    "-exact-secondary-grouped-background",
                    "light-dark(#00000008, #ffffff08)",
                )),
                "grouped-ground" | "grouped-page-ground" => {
                    Some(("-exact-grouped-background", "transparent"))
                }
                _ => None,
            };
            if let Some((role, default)) = surface {
                let themed = plan
                    .theme
                    .iter()
                    .any(|r| plan.str(r.role).eq_ignore_ascii_case(role));
                return Some(Value::str(if themed { role } else { default }));
            }
        }
        if matches!(val, metrics::MetricValue::Text("unset")) {
            return Some(Value::Option(None));
        }
        return Some(match metrics::as_written(id, val)? {
            K::Number(n) => Value::Number(n),
            K::Text(s) => Value::str(&s),
            K::Auto => Value::str("auto"),
            K::Percent(n) => Value::str(&format!("{n}%")),
            _ => return None,
        });
    }
    if !theme::admits(theme::Kind::Length, id) {
        return None;
    }
    // A name the design defines is the design's in every column.
    let base = |word: &str| {
        let value = scale::of(word, column)?;
        let own = plan.theme.iter().any(|row| plan.str(row.name) == word);
        (!own).then(|| scale::css(value))
    };
    let text = text.trim();
    base(text)
        .or_else(|| match exact_core_plan::theme_fixed_scalar(plan, text) {
            Some((1, name)) => base(name),
            _ => None,
        })
        .or_else(|| theme::math_with(text, base))
        .map(|text| Value::str(&text))
}

/// Resolve `ColorValue::Role(id)` under literal-colour Apple links (`!allow_roles`),
/// checking fixed literal `plan.theme` role overrides first (e.g. `AccentColor` in `app.forma`,
/// `LLP 1258.003` D3) before falling back to `roles::role_pair(id, Column::Apple)`.
pub(super) fn resolve_role_pair(plan: &Plan, role_id: u8) -> Option<[u32; 2]> {
    use exact_kernel_style::style::roles;
    let info = roles::role_of(role_id)?;
    let fixed = plan
        .theme
        .iter()
        .find(|r| r.slices.len == 0 && plan.str(r.role).eq_ignore_ascii_case(info.name));
    fixed
        .and_then(|r| literal_role(plan, plan.str(r.name)))
        .or_else(|| apple_pair(role_id))
}

fn literal_role(plan: &Plan, name: &str) -> Option<[u32; 2]> {
    use exact_kernel_style::{ColorValue, StyleId, StyleProps};
    let lit = (super::THEME.colour)(plan, name)?;
    let mut patch = StyleProps::default();
    let b = BindingsRow {
        kind: exact_plan::BindingKind::Style,
        id: StyleId::TextColor as u16,
        expr: exact_plan::Code { offset: 0, len: 0 },
        written: true,
    };
    set_binding_style(&mut patch, &b, &Value::str(lit), plan).ok()?;
    match patch.text_color {
        ColorValue::Fixed(c) => Some([c.0, c.0]),
        ColorValue::LightDark(l, d) => Some([l.0, d.0]),
        _ => None,
    }
}

fn apple_pair(role_id: u8) -> Option<[u32; 2]> {
    use exact_kernel_style::{style::roles, ColorValue};
    match roles::role_pair(role_id, roles::Column::Apple) {
        ColorValue::Fixed(c) => Some([c.0, c.0]),
        ColorValue::LightDark(l, d) => Some([l.0, d.0]),
        _ => None,
    }
}

fn palette_role(plan: &Plan, role: u8) -> Option<[u32; 3]> {
    let name = exact_kernel_style::style::roles::role_of(role)?.name;
    let mut matches = plan
        .theme
        .iter()
        .filter(|r| plan.str(r.role).eq_ignore_ascii_case(name));
    if let Some(row) = matches.next() {
        if row.slices.len != 0 || matches.next().is_some() {
            return None;
        }
        let [light, dark] = literal_role(plan, plan.str(row.name))?;
        return Some([light, dark, 0]);
    }
    let [light, dark] = apple_pair(role)?;
    Some([light, dark, u32::from(role) + 1])
}

/// Pack a CSS `grid-column` / `grid-row` placement (`GridPlacement`) into two `u32` words
/// (`0 = Auto`, `(1<<30) | (line as u16)`, `(2<<30) | span`), refusing named lines (`LLP 1258.003` D3).
fn pack_grid_placement(text: &str) -> Option<[u32; 2]> {
    use exact_kernel_style::style::grid::{GridLine, GridPlacement};
    let parsed = GridPlacement::parse(text)?;
    let pack_line = |line: &GridLine| -> Option<u32> {
        match *line {
            GridLine::Auto => Some(0),
            GridLine::Line(n) if n != 0 => Some((1u32 << 30) | u32::from(n as u16)),
            GridLine::Span(n) if n != 0 => Some((2u32 << 30) | u32::from(n)),
            _ => None,
        }
    };
    Some([pack_line(&parsed.start)?, pack_line(&parsed.end)?])
}

/// The row setter's answer for one declaration, read in whatever column the process
/// shows: only [`parse`] calls it, for a value no column decides.
fn set(
    plan: &Plan,
    binding: &BindingsRow,
    value: &Value,
    allow_roles: bool,
) -> Option<Declaration> {
    use exact_kernel_style::{
        style::relative::Unit, ColorValue, RowValue, StyleId as K, StyleProps,
    };
    let id = K::from_bit(u32::from(binding.id))?;
    if id == K::RotateAxis {
        return None;
    }
    if id == K::Rotate {
        let (axis, degrees) = super::paint::rotation(value)?;
        if unsets(binding.id, value) {
            return Some(Declaration::Paint(super::paint::PaintOp::clear_rotation()));
        }
        return Some(Declaration::Paint(super::paint::PaintOp::rotation(
            axis.map(f32::to_bits),
            degrees.to_bits(),
        )));
    }
    if matches!(id, K::Transition | K::LayoutTransition) {
        use super::paint::PaintOp;
        use exact_core_plan::presentation::{css_declaration, layout_duration, transition_text};
        let text = transition_text(value)?;
        return if text == "none" {
            Some(Declaration::Paint(PaintOp::skip_transition(
                id == K::LayoutTransition,
            )))
        } else if id == K::Transition {
            css_declaration(plan, binding, value)
        } else {
            Some(layout_duration(text).map_or(Declaration::Clear, |s| {
                Declaration::Paint(PaintOp::layout_duration(s.to_bits()))
            }))
        };
    }
    if id == K::ControlSize {
        use exact_core::style_ir::{
            literal::{value_in, Literal},
            StylePropId,
        };
        return value_in(
            StylePropId::CONTROL_SIZE,
            Literal::Str(value.as_str()?),
            None,
        )
        .map(Declaration::Set);
    }
    if id == K::SafeArea {
        let policy = exact_kernel_style::safe_area::Ignore::from_plan(value.as_str()?)?;
        return Some(Declaration::Set(StyleValue::Keyword(policy.bits())));
    }
    if matches!(id, K::GridColumn | K::GridRow) {
        if matches!(value, Value::Option(None)) || unsets(binding.id, value) {
            return Some(Declaration::Clear);
        }
        let pair = match value {
            Value::Number(n) => pack_grid_placement(&exact_num::Shortest(*n).to_string()),
            _ => pack_grid_placement(value.as_str()?),
        }?;
        return Some(Declaration::Set(StyleValue::GridPlacement(pair)));
    }
    if matches!(id, K::Width | K::Height) {
        if let Some(word) = value.as_str().map(str::trim) {
            if word.eq_ignore_ascii_case("min-content") {
                return Some(Declaration::Set(StyleValue::Keyword(0)));
            }
            if word.eq_ignore_ascii_case("max-content") {
                return Some(Declaration::Set(StyleValue::Keyword(1)));
            }
            if word.eq_ignore_ascii_case("fit-content") {
                return Some(Declaration::Set(StyleValue::Keyword(2)));
            }
        }
    }
    if id == K::GridTemplateColumns {
        let word = value.as_str()?;
        let offset = super::grid_template_id::<true>(plan, binding, word)?;
        super::grid::tracks(word)?;
        return Some(Declaration::Set(StyleValue::GridColumns(offset)));
    }
    if id == K::SymbolPalette {
        let mut patch = StyleProps::default();
        set_binding_style(&mut patch, binding, value, plan).ok()?;
        let RowValue::SymbolPalette(palette) = patch.get(id) else {
            return None;
        };
        let mut colors = Vec::new();
        for color in &palette.0 {
            colors.push(match *color {
                ColorValue::Fixed(c) => [c.0, c.0, 0],
                ColorValue::LightDark(l, d) => [l.0, d.0, 0],
                ColorValue::Role(role) => palette_role(plan, role)?,
                _ => return None,
            });
        }
        return Some(Declaration::Palette(colors.into()));
    }
    if matches!(id, K::BackgroundImage | K::BoxShadow) {
        use super::paint::{ShadowColour, ShadowLayer, ShadowList};
        if matches!(value, Value::Option(None)) {
            return Some(Declaration::Clear);
        }
        let mut patch = StyleProps::default();
        set_binding_style(&mut patch, binding, value, plan).ok()?;
        if id == K::BackgroundImage {
            return paint_values::gradient(&patch.background_image).map(Declaration::Gradient);
        }
        if !patch.mask.has(id) {
            return None;
        }
        let layers = patch.box_shadow.shadows();
        if layers.is_empty() {
            return Some(Declaration::EmptyShadow);
        }
        let layers = layers
            .iter()
            .map(|s| {
                Some(ShadowLayer {
                    colour: match s.color {
                        ColorValue::Fixed(c) => ShadowColour::Fixed(c.0),
                        ColorValue::LightDark(l, d) => ShadowColour::Pair([l.0, d.0]),
                        ColorValue::Role(role_id) if !allow_roles => {
                            ShadowColour::Pair(resolve_role_pair(plan, role_id)?)
                        }
                        ColorValue::Platform(pid) if !allow_roles => {
                            let fb = exact_kernel_style::style::roles::platform(pid)?.fallback;
                            match fb {
                                ColorValue::Fixed(c) => ShadowColour::Fixed(c.0),
                                ColorValue::LightDark(l, d) => ShadowColour::Pair([l.0, d.0]),
                                _ => return None,
                            }
                        }
                        _ => return None,
                    },
                    geometry: [s.offset.x, s.offset.y, s.blur, s.spread].map(f32::to_bits),
                    inset: s.inset,
                })
            })
            .collect::<Option<Box<[_]>>>()?;
        return Some(Declaration::Shadows(ShadowList::new(layers)));
    }
    if matches!(id, K::Animation | K::ExitAnimation) {
        return paint_values::parse_keyframe_anim(plan, id, value);
    }
    if let Some(field) = super::paint::field(id.name()) {
        if matches!(value, Value::Option(None)) || unsets(binding.id, value) {
            return Some(Declaration::Clear);
        }
        return paint_values::parse(plan, binding, id, field, value, allow_roles)
            .map(Declaration::Paint);
    }
    let operand = super::style_operand(id);
    let box_property = operand.filter(|&p| box_values::supports(p));
    // Read a computed percentage from its original text before the row setter
    // narrows it to f32. Authored dimensions still go through box_values.
    if box_property.is_some()
        && id.codec() == exact_kernel_style::StyleCodec::Dimension
        && value.as_str().is_some_and(|s| s.trim_end().ends_with('%'))
        && super::binding_closed_values(plan, binding, |_| Some(())).is_none()
    {
        return super::parse_scalar_open(plan, binding, value);
    }
    // Placeholder ink and field sizing have dedicated setters but no open scalar reader.
    if box_property.is_none()
        && !matches!(id, K::PlaceholderColor | K::FieldSizing)
        && !operand.is_some_and(exact_core_plan::open_style_supported)
    {
        return None;
    }
    // A bound grid loses a text's first-line baseline. An unset or invalid
    // keyword could change which solver the product needs.
    if id == K::Display && !matches!(value.as_str(), Some("block" | "flex" | "none")) {
        return None;
    }
    if id == K::OverflowX && !matches!(value.as_str(), Some("auto" | "scroll")) {
        return None;
    }
    let resolved;
    let value = if id == K::TextColor {
        if let Some(ink) = value
            .as_str()
            .and_then(|name| (super::THEME.colour)(plan, name))
        {
            resolved = Value::str(ink);
            &resolved
        } else {
            value
        }
    } else {
        value
    };
    if let Some(text) = value.as_str() {
        // Contextual lookups require a selected theme or a host colour receipt, except fixed
        // `family` theme tokens (`kind == 6`) resolved directly onto `plan.stacks`.
        let lower = text.to_ascii_lowercase();
        let fixed_family_token = id == K::FontFamily
            && plan.theme.iter().any(|r| {
                r.kind == 6
                    && r.slices.len == 0
                    && plan.str(r.role).is_empty()
                    && plan.str(r.name) == text.trim()
            });
        if lower.contains("color(--")
            || text.contains("-exact-platform-color(")
            || (box_property.is_some_and(|p| {
                p.border_width_side().is_none() || lower.trim() != "-exact-hairline"
            }) && lower.contains("-exact-")
                && !lower.contains("env(-exact-")
                && !lower.contains("var(--exact-safe-area-inset-")
                && !exact_kernel_style::style::env::reads_local_region(&lower)
                && !exact_kernel_style::style::env::reads_window_insets(&lower)
                && !lower.contains(exact_kernel_style::style::env::KEYBOARD_BOTTOM))
            || (!fixed_family_token
                && exact_kernel_style::style::theme::names(text.trim())
                && exact_kernel_style::style::roles::role(text).is_none())
        {
            return None;
        }
    }
    // A branch that leaves no value removes the declaration, as an authored clear does.
    if matches!(value, Value::Option(None)) || unsets(binding.id, value) {
        return Some(Declaration::Clear);
    }
    math::link_segments();
    let mut patch = StyleProps::default();
    if set_binding_style(&mut patch, binding, value, plan).is_err() {
        if id == K::PlaceholderColor {
            return None;
        }
        let mut shown = String::new();
        exact_plan::value::untyped_json(value, &mut shown);
        return Some(Declaration::Invalid(format!(
            "invalid {} value {shown}; unset",
            id.name().replace('_', "-")
        )));
    }
    if !patch.mask.has(id) {
        return None;
    }
    if id == K::PlaceholderColor {
        return match patch.get(id) {
            RowValue::ColorValue(ColorValue::Fixed(c)) => {
                Some(Declaration::PlaceholderColour([c.0, c.0]))
            }
            RowValue::ColorValue(ColorValue::LightDark(l, d)) => {
                Some(Declaration::PlaceholderColour([l.0, d.0]))
            }
            _ => None,
        };
    }
    if let Some(p) = box_property {
        return box_values::lower(p, id, &patch, value)
            .filter(|v| !p.scroll_spacing() || !matches!(v, StyleValue::Math(_)))
            .map(Declaration::Set);
    }
    let typed = match id {
        K::TextColor => match patch.text_color {
            ColorValue::Fixed(c) => StyleValue::Color(c.0),
            ColorValue::LightDark(l, d) => StyleValue::ColorPair([l.0, d.0]),
            ColorValue::Role(id) if allow_roles => StyleValue::ColorRole(id + 1),
            ColorValue::Role(id) => StyleValue::ColorPair(resolve_role_pair(plan, id)?),
            ColorValue::Platform(pid) if !allow_roles => {
                match exact_kernel_style::style::roles::platform(pid)?.fallback {
                    ColorValue::Fixed(c) => StyleValue::Color(c.0),
                    ColorValue::LightDark(l, d) => StyleValue::ColorPair([l.0, d.0]),
                    _ => return None,
                }
            }
            ColorValue::Wide(_) => match patch.text_color.fallback() {
                ColorValue::Fixed(c) => StyleValue::Color(c.0),
                ColorValue::LightDark(l, d) => StyleValue::ColorPair([l.0, d.0]),
                _ => return None,
            },
            _ => return None,
        },
        K::PointerEvents => match patch.get(id) {
            RowValue::Enum(word @ ("auto" | "none")) => {
                StyleValue::Keyword(u16::from(word == "auto"))
            }
            _ => return None,
        },
        K::ScrollbarWidth => match patch.get(id) {
            RowValue::Enum(word) => {
                StyleValue::Keyword(exact_core::style_ir::literal::scrollbar_width(word)?)
            }
            _ => return None,
        },
        K::ScrollSnapType => match patch.get(id) {
            RowValue::Enum(word) => {
                StyleValue::Keyword(exact_core::style_ir::literal::scroll_snap_type(word)?)
            }
            _ => return None,
        },
        K::ScrollSnapAlign => match patch.get(id) {
            RowValue::Enum(word) => {
                StyleValue::Keyword(exact_core::style_ir::literal::scroll_snap_align(word)?)
            }
            _ => return None,
        },
        K::AspectRatio => {
            use exact_core::style_ir::{
                literal::{value_in, Literal},
                StylePropId,
            };
            let raw = match value {
                Value::Number(n) => Some(Literal::Number(*n)),
                _ => value.as_str().map(Literal::Str),
            };
            if let Some(ratio) = raw.and_then(|v| value_in(StylePropId::ASPECT_RATIO, v, None)) {
                return Some(Declaration::Set(ratio));
            }
            match patch.get(id) {
                RowValue::AspectRatio(r) => match (r.auto, r.ratio) {
                    (true, None) => StyleValue::Auto,
                    (false, Some([w, h])) => StyleValue::Ratio([w.to_bits(), h.to_bits()]),
                    (true, Some([w, h])) => StyleValue::AutoRatio([w.to_bits(), h.to_bits()]),
                    (false, None) => return None,
                },
                _ => return None,
            }
        }
        K::LetterSpacing => match patch.relative.get(id) {
            Some((Unit::Rem, n)) if n.is_finite() => StyleValue::Rem(n.to_bits()),
            Some((Unit::Em, n)) => StyleValue::Em(n.to_bits()),
            Some(_) => return None,
            None => StyleValue::Factor(patch.letter_spacing.to_bits()),
        },
        K::LineClamp => StyleValue::Integer(patch.line_clamp),
        K::WhiteSpace => StyleValue::Keyword(patch.white_space as u16),
        K::TextOverflow => StyleValue::Keyword(patch.text_overflow as u16),
        K::TextDecorationLine => StyleValue::Keyword(patch.text_decoration_line as u16),
        K::OverflowWrap => StyleValue::Keyword(patch.overflow_wrap as u16),
        K::Hyphens => StyleValue::Keyword(patch.hyphens as u16),
        K::TextWrapStyle => StyleValue::Keyword(patch.text_wrap_style as u16),
        K::FieldSizing => StyleValue::Keyword(patch.field_sizing as u16),
        K::TextBoxTrim => StyleValue::Keyword(patch.text_box_trim as u16),
        K::TextBoxEdge => StyleValue::Keyword(patch.text_box_edge as u16),
        K::FontStyle => StyleValue::Keyword(patch.font_style as u16),
        K::FontFamily => StyleValue::Keyword(patch.font_family),
        K::FontVariantNumeric => StyleValue::Keyword(patch.font_variant_numeric.into()),
        // A relative row holds a provisional length until the host supplies its body size.
        K::LineHeight | K::FontSize => match patch.relative.get(id) {
            Some((Unit::FontMath(expr), _)) => {
                StyleValue::Math(math::intern(exact_kernel_style::Dimension::Compare(expr)))
            }
            Some((Unit::Viewport(axis), amount)) => StyleValue::Math(math::intern(
                exact_kernel_style::Dimension::Viewport(axis, amount),
            )),
            Some((Unit::Rem, n)) if n >= 0. && n.is_finite() => StyleValue::Rem(n.to_bits()),
            _ if id == K::LineHeight => match patch.line_height {
                exact_kernel_style::LineHeight::Normal => StyleValue::Auto,
                exact_kernel_style::LineHeight::Number(n) if n.is_finite() && n >= 0. => {
                    StyleValue::Factor(n.to_bits())
                }
                exact_kernel_style::LineHeight::Length(n) => {
                    exact_core::style_ir::literal::pixel_line_height(n)?
                }
                _ => return None,
            },
            Some((Unit::Em, n)) if n >= 0. && n.is_finite() => StyleValue::Factor(n.to_bits()),
            Some((Unit::TextStyle(i), 1.)) => StyleValue::NamedFont(u16::from(i)),
            Some((Unit::TextStyleAtMost(i), cap)) => {
                StyleValue::CappedFont(u16::from(i), cap.to_bits())
            }
            Some(_) => return None,
            None => exact_core::style_ir::literal::value_in(
                exact_core::style_ir::StylePropId::FONT_SIZE,
                exact_core::style_ir::literal::Literal::Number(f64::from(patch.font_size)),
                None,
            )?,
        },
        K::FontWeight if (1..=1000).contains(&patch.font_weight) => {
            StyleValue::Keyword(patch.font_weight)
        }
        K::TextAlign => StyleValue::Keyword(patch.text_align as u16 + 1),
        K::Direction => StyleValue::Direction(match patch.direction {
            exact_kernel_style::Direction::Ltr => Direction::Ltr,
            exact_kernel_style::Direction::Rtl => Direction::Rtl,
        }),
        _ => return None,
    };
    Some(Declaration::Set(typed))
}

/// What a column decides, for a session in `column`: a metric the compiler names or a
/// base length an author names, as that column has it. A product embeds only the
/// representable answers for its own literals, one for each column that has one.
pub fn metric(plan: &Plan, b: &BindingsRow, value: &Value, column: Column) -> Option<Declaration> {
    metric_with_roles(plan, b, value, column, supports_colour_roles(Some(column)))
}

pub(super) fn appkit_metric(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    column: Column,
) -> Option<Declaration> {
    // A grouped card uses the Mac surface and the gap between rows.
    // Its list still shares the other Apple layout metrics.
    let column = match (column, b.written, value.as_str()) {
        (
            Column::Web,
            false,
            Some(
                "-exact-grouped-card-fill"
                | "-exact-grouped-symbol-tint"
                | "-exact-grouped-checkmark-tint"
                | "-exact-grouped-card-radius"
                | "-exact-grouped-separator-gap"
                | "-exact-grouped-card-inset"
                | "-exact-grouped-row-inset"
                | "-exact-grouped-row-padding-end"
                | "-exact-grouped-row-padding-block"
                | "-exact-grouped-row-min-height"
                | "-exact-grouped-page-ground"
                | "-exact-grouped-ground",
            ),
        ) => Column::Mac,
        _ => column,
    };
    metric_literal_colours(plan, b, value, column)
}

pub(super) fn metric_literal_colours(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    column: Column,
) -> Option<Declaration> {
    metric_with_roles(plan, b, value, column, false)
}

pub(super) fn parse_in_column(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    column: Column,
) -> Option<Declaration> {
    let allow_roles = supports_colour_roles(Some(column));
    match in_column(plan, b, value, column) {
        Some(written) => parse_metric(plan, b, value, &written, column, allow_roles),
        None => parse_with_roles(plan, b, value, allow_roles),
    }
}

fn parse_metric(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    written: &Value,
    column: Column,
    allow_roles: bool,
) -> Option<Declaration> {
    // A template symbol can inherit its view's live tint even when text uses
    // literal colours. Keep explicit theme colours on the usual path.
    let symbol_tint = !b.written
        && matches!(
            value.as_str(),
            Some("-exact-grouped-symbol-tint" | "-exact-grouped-checkmark-tint")
        )
        && b.id == exact_kernel_style::StyleId::TextColor as u16
        && written.as_str() == Some("AccentColor")
        && !plan
            .theme
            .iter()
            .any(|r| plan.str(r.role).eq_ignore_ascii_case("AccentColor"));
    let parsed = parse_with_roles(plan, b, written, allow_roles || symbol_tint)?;
    use exact_core::style_ir::StylePropId as P;
    use exact_kernel_style::style::metrics;
    let Declaration::Set(length @ (StyleValue::Length(_) | StyleValue::Points(_))) = &parsed else {
        return Some(parsed);
    };
    let id = exact_kernel_style::StyleId::from_bit(u32::from(b.id))?;
    let resolved = match (value.as_str()?, super::style_operand(id)) {
        ("-exact-grouped-card-inset", Some(P::MARGIN_LEFT | P::MARGIN_RIGHT))
        | ("-exact-grouped-section-top-first", Some(P::MARGIN_TOP)) => {
            StyleValue::ControllerMargin(length.length(0).ok()??)
        }
        ("-exact-grouped-label-inset", Some(P::PAD_LEFT | P::PAD_RIGHT))
            if column == Column::Ios =>
        {
            let metrics::MetricValue::Number(card) =
                metrics::named("-exact-grouped-card-inset")?.ios
            else {
                return None;
            };
            StyleValue::ControllerPadding(
                exact_core::layout_seam::point_units(card as f32).ok()?,
                exact_core_plan::presentation::UIKIT_GROUPED_ROW_INSET * 64,
            )
        }
        _ => return Some(parsed),
    };
    Some(Declaration::Set(resolved))
}

pub(super) fn metric_with_roles(
    plan: &Plan,
    b: &BindingsRow,
    value: &Value,
    column: Column,
    allow_roles: bool,
) -> Option<Declaration> {
    let id = exact_kernel_style::StyleId::from_bit(u32::from(b.id))?;
    let is_paint = super::paint::field(id.name()).is_some();
    let length = !is_paint && super::style_operand(id)?.font_relative_length();
    let written = in_column(plan, b, value, column);
    // A ramp can be written directly or supplied by the selected column.
    if length {
        use exact_kernel_style::style::relative::{named_length, Unit};
        let text = written.as_ref().unwrap_or(value).as_str();
        if let Some(Unit::Ramp(index)) = text.and_then(named_length) {
            return Some(Declaration::Set(StyleValue::LengthRamp(index)));
        }
    }
    let written = written?;
    let row_length = length
        && !b.written
        && value
            .as_str()
            .and_then(exact_kernel_style::style::metrics::named)
            .is_some();
    match parse_metric(plan, b, value, &written, column, allow_roles)? {
        d @ Declaration::Clear => Some(d),
        d @ Declaration::Paint(_) if is_paint => Some(d),
        d @ Declaration::Set(StyleValue::Em(_)) if row_length => Some(d),
        d @ Declaration::Set(StyleValue::Rem(_)) if id == exact_kernel_style::StyleId::FontSize => {
            Some(d)
        }
        d @ Declaration::Set(StyleValue::Math(_) | StyleValue::Rem(_))
            if id == exact_kernel_style::StyleId::LineHeight =>
        {
            Some(d)
        }
        Declaration::Set(
            v @ (StyleValue::Length(_)
            | StyleValue::ControllerMargin(_)
            | StyleValue::ControllerPadding(..)
            | StyleValue::Points(_)
            | StyleValue::Calc(_)
            | StyleValue::Percent(_)
            | StyleValue::Auto
            | StyleValue::Keyword(_)
            | StyleValue::Factor(_)
            | StyleValue::Hairline
            | StyleValue::NamedFont(_)
            | StyleValue::CappedFont(..)
            | StyleValue::Color(_)
            | StyleValue::ColorPair(_)
            | StyleValue::ColorRole(_)),
        ) => Some(Declaration::Set(v)),
        _ => None,
    }
}

/// Whether `value` is a CSS-wide keyword that leaves row `id` unset.
pub(super) fn unsets(id: u16, value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        exact_kernel_style::StyleId::from_bit(u32::from(id)).is_some_and(|style| {
            exact_kernel_style::StyleValue::text_unsets(text, style)
                || (style == exact_kernel_style::StyleId::FontFamily
                    && ["revert", "revert-layer"]
                        .iter()
                        .any(|kw| text.trim().eq_ignore_ascii_case(kw)))
        })
    })
}

/// Parse one style binding of `plan` into `patch` without depending on `exact-runner`.
pub(super) fn set_binding_style(
    patch: &mut exact_kernel_style::StyleProps,
    binding: &BindingsRow,
    value: &Value,
    plan: &Plan,
) -> Result<exact_kernel_style::StyleId, ()> {
    use exact_kernel_style::{style, StyleCodec, StyleId, StyleProps, StyleValue};
    if binding.written
        && value
            .as_str()
            .is_some_and(|t| style::metrics::named(t).is_some())
    {
        return Err(());
    }
    if let Some(text) = value.as_str() {
        if text.contains("-exact-platform-color(") && !plan.strings.iter().any(|s| s == text) {
            return Err(());
        }
    }
    let has_profile_fn = value.as_str().is_some_and(|t| {
        t.as_bytes()
            .windows(8)
            .any(|w| w.eq_ignore_ascii_case(b"color(--"))
    });
    let _profiles =
        (has_profile_fn || (!plan.theme.is_empty() && !plan.profiles.is_empty())).then(|| {
            style::profiled::declarations(
                plan.profiles
                    .iter()
                    .map(|r| (plan.str(r.name), plan.str(r.src), plan.str(r.intent))),
            )
        });
    let _theme = (!plan.theme.is_empty() && value.is_str()).then(|| theme_batch::bind(plan));
    let style = StyleId::from_bit(u32::from(binding.id)).ok_or(())?;
    if style == StyleId::FontFamily {
        if value
            .as_str()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("initial"))
        {
            let initial = f64::from(StyleProps::default().font_family);
            patch
                .set_dynamic(style, &StyleValue::Number(initial))
                .map_err(|_| ())?;
        } else if let Some(text) = value
            .as_str()
            .map(str::trim)
            .filter(|t| style::theme::names(t))
        {
            patch
                .set_dynamic(style, &StyleValue::Text(text.into()))
                .map_err(|_| ())?;
        } else if let Some(text) = value.as_str() {
            let trimmed = text.trim();
            let idx = exact_kernel_style::style::theme::typeface::family_key_of(trimmed);
            let stack_id = plan
                .stacks
                .iter()
                .enumerate()
                .find_map(|(i, s)| {
                    let names = s.members.iter().map(|m| {
                        let member = plan.stack_member(m);
                        match member.family {
                            Some(f) => (true, plan.str(plan.familie(f).name)),
                            None => (false, member.kind.name()),
                        }
                    });
                    (exact_kernel_style::style::theme::typeface::family_key(names) == idx)
                        .then_some(i as u16)
                })
                .or_else(|| match trimmed.to_ascii_lowercase().as_str() {
                    "system-ui" | "-apple-system" => Some(0),
                    "ui-sans-serif" => Some(1),
                    "sans-serif" => Some(2),
                    "ui-serif" => Some(3),
                    "serif" => Some(4),
                    "ui-monospace" => Some(5),
                    "monospace" => Some(6),
                    "ui-rounded" => Some(7),
                    _ => None,
                })
                .ok_or(())?;
            patch
                .set_dynamic(style, &StyleValue::Number(f64::from(stack_id)))
                .map_err(|_| ())?;
        } else {
            let Value::Number(n) = value else {
                return Err(());
            };
            if !n.is_finite() || n.fract() != 0.0 || *n < 0.0 || (*n as usize) >= plan.stacks.len()
            {
                return Err(());
            }
            patch
                .set_dynamic(style, &StyleValue::Number(*n))
                .map_err(|_| ())?;
        }
    } else {
        let style_value = match value {
            Value::Number(n) => StyleValue::Number(*n),
            v @ exact_plan::str_value!() => match v.text() {
                t if style.codec() == StyleCodec::Dimension
                    && t.trim_matches(['\t', '\n', '\u{c}', '\r', ' '])
                        .eq_ignore_ascii_case("auto") =>
                {
                    StyleValue::Auto
                }
                t => match t
                    .strip_suffix('%')
                    .and_then(|p| exact_num::parse_f64(p).ok())
                {
                    Some(p) => StyleValue::Percent(p),
                    None => StyleValue::Text(t.into()),
                },
            },
            _ => return Err(()),
        };
        patch.set_dynamic(style, &style_value).map_err(|_| ())?;
    }
    if binding.written {
        patch.written.set(style);
    } else {
        patch.written.clear(style);
    }
    Ok(style)
}

#[cfg(test)]
thread_local! {
    pub(super) static THEME_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn plan_theme_table(plan: &Plan) -> exact_kernel_style::style::theme::Table {
    #[cfg(test)]
    THEME_BUILDS.set(THEME_BUILDS.get() + 1);
    use exact_kernel_style::style::{
        roles,
        theme::{self, typeface, Kind},
    };
    let stacks: Vec<(String, u16)> = plan
        .stacks
        .iter()
        .enumerate()
        .map(|(id, stack)| {
            let names = stack.members.iter().map(|m| {
                let member = plan.stack_member(m);
                match member.family {
                    Some(f) => (true, plan.str(plan.familie(f).name)),
                    None => (false, member.kind.name()),
                }
            });
            (typeface::family_key(names), id as u16)
        })
        .collect();
    let stack = |family: &str| {
        let key = typeface::family_key_of(family);
        stacks.iter().find(|(k, _)| *k == key).map(|(_, id)| *id)
    };
    let entries: Vec<_> = plan
        .theme
        .iter()
        .flat_map(|row| {
            let kind = Kind::of(row.kind);
            let (name, role) = (plan.str(row.name), plan.str(row.role));
            let raw = match row.slices.len {
                0 => plan.str(row.value),
                _ => plan.str(plan.theme_slices[row.slices.start as usize].value),
            };
            let tint = roles::role(role).is_some_and(roles::tint);
            let varies = row.slices.len > 0;
            let value: std::borrow::Cow<'_, str> = match kind {
                Some(k @ (Kind::Type | Kind::Family)) => typeface::entry(k, raw, stack)
                    .map_or(std::borrow::Cow::Borrowed(raw), std::borrow::Cow::Owned),
                _ => std::borrow::Cow::Borrowed(raw),
            };
            kind.filter(|_| !tint)
                .map(|kind| (name, value.clone(), false, kind, varies))
                .into_iter()
                .chain(
                    (!role.is_empty() && !tint && kind == Some(Kind::Color)).then_some((
                        role,
                        value,
                        true,
                        Kind::Color,
                        varies,
                    )),
                )
        })
        .collect();
    theme::kinded(
        entries
            .iter()
            .map(|(n, v, r, k, va)| (*n, v.as_ref(), *r, *k, *va)),
    )
}

// A calculation can keep its spelling when one of its theme inputs changes.
fn height_inputs(p: &Plan, b: &BindingsRow, v: &Value) -> Option<String> {
    use exact_kernel_style::style::theme;
    // Record the names before the host column substitutes its own base lengths.
    let (_, mut names) = theme::recorded(|| set(p, b, v, true));
    let word = v.as_str()?.trim();
    if names.is_empty() && word.bytes().all(|c| c.is_ascii_alphabetic()) && !word.is_empty() {
        names.push(word.into());
    }
    let mut guard = String::new();
    for name in names {
        // A later theme may give a keyword or a base length a new meaning.
        let scalar = exact_core_plan::theme_fixed_scalar(p, &name);
        guard.push_str(&format!(
            " && exact_core_plan::theme_fixed_scalar(p, {name:?}) == {scalar:?}"
        ));
    }
    Some(guard)
}

// A token can resolve to another binding's literal. Sort aliases after all
// authored values so the literal keeps its own declaration.
pub(super) fn guards(
    p: &Plan,
    b: &BindingsRow,
    v: &Value,
    reads_plan: &mut bool,
) -> Option<impl Iterator<Item = (bool, String)>> {
    let id = exact_kernel_style::StyleId::from_bit(u32::from(b.id))?;
    let mut alias = None;
    let guard = match v {
        Value::Option(None) => "matches!(v, exact_plan::Value::Option(None))".into(),
        Value::Number(n) => format!(
            "matches!(v, exact_plan::Value::Number(n) if n.to_bits() == {})",
            n.to_bits()
        ),
        s if id == exact_kernel_style::StyleId::LineHeight => {
            let word = s.as_str()?.trim_ascii();
            let inputs = height_inputs(p, b, v)?;
            *reads_plan |= !inputs.is_empty();
            format!("v.as_str().map(str::trim_ascii) == Some({word:?}){inputs}")
        }
        s => {
            let raw = s.as_str()?;
            // Display consumes the keyword itself. A token's colour is never a display value.
            let resolved = super::theme_fixed_literal(p, raw)
                .filter(|_| id != exact_kernel_style::StyleId::Display);
            // Both layout and paint pass the base name to the column reader.
            // Share its arm with direct uses instead of emitting one per alias.
            let raw = resolved
                .filter(|name| exact_kernel_style::style::scale::is_base(name))
                .unwrap_or(raw);
            alias = resolved
                .filter(|&s| s != raw)
                .map(|resolved| (true, format!("v.as_str() == Some({resolved:?})")));
            format!("v.as_str() == Some({raw:?})")
        }
    };
    Some(std::iter::once((false, guard)).chain(alias))
}

/// A product needs the host reading even if a conditional overlay is absent
/// at boot. Keep the numeric expression in Contract and link its surrounding
/// CSS once. Match both delimiters again when the actual value arrives.
pub(super) struct LengthTemplate<'a> {
    prefix: &'a str,
    suffix: &'a str,
    source: math::Root,
}

impl LengthTemplate<'_> {
    pub(super) fn guard(
        self,
        b: &BindingsRow,
        link: impl FnOnce(&math::Root) -> Option<u32>,
    ) -> Option<String> {
        use std::fmt::Write;
        let Self {
            prefix,
            suffix,
            source,
        } = self;
        let subtract = matches!(&source, math::Root::Input(input) if input.subtract);
        // A direct window edge has a compact representation for exact offsets.
        // All other results keep the finite input and fold the terms in layout.
        let mut compact = String::new();
        if let math::Root::Input(input) = &source {
            if let Some(edge) = input.edge {
                let mut sum = "f64::from_le_bytes(px)".to_owned();
                if let Some(n) = input.before {
                    sum = format!("f64::from_bits({}) + {sum}", n.to_bits());
                }
                for n in &input.after {
                    write!(sum, " + f64::from_bits({})", n.to_bits()).unwrap();
                }
                compact = format!("if let Some(v) = exact_core::style_ir::InsetLength::from_sum({}, {sum}) {{ return Some(Set(Inset(v))); }} ", edge as u8);
            }
        }
        let root = u16::try_from(link(&source)?).ok()?;
        Some(format!(
            "if b.id == {} && b.written == {} {{ if let Some(px) = exact_core_plan::math_px(v, {prefix:?}, {suffix:?}, {subtract}) {{ {compact}return Some(Set(MathPx({root}, px))); }} }}",
            b.id, b.written
        ))
    }
}

pub(super) fn link_error(id: exact_kernel_style::StyleId) -> String {
    let kind = if super::style_operand(id).is_some_and(|p| p.accepts_math_input()) {
        "calculation"
    } else {
        "declaration"
    };
    format!("Cannot link the {} {kind}.", id.name().replace('_', "-"))
}

pub(super) fn open_lengths<'a>(
    plan: &'a Plan,
    row: exact_plan::BindingsId,
    returned: &mut exact_plan_analysis::returns::ReturnedValues<'a, Length<'a>>,
    prop: exact_core::style_ir::StylePropId,
    id: exact_kernel_style::StyleId,
    parse: exact_core_plan::StyleLink,
    mut arm: impl FnMut(&Value, Declaration) -> Result<(), String>,
) -> Result<(Vec<LengthTemplate<'a>>, bool), String> {
    let name = || id.name().replace('_', "-");
    let input_error = || {
        format!(
            "{} Use one live pixel term in calc(), min() or max() and check the nesting and term limits.",
            link_error(id)
        )
    };
    let binding = &plan.binding(row);
    let mut out = Vec::new();
    let mut body = false;
    let mut literal = |v: &Value| -> Result<(), String> {
        match super::parse_scalar_open(plan, binding, v) {
            Some(Declaration::Set(StyleValue::Rem(_))) => body = true,
            None => match parse(plan, binding, v) {
                Some(decl) => arm(v, decl)?,
                None if v.as_str().is_some_and(PixelInput::starts) => {
                    return Err(format!(
                        "{} The fixed length is unsupported.",
                        link_error(id)
                    ));
                }
                // A host metric or spacing scale still needs ordinary admission.
                None => {}
            },
            _ => {}
        }
        Ok(())
    };
    if let Some(v) = exact_core_plan::fixed_template(plan, binding) {
        if prop.box_length() {
            literal(&v)?;
        } else if let Some(d @ Declaration::Set(StyleValue::Math(_) | StyleValue::Inset(_))) =
            parse(plan, binding, &v)
        {
            arm(&v, d)?;
        }
    } else if prop == exact_core::style_ir::StylePropId::FONT_SIZE {
        if let Some(words) = returned.binding(row, true) {
            for word in words {
                if let Length::Template(prefix, suffix) = word {
                    if let Some(tree) =
                        exact_kernel_style::style::calc::font_size_template(prefix, suffix)
                    {
                        out.push(LengthTemplate {
                            prefix,
                            suffix,
                            source: math::Root::FontTemplate(tree),
                        });
                    }
                }
            }
        }
    } else if prop.box_length() {
        let Some(words) = returned.binding(row, true) else {
            // The open parser handles scalar lengths without rebuilding the string.
            // An opening parenthesis can belong to a split calculation delimiter.
            let inputs = returned
                .binding(row, false)
                .ok_or_else(|| format!("Cannot analyze the returned {} length.", name()))?;
            if inputs
                .iter()
                .any(|v| matches!(v, Length::Text(s) if s.contains('(')))
            {
                return Err(input_error());
            }
            return Ok((out, true));
        };
        for &word in &words {
            match word {
                Length::Other | Length::Numeric | Length::Relative | Length::Fragment(_) => {}
                Length::Text(text) => literal(&Value::str(text))?,
                Length::Joined(a, b) => literal(&Value::str(&format!("{a}{b}")))?,
                Length::Filled(a, b, c) => literal(&Value::str(&format!("{a}{b}{c}")))?,
                Length::Template(prefix, suffix) => {
                    out.push(LengthTemplate {
                        prefix,
                        suffix,
                        source: math::Root::Input(
                            PixelInput::parse(id, prefix, suffix).ok_or_else(input_error)?,
                        ),
                    });
                }
                Length::Prefix(..) | Length::Unsupported => return Err(input_error()),
            }
        }
        body |= words.contains(&Length::Relative);
    }
    Ok((out, body))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Length<'a> {
    Other,
    Numeric,
    Relative,
    Text(&'a str),
    Joined(&'a str, &'a str),
    Fragment(&'a str),
    Prefix(&'a str, Option<&'a str>),
    Filled(&'a str, &'a str, &'a str),
    Template(&'a str, &'a str),
    Unsupported,
}

impl Length<'_> {
    fn calculation(self) -> bool {
        use Length::*;
        match self {
            Text(s) => PixelInput::starts(s),
            Prefix(..) | Template(..) | Filled(..) | Unsupported => true,
            _ => false,
        }
    }

    // Only the last three ASCII bytes can complete a split rem unit.
    fn suffix(self, right: &str) -> Self {
        use Length::*;
        let left = match self {
            Text(s) | Fragment(s) => s,
            _ => "",
        };
        let mut tail = [0; 3];
        let bytes = right.trim_end().bytes().rev().chain(left.bytes().rev());
        for (to, from) in tail.iter_mut().rev().zip(bytes) {
            *to = from.to_ascii_lowercase();
        }
        match &tail {
            b"rem" => Relative,
            // A transformed or externally supplied prefix may already end in r or re.
            [0, 0, b'm'] | [0, b'e', b'm'] if self == Relative => Relative,
            [0, 0, b'e'] if self == Relative => Fragment("re"),
            [_, b'r', b'e'] => Fragment("re"),
            [_, _, b'r'] => Fragment("r"),
            [0, b'e', b'm'] => Fragment("em"),
            _ => Other,
        }
    }
}

impl<'a> exact_plan_analysis::returns::Scalar<'a> for Length<'a> {
    const NUMBER: Self = Self::Numeric;
    const STRING: Self = Self::Relative;
    const OTHER: Self = Self::Other;

    fn literal(s: &'a str) -> Self {
        Self::Text(s)
    }

    fn concat(self, right: Self) -> Self {
        use Length::*;
        match (self, right) {
            (Text(s), Numeric) if PixelInput::starts(s) => Prefix(s, None),
            // A finite choice can supply an entire length, including a nested calculation.
            (Text(s), Text(t)) if PixelInput::starts(s) => {
                Prefix(s, exact_num::css_f64(t).is_none().then_some(t))
            }
            (Prefix(s, None), Text(t)) => Template(s, t),
            (Prefix(s, Some(value)), Text(t)) => Filled(s, value, t),
            _ if self.calculation() || right.calculation() => Unsupported,
            // A split function name has no single literal delimiter to match at runtime.
            (_, Text(t) | Fragment(t)) if t.contains('(') => Unsupported,
            (Text(s), _) if PixelInput::starts(&format!("{s}(")) => Unsupported,
            (Text(s) | Fragment(s), _) if s.contains('(') => Fragment(s),
            (Relative, Text(t)) if t.trim_end().is_empty() => Relative,
            (_, Relative) => Relative,
            (_, Text(t) | Fragment(t)) => match (self.suffix(t), self, right) {
                (Other, Text(a), Text(b)) => Joined(a, b),
                (unit, ..) => unit,
            },
            _ => Other,
        }
    }

    fn transform(f: exact_plan::Stdlib, mut args: impl Iterator<Item = Self>) -> Self {
        use exact_plan::Stdlib;
        if args.any(Self::calculation) {
            return Self::Unsupported;
        }
        match f {
            Stdlib::ToFixed => Self::Numeric,
            _ => Self::Relative,
        }
    }
}

#[cfg(test)]
#[path = "style_tests.rs"]
mod tests;
