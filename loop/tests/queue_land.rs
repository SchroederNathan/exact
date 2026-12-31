//! `queue land` against a bare `origin` and a stand-in for `gh` that merges as GitHub does:
//! by squash, onto the current `main`, without the `union` driver.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

mod support;

const GH: &str = r#"#!/bin/sh
set -eu
cd "$ORIGIN"
[ ! -e fail ] || { cat fail >&2; exit 1; }
verb="$1 $2"
shift 2
head= match= subject= body=
while [ $# -gt 0 ]; do
    case $1 in
        --head) head=$2; shift ;;
        --match-head-commit) match=$2; shift ;;
        --subject) subject=$2; shift ;;
        --body-file) body=$(cat "$2"); shift ;;
        --title) subject=$2; shift ;;
    esac
    shift
done
case $verb in
    'pr list')
        [ -e pr ] && echo '[{"url":"https://example.invalid/pr/1","isDraft":false}]' || echo '[]' ;;
    'pr create')
        printf '%s' "$head" >pr
        echo 'https://example.invalid/pr/1' ;;
    'pr merge')
        if [ -e before-merge ]; then sh ./before-merge; fi
        tip=$(git rev-parse "refs/heads/$(cat pr)")
        [ "$tip" = "$match" ] || { echo 'Head branch was modified' >&2; exit 1; }
        main=$(git rev-parse refs/heads/main)
        tree=$(GIT_ATTR_SOURCE=$(git mktree </dev/null) git merge-tree --write-tree "$main" "$tip") ||
            { echo 'Pull request is not mergeable' >&2; exit 1; }
        commit=$(printf '%s\n\n%s\n' "$subject" "$body" | git commit-tree "$tree" -p "$main")
        git update-ref refs/heads/main "$commit" "$main"
        echo "$commit" >merged ;;
    'pr view')
        tip=$(git rev-parse "refs/heads/$(cat pr)")
        if [ -e merged ]; then
            state=MERGED commit="{\"oid\":\"$(cat merged)\"}"
        else
            state=OPEN commit=null
        fi
        printf '{"state":"%s","mergeCommit":%s,"headRefOid":"%s"}\n' "$state" "$commit" "$tip" ;;
esac
"#;

/// Builds a checker that names the rules it was built from.
const CARGO: &str = r#"#!/bin/sh
set -eu
while [ $# -gt 0 ]; do
    case $1 in
        --target-dir) target=$2 ;;
        --manifest-path) rules=$(cat "$(dirname "$2")/src/rules") ;;
    esac
    shift
done
mkdir -p "$target" && cd "$target"
mkdir -p debug && cd debug
printf '#!/bin/sh\necho "%s: $*"\n' "$rules" >exact-loop
chmod +x exact-loop
"#;

struct Fixture {
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self { directory: tempfile::tempdir().unwrap() };
        fs::create_dir_all(fixture.path("tools")).unwrap();
        fixture.tool("tools/gh", GH);
        fs::write(fixture.path("deny.txt"), "private\tzanzibar\n").unwrap();
        fs::write(fixture.path("message.txt"), "Return the new value\n\nThe body.\n").unwrap();
        fixture.git("", &["init", "-q", "--bare", "-b", "main", "origin"]);
        fixture.git("", &["init", "-q", "-b", "main", "work"]);
        support::isolate_cargo(&fixture.path("work"));
        fixture.write("work", ".gitignore", "target/\n");
        fixture.write("work", ".gitattributes", "app/list.txt merge=union\n");
        fixture.write("work", "app/value.txt", "one\n");
        fixture.write("work", "app/list.txt", "first\n");
        fixture.write("work", "other/value.txt", "one\n");
        let rows = [(".gitignore", "app"), (".gitattributes", "app"), ("app", "app")]
            .into_iter()
            .chain([("other", "other"), ("owners.toml", "app")])
            .map(|(path, owner)| format!("[[owner]]\npath = {path:?}\nowner = {owner:?}\n"));
        fixture.write("work", "owners.toml", &rows.collect::<String>());
        fixture.commit("work", "The fixture starts.");
        let origin = fixture.path("origin");
        fixture.git("work", &["remote", "add", "origin", origin.to_str().unwrap()]);
        fixture.git("work", &["push", "-q", "origin", "main"]);
        fixture.git("work", &["checkout", "-q", "-b", "lane/app"]);
        fixture
    }

    fn tool(&self, path: &str, text: &str) {
        fs::write(self.path(path), text).unwrap();
        fs::set_permissions(self.path(path), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn git(&self, directory: &str, args: &[&str]) -> String {
        let output = support::command_in("git", &self.path(directory))
            .args(["-c", "user.name=Fixture", "-c", "user.email=fixture.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    fn write(&self, directory: &str, path: &str, text: &str) {
        let path = self.path(directory).join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self, directory: &str, message: &str) -> String {
        self.git(directory, &["add", "."]);
        self.git(directory, &["commit", "-qm", message]);
        self.git(directory, &["rev-parse", "HEAD"])
    }

    /// Another lane lands on `origin` a change to `path`.
    fn elsewhere(&self, path: &str, text: &str) {
        let origin = self.path("origin");
        let clone = self.path("clone");
        if !clone.exists() {
            self.git("", &["clone", "-q", origin.to_str().unwrap(), "clone"]);
        }
        self.git("clone", &["pull", "-q", "--ff-only"]);
        self.write("clone", path, text);
        self.commit("clone", "Another lane lands.");
        self.git("clone", &["push", "-q", "origin", "main"]);
    }

    /// Prepares the same, to happen once when `gh` is asked to merge.
    fn elsewhere_before_merge(&self, path: &str, text: &str) {
        self.git("work", &["branch", "-f", "saved", "origin/main"]);
        let before = self.git("origin", &["rev-parse", "main"]);
        self.elsewhere(path, text);
        let after = self.git("origin", &["rev-parse", "main"]);
        self.git("origin", &["update-ref", "refs/heads/main", &before]);
        let script = format!("rm before-merge\ngit update-ref refs/heads/main {after}\n");
        fs::write(self.path("origin/before-merge"), script).unwrap();
    }

    fn queue(&self, verb: &str, extra: &[&str]) -> serde_json::Value {
        self.queue_with(verb, "lane/app", extra, None)
    }

    fn queue_with(
        &self,
        verb: &str,
        branch: &str,
        extra: &[&str],
        checker: Option<&str>,
    ) -> serde_json::Value {
        let path = std::env::var("PATH").unwrap();
        let output = support::command_in(env!("CARGO_BIN_EXE_exact-loop"), &self.path("work"))
            .args(["queue", verb, branch, "--message-file"])
            .envs(checker.map(|from| ("EXACT3_QUEUE_CHECKER", from)))
            .arg(self.path("message.txt"))
            .arg("--cache")
            .arg(self.path("cache"))
            .arg("--deny")
            .arg(self.path("deny.txt"))
            .args(extra)
            .env("PATH", format!("{}:{path}", self.path("tools").display()))
            .env("ORIGIN", self.path("origin"))
            .env("GIT_AUTHOR_NAME", "Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture.invalid")
            .output()
            .unwrap();
        let verdict: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(verdict["passed"], output.status.success(), "{output:?}");
        verdict
    }

    fn main(&self, path: &str) -> String {
        self.git("origin", &["show", &format!("main:{path}")])
    }
}

fn reasons(verdict: &serde_json::Value) -> String {
    let failures = verdict["failures"].as_array().unwrap();
    failures.iter().map(|f| f["reason"].as_str().unwrap()).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_branch_lands_while_main_moves_and_merges_nothing_into_itself() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    let tip = fixture.commit("work", "Work in progress.");
    fixture.elsewhere("other/value.txt", "two\n");
    fixture.elsewhere_before_merge("other/value.txt", "three\n");
    let verdict = fixture.queue("land", &[]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    assert_eq!(verdict["landed"], fixture.git("origin", &["rev-parse", "main"]));
    assert_eq!(verdict["attempts"], 1);
    assert_eq!(fixture.main("app/value.txt"), "two");
    assert_eq!(fixture.main("other/value.txt"), "three");
    let message = fixture.git("origin", &["show", "-s", "--format=%B", "main"]);
    assert_eq!(message, "Return the new value\n\nThe body.");
    assert_eq!(fixture.git("work", &["rev-parse", "lane/app"]), tip);
}

#[test]
fn a_conflict_that_appears_during_the_landing_names_its_path() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    fixture.elsewhere_before_merge("app/value.txt", "three\n");
    let verdict = fixture.queue("land", &[]);
    assert_eq!(verdict["passed"], false);
    assert!(reasons(&verdict).starts_with("merge-conflict:"), "{verdict}");
    assert!(reasons(&verdict).contains("app/value.txt"), "{verdict}");
    assert_eq!(fixture.main("app/value.txt"), "three");
}

#[test]
fn lines_that_both_sides_append_to_a_union_file_land() {
    let fixture = Fixture::new();
    fixture.write("work", "app/list.txt", "first\nours\n");
    fixture.commit("work", "Work in progress.");
    fixture.elsewhere("app/list.txt", "first\ntheirs\n");
    fixture.elsewhere_before_merge("app/list.txt", "first\ntheirs\nlater\n");
    let verdict = fixture.queue("land", &[]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    assert_eq!(verdict["attempts"], 2);
    let list = fixture.main("app/list.txt");
    for line in ["first", "ours", "theirs", "later"] {
        assert_eq!(list.lines().filter(|l| *l == line).count(), 1, "{list}");
    }
}

#[test]
fn a_landing_publishes_no_commit_of_the_branch() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "zanzibar\n");
    let private = fixture.commit("work", "Work in progress about zanzibar.");
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Remove it.");
    let verdict = fixture.queue("land", &[]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    let log = fixture.git("origin", &["log", "--all", "-p", "--format=%H %B"]);
    assert!(!log.contains("zanzibar") && !log.contains(&private), "{log}");
}

#[test]
fn a_second_landing_of_a_reworded_branch_follows_its_own_push_but_no_other() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    fixture.elsewhere_before_merge("app/value.txt", "three\n");
    assert_eq!(fixture.queue("land", &[])["passed"], false);
    fixture.git("work", &["reset", "-q", "--hard", "origin/main"]);
    fixture.write("work", "app/value.txt", "four\n");
    fixture.commit("work", "Resolve it.");

    let own = fixture.git("origin", &["rev-parse", "lane/app"]);
    fixture.git("clone", &["fetch", "-q", "origin"]);
    fixture.git("clone", &["checkout", "-q", "lane/app"]);
    fixture.write("clone", "app/value.txt", "another session\n");
    fixture.commit("clone", "Another session works on the branch.");
    fixture.git("clone", &["push", "-q", "origin", "lane/app"]);
    let refused = fixture.queue("land", &[]);
    assert!(reasons(&refused).contains("this branch never held"), "{refused}");

    fixture.git("origin", &["update-ref", "refs/heads/lane/app", &own]);
    let verdict = fixture.queue("land", &[]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    assert_eq!(fixture.main("app/value.txt"), "four");
}

#[test]
fn a_push_holds_no_main_but_the_one_that_was_checked() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    // A landing stops after its push, and main moves before the next one.
    fs::write(fixture.path("origin/fail"), "gh: log in first\n").unwrap();
    for other in ["two\n", "three\n"] {
        fixture.elsewhere("other/value.txt", other);
        let verdict = fixture.queue("land", &[]);
        assert!(reasons(&verdict).contains("log in first"), "{verdict}");
        let parents = fixture.git("origin", &["show", "-s", "--format=%P", "lane/app"]);
        assert_eq!(verdict["main"]["revision"], parents, "{verdict}");
    }
}

#[test]
fn a_landing_never_pushes_main() {
    let fixture = Fixture::new();
    let before = fixture.git("origin", &["rev-parse", "main"]);
    fixture.git("work", &["checkout", "-q", "main"]);
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "A commit on the local main.");
    let verdict = fixture.queue_with("land", "main", &["--owner", "app"], None);
    assert!(reasons(&verdict).contains("a branch other than main"), "{verdict}");
    assert_eq!(fixture.git("origin", &["rev-parse", "main"]), before);
}

#[test]
fn a_merge_of_another_commit_is_not_this_landing() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    let script =
        "rm before-merge\ngit update-ref refs/heads/lane/app main\ngit rev-parse main >merged\n";
    fs::write(fixture.path("origin/before-merge"), script).unwrap();
    let verdict = fixture.queue("land", &[]);
    assert!(reasons(&verdict).contains("another session landed the branch"), "{verdict}");
    assert_eq!(verdict["landed"], serde_json::Value::Null);
}

#[test]
fn a_checker_older_than_main_judges_nothing() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    let built = fixture.git("work", &["rev-parse", "origin/main"]);
    fixture.elsewhere("other/value.txt", "two\n");
    let check = |path: &str| {
        let from = format!("{built} {path}");
        fixture.queue_with("check", "lane/app", &["--admission"], Some(&from))
    };
    assert_eq!(check("app")["passed"], true);
    let verdict = check("other");
    assert!(reasons(&verdict).contains("the checker on main changed"), "{verdict}");
}

#[test]
fn a_landing_reports_the_override_that_admitted_it() {
    let fixture = Fixture::new();
    fixture.write("work", "other/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    let verdict = fixture.queue("land", &["--owner-override", "Both owners agreed"]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    assert_eq!(verdict["owner_override"], "Both owners agreed");
    assert!(verdict["overridden_rows"][0].as_str().unwrap().contains("other/value.txt"));
}

#[test]
fn the_main_of_origin_judges_a_branch_whatever_the_local_main_holds() {
    let fixture = Fixture::new();
    fixture.elsewhere("other/value.txt", "two\n");
    fixture.git("work", &["fetch", "-q", "origin"]);
    fixture.git("work", &["reset", "-q", "--hard", "origin/main"]);
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    // The local main lacks a change of another owner, which the branch holds.
    let verdict = fixture.queue("check", &["--admission"]);
    assert_eq!(verdict["passed"], true, "{verdict}");
    assert_eq!(verdict["main"]["revision"], fixture.git("origin", &["rev-parse", "main"]));

    let seeded = fixture.path("work").join(".git/refs/remotes/origin/main");
    assert!(seeded.is_file());
    fixture.git("work", &["remote", "remove", "origin"]);
    let refused = fixture.queue("check", &["--admission"]);
    assert!(reasons(&refused).contains("other/value.txt"), "{refused}");
}

#[test]
fn without_a_connection_a_check_says_so_and_a_landing_refuses() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    let missing = fixture.path("missing");
    fixture.git("work", &["remote", "set-url", "origin", missing.to_str().unwrap()]);
    let check = fixture.queue("check", &["--admission"]);
    assert_eq!(check["passed"], true, "{check}");
    assert!(check["main"]["stale"].as_str().unwrap().contains("was not fetched"), "{check}");
    let land = fixture.queue("land", &[]);
    assert_eq!(land["passed"], false);
    assert!(reasons(&land).contains("restore the connection"), "{land}");
}

#[test]
fn a_refusal_of_gh_reaches_the_verdict() {
    let fixture = Fixture::new();
    fixture.write("work", "app/value.txt", "two\n");
    fixture.commit("work", "Work in progress.");
    fs::write(fixture.path("origin/fail"), "gh: log in first\n").unwrap();
    let verdict = fixture.queue("land", &[]);
    assert!(reasons(&verdict).contains("log in first"), "{verdict}");
    assert_eq!(fixture.main("app/value.txt"), "one");
}

#[test]
fn the_checker_of_main_judges_a_branch_that_has_another() {
    let fixture = Fixture::new();
    for path in ["loop/Cargo.toml", "loop/build.rs", "piece-table/Cargo.toml", "Cargo.lock"] {
        fixture.write("work", path, "\n");
    }
    fixture.write("work", "rust-toolchain.toml", "\n");
    fixture.write("work", "Cargo.toml", "[workspace.package]\nedition = \"2021\"\n");
    fixture.write("work", "loop/src/rules", "first");
    fixture.write("work", "scripts/queue", include_str!("../../scripts/queue"));
    fixture.commit("work", "The checker starts.");
    fixture.git("work", &["push", "-q", "origin", "lane/app:main"]);
    fixture.tool("tools/cargo", CARGO);
    let queue = |verb: &str| {
        let path = std::env::var("PATH").unwrap();
        let output = support::command_in("sh", &fixture.path("work"))
            .args(["scripts/queue", verb, "lane/app"])
            .env("PATH", format!("{}:{path}", fixture.path("tools").display()))
            .env("EXACT3_GATE_CACHE", fixture.path("cache"))
            .env("EXACT3_FETCH_TENTHS", "20")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(queue("land"), "first: queue land lane/app");
    assert!(!fixture.path("cache/checker").exists(), "the same sources build in place");

    fixture.write("work", "loop/src/rules", "ours");
    fixture.commit("work", "The branch changes a rule.");
    assert_eq!(queue("land"), "first: queue land lane/app");
    assert_eq!(queue("submit"), "ours: queue submit lane/app");
    fixture.elsewhere("loop/src/rules", "second");
    let unused = fixture.path("cache/checker/unused");
    fs::create_dir_all(unused.join("out")).unwrap();
    let aged = support::command_in("touch", &unused).args(["-t", "202001010000", "."]).status();
    assert!(aged.unwrap().success());
    assert_eq!(queue("check"), "second: queue check lane/app");
    assert!(!unused.exists(), "a build removes what no session used for days");
    let kept = fs::read_dir(fixture.path("cache/checker")).unwrap().count();
    assert_eq!(kept, 3, "two checkers and the week's build directory");

    // A fetch that never answers ends, and the last fetched main chooses the checker.
    fixture.elsewhere("loop/src/rules", "third");
    let real = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|directory| directory.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let stalled =
        "#!/bin/sh\ncase \" $* \" in *\" fetch \"*) trap '' TERM; exec sleep 90 ;; esac\nexec";
    fixture.tool("tools/git", &format!("{stalled} {:?} \"$@\"\n", real));
    let started = std::time::Instant::now();
    assert_eq!(queue("check"), "second: queue check lane/app");
    assert!(started.elapsed().as_secs() < 60);
}
