//! A plan without an account partition links no account code (P9): no crate a host links for
//! one reaches the account link, the sign-in flow or the credential store through its normal
//! dependencies. The probe reads each manifest's path dependencies, the only way a workspace
//! crate links another. The account link in turn names none of the crates that run `app.ts`.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ACCOUNT: [&str; 4] = [
    "exact-apple-auth",
    "exact-auth-door",
    "exact-auth-oauth",
    "exact-secrets",
];

/// The crates every other plan's hosts link: the engines, the origin start, the
/// session and its hosts, the Apple session and its opt-in delivery unit among them.
const HOSTS: [&str; 10] = [
    "engine/core-engine",
    "engine/origin",
    "engine/origin-start",
    "session",
    "session/host",
    "session/web",
    "session/ios",
    "apple/origin",
    "apple",
    "apple/delivery",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// A normal path dependency: its directory and the features its line asks for.
type Dep = (PathBuf, Vec<String>);

/// The strings of an array, or none.
fn strings(value: Option<&toml::Value>) -> Vec<String> {
    let items = value.and_then(|v| v.as_array()).into_iter().flatten();
    items.map(|v| v.as_str().unwrap().to_owned()).collect()
}

/// A manifest's package name and the normal path dependencies it links with `features` on. An
/// optional one counts when one of them, or a default feature, turns it on.
fn manifest(dir: &Path, features: &[String]) -> (String, Vec<Dep>) {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let text: toml::Table = text.parse().unwrap();
    let mut on = BTreeSet::new();
    let mut next = [features, &["default".to_owned()]].concat();
    while let Some(feature) = next.pop() {
        if on.insert(feature.clone()) {
            next.extend(strings(text.get("features").and_then(|f| f.get(&feature))));
        }
    }
    let targets = text.get("target").and_then(|t| t.as_table());
    let tables = targets.into_iter().flat_map(|t| t.values());
    let tables = tables.filter_map(|t| t.get("dependencies"));
    let mut deps = Vec::new();
    for (key, dep) in tables
        .chain(text.get("dependencies"))
        .flat_map(|t| t.as_table().unwrap())
    {
        let Some(path) = dep.get("path") else {
            continue;
        };
        let optional = dep.get("optional").and_then(|o| o.as_bool()) == Some(true);
        if optional && !on.contains(key) && !on.contains(&format!("dep:{key}")) {
            continue;
        }
        let mut asked = strings(dep.get("features"));
        asked.extend(on.iter().filter_map(|f| {
            let (name, feature) = f.split_once('/')?;
            (name.trim_end_matches('?') == key).then(|| feature.to_owned())
        }));
        let path = dir.join(path.as_str().unwrap());
        deps.push((path.canonicalize().unwrap(), asked));
    }
    let name = text["package"]["name"].as_str().unwrap();
    (name.to_owned(), deps)
}

/// Every package `dir` links, itself included. What only the Apple builder links stays on the
/// developer's computer: it checks an account's settings with the code that reads them.
fn closure(dir: &Path) -> BTreeSet<String> {
    let (mut seen, mut names) = (BTreeSet::new(), BTreeSet::new());
    let mut next = vec![(dir.canonicalize().unwrap(), Vec::new())];
    while let Some(dep) = next.pop() {
        if !seen.insert(dep.clone()) {
            continue;
        }
        let (name, deps) = manifest(&dep.0, &dep.1);
        names.insert(name);
        next.extend(
            deps.into_iter()
                .filter(|(dir, _)| !dir.ends_with("apple/tool")),
        );
    }
    names
}

fn account_code(dir: &Path) -> Vec<&'static str> {
    let linked = closure(dir);
    ACCOUNT
        .into_iter()
        .filter(|name| linked.contains(*name))
        .collect()
}

#[test]
fn hosts_of_a_plan_without_an_account_partition_link_no_account_code() {
    for host in HOSTS {
        let linked = account_code(&root().join(host));
        assert!(linked.is_empty(), "{host} links {linked:?}");
    }
}

#[test]
fn seeded_a_host_that_links_the_account_link_is_seen() {
    // The seed: the core engine's own crate, as if it linked the account link.
    let calls = root().join("engine/core-engine");
    let text = std::fs::read_to_string(calls.join("Cargo.toml")).unwrap();
    let door = root().join("auth/door");
    let text = text
        .replace("path = \"", &format!("path = \"{}/", calls.display()))
        .replace(
            "[dependencies]\n",
            &format!(
                "[dependencies]\nexact-auth-door = {{ path = \"{}\" }}\n",
                door.display()
            ),
        );
    let seeded = tempfile::tempdir().unwrap();
    std::fs::write(seeded.path().join("Cargo.toml"), text).unwrap();
    assert!(account_code(&calls).is_empty());
    assert_eq!(account_code(seeded.path()), ACCOUNT[1..]);
}

#[test]
fn seeded_an_apple_session_that_links_the_sign_in_unit_is_seen() {
    let session = root().join("apple");
    let text = std::fs::read_to_string(session.join("Cargo.toml")).unwrap();
    let unit = root().join("apple/auth");
    let text = text
        .replace("path = \"", &format!("path = \"{}/", session.display()))
        .replace(
            "[dependencies]\n",
            &format!(
                "[dependencies]\nexact-apple-auth = {{ path = \"{}\" }}\n",
                unit.display()
            ),
        );
    let seeded = tempfile::tempdir().unwrap();
    std::fs::write(seeded.path().join("Cargo.toml"), text).unwrap();
    assert!(account_code(&session).is_empty());
    let linked = account_code(seeded.path());
    assert_eq!(
        linked,
        ["exact-apple-auth", "exact-auth-oauth", "exact-secrets"]
    );
}

/// The crates that carry `app.ts` to ibex3, which the account link never links (P9).
const MODULE_CRATES: [&str; 4] = [
    "exact-js-ibex",
    "exact-js-ibex-compile",
    "exact-js-ts-build",
    "exact-engine-js-carrier",
];

/// Every module crate `manifest` names as a dependency, in any section and any form: `name =
/// …`, `name.workspace = true` or a `[….name]` table.
fn module_crates(manifest: &str) -> Vec<&'static str> {
    let key = |line: &str| match line.trim().strip_prefix('[') {
        Some(table) => table
            .trim_end_matches(']')
            .rsplit('.')
            .next()
            .map(str::to_owned),
        None => line.split_once('=').map(|(name, _)| name.to_owned()),
    };
    let names: Vec<String> = manifest
        .lines()
        .filter_map(key)
        .map(|name| {
            name.trim()
                .split('.')
                .next()
                .unwrap_or("")
                .trim_matches(['"', '\''])
                .to_owned()
        })
        .collect();
    MODULE_CRATES
        .into_iter()
        .filter(|module| names.iter().any(|name| name == module))
        .collect()
}

fn door_manifest() -> String {
    std::fs::read_to_string(root().join("auth/door/Cargo.toml")).unwrap()
}

#[test]
fn the_account_link_links_no_module_runtime() {
    assert_eq!(module_crates(&door_manifest()), Vec::<&str>::new());
}

#[test]
fn seeded_account_link_with_a_module_runtime_is_refused() {
    let manifest = door_manifest();
    assert_eq!(manifest.matches("[dependencies]\n").count(), 1);
    for (line, linked) in [
        (
            "exact-js-ibex = { path = \"../../js/ibex\" }",
            "exact-js-ibex",
        ),
        ("exact-js-ibex.workspace = true", "exact-js-ibex"),
        ("exact-js-ts-build.workspace = true", "exact-js-ts-build"),
        ("'exact-js-ibex' = { workspace = true }", "exact-js-ibex"),
        (
            "\"exact-js-ibex-compile\" = { path = \"../../js/ibex-compile\" }",
            "exact-js-ibex-compile",
        ),
        (
            "[dependencies.exact-engine-js-carrier]\npath = \"../../engine/js-carrier\"",
            "exact-engine-js-carrier",
        ),
    ] {
        let seeded = manifest.replace("[dependencies]\n", &format!("[dependencies]\n{line}\n"));
        assert_eq!(module_crates(&seeded), [linked], "{line}");
    }
}

#[test]
fn seeded_an_optional_account_link_counts_once_a_feature_turns_it_on() {
    let (seeded, door) = (tempfile::tempdir().unwrap(), root().join("auth/door"));
    let write = |default: &str| {
        let text = format!(
            "[package]\nname = \"seed\"\n[features]\ndefault = [{default}]\n\
             account = [\"dep:exact-auth-door\"]\n[dependencies]\n\
             exact-auth-door = {{ path = \"{}\", optional = true }}\n",
            door.display()
        );
        std::fs::write(seeded.path().join("Cargo.toml"), text).unwrap();
        account_code(seeded.path())
    };
    assert!(write("").is_empty());
    assert_eq!(write("\"account\""), ACCOUNT[1..]);
}
