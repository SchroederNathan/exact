//! `lower-unshown-app`: the file's first component is the root, and the app that the author
//! meant stands below it, so only a part of the app shows.
//!
//! The component meant is `App`, or else one that no other component uses and that draws the
//! root. A component that is unused for another reason is not named, and neither is one of
//! another file.

use crate::lint::{reached, shown};
use crate::LowerError;
use contract_syntax::{File, Node};

/// The warning for a parsed file. Beside a type error it can name the cause: the parts of the app
/// that only a root may have are refused in a component below it.
pub fn unshown_app(file: &File) -> Option<LowerError> {
    const APP: &str = "App";
    let (root, below) = file.components.split_first()?;
    if below.is_empty() || root.declared_name() == APP {
        return None;
    }
    let shown = shown(file);
    let own = |i: &usize| !shown[*i] && file.components[*i].span.source_id == root.span.source_id;
    let used = |name: &str| {
        (file.components.iter().flat_map(|c| Node::walk(&c.view)))
            .any(|node| matches!(node, Node::Use { name: used, .. } if used == name))
    };
    let unshown = || (1..file.components.len()).filter(own);
    let meant = unshown()
        .find(|i| file.components[*i].declared_name() == APP)
        .or_else(|| {
            unshown().find(|i| !used(&file.components[*i].name) && reached(file, vec![*i])[0])
        });
    let meant = &file.components[meant?];
    let (meant_name, root_name) = (meant.declared_name(), root.declared_name());
    Some(LowerError {
        id: "lower-unshown-app",
        message: format!(
            "nothing shows `{meant_name}`: the app opens the first component in the file, which is `{root_name}`. Move `{meant_name}` above `{root_name}`"
        ),
        span: meant.span,
    })
}
