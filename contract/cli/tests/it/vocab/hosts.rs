//! `vocab` names the hosts that refuse a name, from the links that `exact check` inspects with.

use super::{stdout, vocab};
use serde_json::Value;

const HOSTS: [(&str, &str); 3] = [("ios", "iOS"), ("macos", "macOS"), ("android", "Android")];

pub(crate) fn json(args: &[&str]) -> Value {
    serde_json::from_str(&stdout(&vocab(&[args, &["--json"]].concat()))).unwrap()
}

pub(crate) fn refused_by(entry: &Value) -> Vec<&str> {
    let hosts = entry["refusedBy"].as_array().into_iter().flatten();
    hosts.map(|host| host.as_str().unwrap()).collect()
}

/// How many keys `host` refuses in `page`, or none if the page does not compile.
fn refusals(host: &str, page: &str) -> Option<usize> {
    let plan = contract::compile(page).ok()?;
    let (links, target) = contract::target_links(host, &plan);
    let admission = links.admit_on(target, &plan, |_, _| {}).unwrap();
    Some(admission.missing.len())
}

/// Pages that differ only in the attribute `name`, on each element and with each value it may take.
fn pages(name: &str) -> impl Iterator<Item = String> + '_ {
    const ELEMENTS: [&str; 5] = [
        "column@:\n      text \"a\"",
        "scroll height=9@:\n      text \"a\"",
        "text \"a\"@",
        "textarea value=\"a\" aria-label=\"a\"@",
        "video src=\"https://example.com/a.mp4\"@",
    ];
    const VALUES: [&str; 14] = [
        "act",
        "\"none\"",
        "\"auto\"",
        "\"normal\"",
        "\"1px\"",
        "\"red\"",
        "1",
        "\"column\"",
        "\"avoid\"",
        "\"isolate\"",
        "\"multiply\"",
        "\"fixed\"",
        "\"blur(2px)\"",
        "\"hidden\"",
    ];
    ELEMENTS.into_iter().flat_map(move |element| {
        VALUES.into_iter().map(move |value| {
            let view = element.replace('@', &format!(" {name}={value}"));
            format!(
                "component App:\n  state n = 0\n  action act:\n    n = 1\n  view:\n    {view}\n"
            )
        })
    })
}

#[test]
fn a_name_says_which_hosts_refuse_it() {
    for (name, hosts) in [
        ("elementFromPoint", "iOS and macOS"),
        ("overscroll-behavior-x", "iOS, macOS and Android"),
        ("requestFullscreen", "iOS and Android"),
        (
            "outline-width",
            "iOS, macOS and Android outside `:hover:` and `:focus-visible:`",
        ),
    ] {
        let text = stdout(&vocab(&[name]));
        assert!(
            text.contains(&format!(
                "  refused by {hosts}. For Linux and Windows, run `exact check`"
            )),
            "{text}"
        );
    }
    for name in [
        "width",
        "press",
        "frame",
        "map",
        "copyText",
        "requestPermission",
        "-webkit-touch-callout",
    ] {
        let text = stdout(&vocab(&[name]));
        assert!(!text.contains("refused by"), "{text}");
    }
    let hosts = |name: &str, part: &str| json(&[name])[part]["refusedBy"].clone();
    assert_eq!(
        hosts("elementFromPoint", "function"),
        serde_json::json!(["iOS", "macOS"])
    );
    assert_eq!(
        hosts("wheel", "attribute"),
        serde_json::json!(["iOS", "Android"])
    );
}

#[test]
fn a_page_with_a_refused_attribute_is_refused_by_the_hosts_it_names() {
    let all = json(&[]);
    let mut tried = 0;
    for attribute in all["attributes"].as_array().unwrap() {
        let name = attribute["name"].as_str().unwrap();
        let refused = refused_by(attribute);
        if refused.is_empty() {
            continue;
        }
        let Some(page) = pages(name).find(|page| contract::compile(page).is_ok()) else {
            continue;
        };
        tried += 1;
        for (host, _) in HOSTS.iter().filter(|(_, shown)| refused.contains(shown)) {
            assert_ne!(
                refusals(host, &page),
                Some(0),
                "{host} takes `{name}`:\n{page}"
            );
        }
    }
    assert!(tried > 60, "only {tried} names were tried");
}
