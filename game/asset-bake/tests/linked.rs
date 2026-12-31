//! No game links the bake (LLP 1183.006 B4): the only crate of the workspace that
//! depends on it through a normal edge is the tool that runs it, the scene
//! checker, which no game links (its own `tests/linked.rs`). The glTF reader is
//! linked by the bake, by the module that a page fetches with a person's first
//! GLB, and by a game only when it converts models while it runs (LLP 1183.007 L6).

use std::process::Command;

/// The crates `cargo tree --invert` names as depending on the first through
/// normal edges, other than the tool's own.
fn dependents<'a>(tree: &'a str, tool: &[&str]) -> Vec<&'a str> {
    let lines = tree
        .lines()
        .filter(|l| !l.starts_with('0') && !l.trim().is_empty());
    let lines = lines.map(|l| l.trim_start_matches(|c: char| c.is_ascii_digit()));
    lines
        .filter(|l| !tool.contains(&l.split(' ').next().unwrap()))
        .collect()
}

fn inverted(package: &str) -> String {
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.toml");
    let out = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "-q",
            "-e",
            "normal",
            "--prefix",
            "depth",
        ])
        .args(["--manifest-path", manifest, "-i", package])
        .output()
        .expect("cargo runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8(out.stdout).expect("UTF-8");
    assert!(tree.starts_with(&format!("0{package} ")), "{tree}");
    tree
}

#[test]
fn no_crate_but_the_tool_depends_on_the_bake() {
    let tree = inverted("exact-game-asset-bake");
    assert!(tree.contains("1exact-game-scene-text "), "{tree}");
    assert_eq!(dependents(&tree, &["exact-game-scene-text"]), [""; 0]);
}

#[test]
fn no_crate_but_the_bake_and_the_pages_module_depends_on_the_converter() {
    let tree = inverted("exact-game-glb");
    assert!(tree.contains("1exact-game-asset-bake "), "{tree}");
    let tool = [
        "exact-game-asset-bake",
        "exact-game-scene-text",
        "exact-game-glb-web",
    ];
    assert_eq!(dependents(&tree, &tool), [""; 0]);
}

#[test]
fn seeded_a_game_that_depends_on_it_is_refused() {
    let tree =
        "0exact-game-asset-bake v0.1.0\n1exact-game-scene-text v0.1.0\n1exact-game-belfry v0.1.0\n";
    assert_eq!(
        dependents(tree, &["exact-game-scene-text"]),
        ["exact-game-belfry v0.1.0"]
    );
}
