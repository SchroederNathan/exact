//! Which hosts refuse a name wherever an app writes it, from the links that `exact check`
//! inspects an app with. A host can still refuse one value of a name, or one place for it.
//! The Linux and Windows hosts choose their links in crates that depend on this one.

use super::rows_of;
use contract_lower::tags::AttrTarget;
use exact_core_plan::{AdmissionHost, Links};
use std::sync::OnceLock;

/// The hosts whose links the compiler has, each with the name a reader knows.
const HOSTS: [(&str, &str); 3] = [("ios", "iOS"), ("macos", "macOS"), ("android", "Android")];

fn links() -> &'static [(&'static str, Links, AdmissionHost)] {
    static LINKS: OnceLock<Vec<(&str, Links, AdmissionHost)>> = OnceLock::new();
    LINKS.get_or_init(|| {
        // A plan selects the link that writes to the clipboard.
        let copies = "component App:\n  action copy:\n    copyText(\"a\")\n  view:\n    button \"Copy\" press=copy\n";
        let plan = contract::compile(copies).expect("a button that copies compiles");
        let of = |(host, name)| {
            let (links, presenter) = contract::target_links(host, &plan);
            (name, links, presenter)
        };
        HOSTS.into_iter().map(of).collect()
    })
}

/// The hosts for which `takes` is false, given whether each answers a key.
fn refusing(takes: impl Fn(&dyn Fn(&str) -> bool) -> bool) -> Vec<&'static str> {
    let hosts = links().iter();
    let hosts = hosts.filter(|(_, links, host)| !takes(&|key| links.answers(*host, key)));
    hosts.map(|(name, ..)| *name).collect()
}

/// The hosts that refuse the attribute `name`. A shorthand writes each of its rows.
pub(super) fn of_attribute(name: &str, target: &AttrTarget) -> Vec<&'static str> {
    let keys: Vec<_> = match target {
        AttrTarget::Prop(id) | AttrTarget::InvertedBoolProp(id) => {
            vec![format!("prop.{}", id.name())]
        }
        AttrTarget::Handler(event) => vec![format!("handlers.event.{event}")],
        _ => (rows_of(name, target).iter())
            .map(|row| format!("style.{}", row.name()))
            .collect(),
    };
    refusing(|answers| keys.iter().all(|key| answers(key)))
}

/// The hosts that refuse the command `name` in each of its forms.
pub(super) fn of_command(name: &str) -> Vec<&'static str> {
    // These have no key of their own: a pane is a slot, and a picture goes to the clipboard link.
    if matches!(name, "showPane" | "hidePane" | "copyImage") {
        return Vec::new();
    }
    let forms = ["", ".window", ".page", ".text"].map(|form| format!("command.{name}{form}"));
    let sent = ["send.", "send.@"].map(|send| format!("{send}{name}"));
    refusing(|answers| forms.iter().chain(&sent).any(|key| answers(key)))
}

/// The hosts that refuse a call of the standard function `name`.
pub(super) fn of_function(name: &str) -> Vec<&'static str> {
    use exact_plan::Stdlib;
    match Stdlib::from_name(name) {
        // These two compile to loops.
        None | Some(Stdlib::Map | Stdlib::Filter) => Vec::new(),
        Some(_) => refusing(|answers| answers(&format!("stdlib.{name}"))),
    }
}

/// The line that names them, or none.
pub(super) fn line(name: &str, hosts: &[&str]) -> Option<String> {
    let names = match hosts {
        [] => return None,
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    let place = match contract_lower::vocab::in_state_block(name) {
        true => " outside `:hover:` and `:focus-visible:`",
        false => "",
    };
    Some(format!(
        "refused by {names}{place}. For Linux and Windows, run `exact check`"
    ))
}
