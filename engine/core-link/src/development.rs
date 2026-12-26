use crate::links::{loader_paint, paired, IMAGE_ROWS};
use crate::{dynamic, dynamic_images, APPKIT_LITERAL_COLOURS};
use exact_core_plan::{
    paint::PaintUnit, tabs, Links, SourceLinks, StyleColumn, StyleUnit, DYNAMIC_SOURCES,
    FULL_THEME, IMAGES, IMAGE_ERRORS, TABS,
};
use exact_plan::Plan;

pub const DATA: SourceLinks = DYNAMIC_SOURCES
    .with_viewport()
    .with_geometry()
    .with_host_facts()
    .with_page();

pub(super) fn source_readers(
    selectors: &mut String,
    plan: &Plan,
    admission: &exact_core_plan::Admission,
) {
    if !plan.visit_inputs.is_empty() {
        selectors.push_str(".with_visit_inputs()");
    }
    if !plan.resource_pages.is_empty() {
        selectors.push_str(".with_pages()");
    }
    if plan
        .mutations
        .iter()
        .any(|m| plan.slot(m.slot).owner.is_some())
    {
        selectors.push_str(".with_mutation_owners()");
    }
    if !plan.mutation_failures.is_empty() {
        selectors.push_str(".with_failures()");
    }
    if plan.reads_split() {
        selectors.push_str(".with_split_reads()");
    } else if admission.used.contains_key("resource.exactViewport") {
        selectors.push_str(".with_viewport()");
    }
    if admission.used.contains_key("resource.exactGeometry")
        || admission.used.contains_key("resource.exactNativeChain")
    {
        selectors.push_str(".with_geometry()");
    }
}

pub(super) const fn dynamic_theme(
    mut theme: exact_core_plan::ThemeLink,
) -> exact_core_plan::ThemeLink {
    theme.batch = Some(crate::style::theme_batch::run);
    theme
}

/// Dynamic windows on Apple, Linux and Windows present split routes.
pub const fn dynamic_window(column: StyleColumn, images: bool) -> Links {
    let links = if images {
        dynamic_images(column)
    } else {
        dynamic(column)
    };
    split_readers(links, false)
}

/// A Mac development archive reads the values of the plan it opens with the readers that
/// decide what a release links. Its session is in the web column, as a release's is.
pub const fn appkit_development(images: bool) -> Links {
    const fn read(base: Links, paint: Option<&'static PaintUnit>) -> StyleUnit {
        let release = APPKIT_LITERAL_COLOURS.styles.unwrap();
        StyleUnit {
            metric: release.metric,
            parse: release.parse,
            paint,
            ..*base.styles.unwrap()
        }
    }
    const PLAIN: Links = dynamic(StyleColumn::Web);
    const PICTURES: Links = dynamic_images(StyleColumn::Web);
    if images {
        Links {
            styles: Some(
                &const {
                    read(
                        PICTURES,
                        Some(&const { paired(loader_paint::<IMAGE_ROWS, true>()) }),
                    )
                },
            ),
            ..PICTURES
        }
    } else {
        Links {
            styles: Some(&const { read(PLAIN, APPKIT_LITERAL_COLOURS.styles.unwrap().paint) }),
            ..PLAIN
        }
    }
}

/// A window can load a different plan on the next launch. Only per-app
/// products select the reader from the current plan.
pub const fn split_readers(mut links: Links, accounts: bool) -> Links {
    links.data = Some(if accounts {
        &const { DATA.with_accounts().with_split_reads() }
    } else {
        &const { DATA.with_split_reads() }
    });
    links
}

/// Use the same links for preview admission and session startup (LLP 1258.003).
pub fn development(plan: &Plan, column: StyleColumn, accounts: bool) -> Links {
    let base = split_readers(dynamic(column), accounts);
    Links {
        theme: Some(dynamic_theme(FULL_THEME)),
        property_mask: (base.property_mask & !TABS) | tabs(plan) | IMAGES | IMAGE_ERRORS,
        ..base
    }
}

#[cfg(test)]
#[path = "development_tests.rs"]
mod tests;
