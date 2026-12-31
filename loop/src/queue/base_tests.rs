use super::*;
use crate::tests::Repo;

fn head(repo: &Repo, name: &str) -> String {
    commit(repo.directory.path(), name).unwrap()
}

#[test]
fn the_gate_compares_a_branch_with_where_it_left_main() {
    let repo = Repo::new();
    let root = repo.directory.path();
    assert_eq!(for_gate(root).unwrap(), "main", "a repository without origin keeps its local main");

    let left = head(&repo, "HEAD");
    repo.command(&["git", "checkout", "-qb", "elsewhere"]);
    repo.write("spare/later.txt", "later\n");
    repo.commit();
    repo.command(&["git", "update-ref", REMOTE, "HEAD"]);
    repo.command(&["git", "checkout", "-qb", "lane/fixture", &left]);
    repo.write("leaf/change.txt", "change\n");
    assert_eq!(for_gate(root).unwrap(), left, "an edit before the first commit");
    repo.commit();
    assert_eq!(for_gate(root).unwrap(), left, "a branch that main has passed");
}

#[test]
fn the_gate_compares_a_clean_main_with_the_commit_before_it() {
    let repo = Repo::new();
    let root = repo.directory.path();
    let before = head(&repo, "HEAD");
    repo.write("leaf/change.txt", "change\n");
    repo.commit();
    repo.command(&["git", "update-ref", REMOTE, "HEAD"]);
    assert_eq!(for_gate(root).unwrap(), before);
    repo.write("leaf/change.txt", "edit\n");
    assert_eq!(for_gate(root).unwrap(), head(&repo, "HEAD"));
}

#[test]
fn the_gate_refuses_a_main_whose_parent_is_missing() {
    let repo = Repo::new();
    let root = repo.directory.path();
    let orphan = crate::test_environment::command_in("git", root)
        .args(["-c", "user.name=Fixture", "-c", "user.email=fixture.invalid", "commit-tree"])
        .args(["HEAD^{tree}", "-m", "A shallow checkout has no parent."])
        .output()
        .unwrap();
    let orphan = String::from_utf8(orphan.stdout).unwrap();
    repo.command(&["git", "checkout", "-q", "--detach", orphan.trim()]);
    repo.command(&["git", "update-ref", REMOTE, "HEAD"]);
    let refusal = for_gate(root).unwrap_err();
    assert!(refusal.contains("pass --base"), "{refusal}");
}
