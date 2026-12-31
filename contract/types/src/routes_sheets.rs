use super::*;

pub(super) fn check(row: &contract_syntax::RouteDecl) -> Result<(), TypeError> {
    let has_fallback = || row.fields.iter().any(|f| f.name == "detents");
    for field in &row.fields {
        let name = field.name.as_str();
        if name == "width" && !row.split && row.presentation.as_deref() != Some("inspector") {
            if !row
                .fields
                .iter()
                .any(|f| f.name == "sizing" && matches!(&f.value, Expr::Str(s, _) if s == "form"))
            {
                return err(
                    "route-split-field",
                    format!(
                        r#"`width` needs a split or a modal with `sizing="form"` (route `{}`)"#,
                        row.name
                    ),
                    field.span,
                );
            }
            if !matches!(field.value, Expr::Number(n, _) if n.is_finite() && n > 0.) {
                return err(
                    "route-sizing",
                    "Use a positive number literal for form `width` or omit it.",
                    field.span,
                );
            }
        }
        if name == "-exact-sheet-placement"
            && (row.split
                || row.notfound
                || !matches!(
                    row.presentation.as_deref(),
                    Some("modal" | "modal-on-compact")
                )
                || !matches!(&field.value, Expr::Str(word, _) if matches!(word.as_str(), "automatic" | "leading" | "center" | "trailing")))
        {
            return err("route-sheet-options", "Use automatic, leading, center or trailing for `-exact-sheet-placement` on a modal or modal-on-compact route.", field.span);
        }
        let boolean = matches!(
            name,
            "edgeAttached" | "scrollExpands" | "widthFollowsPreferredContentSize"
        );
        if boolean || name == "undimmed" {
            let valid = match &field.value {
                Expr::Bool(_, _) => boolean,
                Expr::Str(stop, _) if !boolean && !stop.is_empty() => {
                    has_fallback()
                        && row
                            .fields
                            .iter()
                            .all(|f| match (f.name.as_str(), &f.value) {
                                ("detents" | ANDROID_DETENTS, Expr::Str(raw, _)) => {
                                    stops(raw).filter(|word| *word == stop).count() == 1
                                }
                                _ => true,
                            })
                }
                _ => false,
            };
            if !valid
                || row.notfound
                || row.split
                || !matches!(
                    row.presentation.as_deref(),
                    Some("modal" | "modal-on-compact")
                )
            {
                let value = if boolean {
                    "a boolean"
                } else {
                    "a stop that occurs exactly once in each declared detent list"
                };
                return err(
                    "route-sheet-options",
                    format!("use {value} for `{name}` on a modal or modal-on-compact route (route `{}`)", row.name),
                    field.span,
                );
            }
        }
        if field.name == "sizing" {
            if row.notfound
                || row.split
                || !matches!(
                    row.presentation.as_deref(),
                    Some("modal" | "modal-on-compact")
                )
                || !matches!(&field.value, Expr::Str(s, _) if matches!(s.as_str(), "form" | "page"))
            {
                return err(
                        "route-sizing",
                        format!("use one `sizing=\"form\"` or `sizing=\"page\"` on a modal or modal-on-compact route (route `{}`)", row.name),
                        field.span,
                    );
            }
        }
        if matches!(name, "detents" | ANDROID_DETENTS) {
            let is_modal = matches!(
                row.presentation.as_deref(),
                Some("modal" | "modal-on-compact" | "inspector")
            );
            if row.notfound || row.split || !is_modal {
                return err(
                    "route-detents",
                    format!(
                        "`{name}=` belongs only on a `modal` or `modal-on-compact` route or an adaptive inspector (route `{}`)",
                        row.name
                    ),
                    field.span,
                );
            }
            if name == ANDROID_DETENTS && !has_fallback() {
                return err(
                    "route-detents",
                    format!(
                        "Add a `detents=` fallback beside `{name}=` on route `{}`",
                        row.name
                    ),
                    field.span,
                );
            }
            let Expr::Str(raw, _) = &field.value else {
                return err(
                    "route-detents",
                    format!(
                        "`{name}=` on route `{}` must be a string literal (e.g. \"medium,large\")",
                        row.name
                    ),
                    field.span,
                );
            };
            let mut words = stops(raw).peekable();
            let valid_detent = |w: &str| {
                matches!(w, "large" | "medium" | "fit-content")
                    || w.parse::<f64>().is_ok_and(|h| h.is_finite() && h > 0.0)
                    || w.strip_suffix('%').is_some_and(|p| {
                        p.parse::<f64>()
                            .is_ok_and(|p| p.is_finite() && p > 0.0 && p <= 100.0)
                    })
            };
            if words.peek().is_none() || !words.all(valid_detent) {
                return err(
                    "route-detents",
                    format!(
                        "Invalid `{name}=\"{raw}\"` on route `{}`. Use `medium`, `large`, `fit-content`, a finite positive height, or a percentage above 0% and at most 100%.",
                        row.name
                    ),
                    field.span,
                );
            }
        }
    }
    Ok(())
}

fn stops(raw: &str) -> impl Iterator<Item = &str> {
    raw.split(|c: char| c == ',' || c.is_ascii_whitespace())
        .filter(|word| !word.is_empty())
}

pub(super) fn pane_widths(
    row: &contract_syntax::RouteDecl,
    kind: &str,
) -> Result<(u32, u32, Option<u32>), TypeError> {
    let mut width: u32 = 320;
    let mut min_width: u32 = 600;
    let mut min_pane: Option<(u32, Span)> = None;
    let mut max_pane: Option<(u32, Span)> = None;
    let mut width_span = row.span;
    for field in &row.fields {
        let name = field.name.as_str();
        if !matches!(name, "width" | "minWidth" | "minPane" | "maxPane") {
            continue;
        }
        let value = match field.value {
            Expr::Number(n, _) if n > 0. && n <= u32::MAX as f64 && n.fract() == 0. => n as u32,
            _ => {
                return err(
                    "route-split-width",
                    format!(
                        "`{name}=` on {kind} route `{}` must be a positive integer",
                        row.name
                    ),
                    field.span,
                )
            }
        };
        match name {
            "width" => {
                width = value;
                width_span = field.span;
            }
            "minWidth" => min_width = value,
            "minPane" => min_pane = Some((value, field.span)),
            _ => max_pane = Some((value, field.span)),
        }
    }
    match (min_pane, max_pane) {
        (Some((lo, lo_span)), Some((hi, _))) => {
            let route = format!("{kind} route `{}`", row.name);
            if lo >= hi {
                return err(
                    "route-split-width",
                    format!("`minPane={lo}` on {route} must be strictly less than `maxPane={hi}`"),
                    lo_span,
                );
            }
            if !(lo..=hi).contains(&width) {
                return err(
                    "route-split-width",
                    format!("`width={width}` on {route} must lie within `minPane={lo}`..=`maxPane={hi}`"),
                    width_span,
                );
            }
        }
        (Some((_, sp)), None) => {
            return err(
                "route-split-field",
                format!(
                    "`minPane=` on {kind} route `{}` requires a paired `maxPane=`",
                    row.name
                ),
                sp,
            );
        }
        (None, Some((_, sp))) => {
            return err(
                "route-split-field",
                format!(
                    "`maxPane=` on {kind} route `{}` requires a paired `minPane=`",
                    row.name
                ),
                sp,
            );
        }
        (None, None) => {}
    }
    Ok((width, min_width, min_pane.map(|(lo, _)| lo)))
}
