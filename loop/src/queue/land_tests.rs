use super::*;
use crate::tests::Repo;

#[test]
fn a_landing_replaces_only_what_its_branch_holds_or_held() {
    let repo = Repo::new();
    let root = repo.directory.path();
    let state = |value: u8, message: &str| {
        repo.write("leaf/src/lib.rs", &format!("pub fn value() -> u8 {{ {value} }}\n"));
        repo.commit();
        repo.command(&["git", "commit", "-q", "--amend", "-m", message]);
        git(root, &["rev-parse", "HEAD"]).unwrap()
    };
    repo.command(&["git", "checkout", "-qb", "lane/fixture"]);
    let replaced = state(2, "Replaced later.");
    repo.command(&["git", "reset", "-q", "--hard", "HEAD^"]);
    let missing = "0".repeat(40);
    let pushed = state(3, &format!("A landing from another checkout.\n\nLanding-Of: {missing}"));
    let submitted = state(4, "Continues that landing.");
    repo.command(&["git", "checkout", "-q", "-b", "elsewhere", "main"]);
    let own_push = state(5, &format!("An earlier landing.\n\nLanding-Of: {replaced}"));
    let foreign = state(6, &format!("Another session.\n\nLanding-Of: {missing}"));

    let states = [replaced.clone(), submitted.clone()];
    let own = |commit: &str| own(root, &submitted, &states, commit).unwrap();
    for commit in [&replaced, &pushed, &submitted, &own_push] {
        assert!(own(commit), "{commit}");
    }
    assert!(!own(&foreign));
}
