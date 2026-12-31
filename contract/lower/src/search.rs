//! The search field of a route's header and the control of its scopes (LLP 1263.002 D1).

use crate::{err, LowerError};
use contract_syntax::{Attr, Expr};

pub(crate) fn check_placement(
    tag: &str,
    in_header: bool,
    bottom_toolbar_parent: bool,
    attrs: &[Attr],
) -> Result<(), LowerError> {
    let Some(a) = attrs.iter().find(|a| a.name == "searchBarPlacement") else {
        return Ok(());
    };
    if bottom_toolbar_parent && is_search(tag, attrs) {
        let mut words = Vec::new();
        crate::values::string_leaves(&a.value, &mut words);
        if words
            .iter()
            .any(|(word, _)| !matches!(*word, "button" | "automatic"))
        {
            return err(
                "lower-attr-value",
                r#"use searchBarPlacement="button" or "automatic" in a bottom toolbar. Only a header can use "stacked"."#,
                a.span,
            );
        }
        return Ok(());
    }
    if in_header && is_search(tag, attrs) {
        return Ok(());
    }
    err(
        "lower-attr-tag",
        "use searchBarPlacement on an input type=\"search\" in a route’s header or directly inside its bottom toolbar row",
        a.span,
    )
}

/// Whether the element is a search field.
pub(crate) fn is_search(tag: &str, attrs: &[Attr]) -> bool {
    let kind = |a: &Attr| a.name == "type" && matches!(&a.value, Expr::Str(s, _) if s == "search");
    tag == "input" && attrs.iter().any(kind)
}

pub(crate) fn check_header(
    tag: &str,
    parent: Option<&str>,
    attrs: &[Attr],
) -> Result<(), LowerError> {
    let Some(option) = attrs.iter().find(|a| {
        matches!(
            a.name.as_str(),
            "searchResultsPlacement" | "hidesNavigationBar"
        )
    }) else {
        return Ok(());
    };
    if parent != Some("header") || !is_search(tag, attrs) {
        return err(
            "lower-attr-tag",
            format!(
                "put {} on an input type=\"search\" directly inside a header",
                option.name
            ),
            option.span,
        );
    }
    let Some(request) = attrs.iter().find(|a| a.name == "searchResultsPlacement") else {
        return Ok(());
    };
    let value = |key: &str| attrs.iter().find(|a| a.name == key).map(|a| &a.value);
    if !value("aria-controls").is_some_and(|v| !matches!(v, Expr::Str(s, _) if s.trim().is_empty()))
    {
        return err(
            "lower-attr-tag",
            "searchResultsPlacement needs aria-controls naming the results container",
            request.span,
        );
    }
    if !matches!(&request.value, Expr::Str(s, _) if s == "detail") {
        return err(
            "lower-attr-value",
            "use searchResultsPlacement=\"detail\" or omit it for local results",
            request.span,
        );
    }
    Ok(())
}

/// Only the search bar of a header can keep its scopes back. UIKit reads the choice once.
pub(crate) fn check_scopes(tag: &str, in_header: bool, attrs: &[Attr]) -> Result<(), LowerError> {
    let Some(a) = attrs.iter().find(|a| a.name == "searchScopeActivation") else {
        return Ok(());
    };
    let placed = |a: &Attr| {
        a.name == "toolbarPlacement" && matches!(&a.value, Expr::Str(s, _) if s == "search")
    };
    let literal = matches!(a.value, Expr::Str(..));
    if literal && tag == "select" && in_header && attrs.iter().any(placed) {
        return Ok(());
    }
    err(
        "lower-attr-tag",
        "use a literal searchScopeActivation on a select with toolbarPlacement=\"search\" in a route’s header",
        a.span,
    )
}
