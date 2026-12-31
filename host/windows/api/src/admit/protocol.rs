use super::*;
use sha2::{Digest, Sha256};

/// The engine compares the plan's own schema digest when it admits the plan.
pub(crate) fn digest(runner: Runner, decorations: bool) -> String {
    runner_digest(runner, STANDARD, decorations)
}

fn runner_digest(_runner: Runner, standard: &[&str], decorations: bool) -> String {
    let fields = if decorations { "field decorations" } else { "" };
    let lists =
        format!("{ANY:?}{ONLY:?}{VALUES:?}{PROPS:?}{FIELD:?}{IMAGE:?}{VECTOR:?}{FRAME:?}{UNFRAMED:?}{MENU:?}{NODES:?}{CONTROLS:?}{FIELDS:?}{EVENTS:?}{COMMANDS:?}{GRANTS:?}{standard:?}{fields}");
    #[cfg(feature = "video")]
    let lists = if _runner == Runner::Video {
        format!("{lists}{VIDEO:?}{MEDIA_EVENTS:?}{SEEK:?}")
    } else {
        lists
    };
    Sha256::digest(lists)[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn runners_that_lack_a_rule_have_a_different_protocol() {
    for rule in [
        "setMode",
        "hover records",
        "popover panels and submenus",
        "a color input and a select in showPicker, and showPicker from a key",
    ] {
        let mut earlier = STANDARD.to_vec();
        earlier.retain(|&entry| entry != rule);
        for runner in [Runner::Plain, Runner::Standard] {
            for decorations in [false, true] {
                assert_ne!(
                    digest(runner, decorations),
                    runner_digest(runner, &earlier, decorations),
                    "{rule}"
                );
            }
        }
    }
}
