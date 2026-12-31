//! The `main` that a branch is judged against (LLP 1176.000 D2).
use crate::process::capture;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};

const REMOTE: &str = "refs/remotes/origin/main";
const LOCAL: &str = "refs/heads/main";
const FETCH_LIMIT: Duration = Duration::from_secs(60);
/// Worktrees share the ref, so a fetch beside this one can hold its lock.
const FETCH_ATTEMPTS: u32 = 3;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Main {
    pub revision: String,
    /// Why the revision may be older than the `main` of `origin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    /// The repository has no `origin`, so the local branch is `main`.
    #[serde(skip)]
    pub(super) no_origin: bool,
}

fn git(root: &Path, args: &[&str], deadline: Option<Instant>) -> Result<String, String> {
    let command: Vec<_> = std::iter::once("git").chain(args.iter().copied()).collect();
    // A prompt for credentials would wait for input that never comes.
    let environment = [("GIT_TERMINAL_PROMPT", Path::new("0"))];
    capture(root, &command, &environment, deadline).map(|text| text.trim_end().to_string())
}

fn commit(root: &Path, name: &str) -> Result<String, String> {
    git(root, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")], None)
}

pub(super) fn local(root: &Path) -> Result<Main, String> {
    let revision = git(root, &["rev-parse", "--verify", &format!("{LOCAL}^{{commit}}")], None)?;
    Ok(Main { revision, stale: None, no_origin: true })
}

/// Fetches `main` from `origin` and returns it. Without a connection it returns the last
/// fetched commit with the reason.
pub(super) fn fetched(root: &Path) -> Result<Main, String> {
    if !git(root, &["remote"], None)?.lines().any(|name| name == "origin") {
        return local(root);
    }
    let deadline = Instant::now() + FETCH_LIMIT;
    let refspec = format!("+refs/heads/main:{REMOTE}");
    let fetch = [
        "-c",
        "maintenance.auto=false",
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-write-fetch-head",
        "--no-recurse-submodules",
        "origin",
        &refspec,
    ];
    let mut result = git(root, &fetch, Some(deadline));
    for attempt in 1..FETCH_ATTEMPTS {
        if !result.as_ref().is_err_and(|reason| reason.contains("cannot lock ref")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100) * attempt);
        result = git(root, &fetch, Some(deadline));
    }
    let revision = commit(root, REMOTE);
    match (result, revision) {
        (Ok(_), Ok(revision)) => Ok(Main { revision, stale: None, no_origin: false }),
        (Err(reason), Ok(revision)) => {
            let age = git(root, &["show", "-s", "--format=%cr", &revision], None)?;
            let stale =
                format!("main was not fetched, and its last known commit is from {age}: {reason}");
            Ok(Main { revision, stale: Some(stale), no_origin: false })
        }
        (Err(reason), Err(_)) => Err(format!("cannot fetch main from origin: {reason}")),
        (Ok(_), Err(reason)) => Err(format!("origin has no main: {reason}")),
    }
}

/// Refuses a `main` whose checker is not the one that runs. `built` is the revision that
/// `scripts/queue` took the checker from, and then the paths of its sources.
pub(super) fn same_checker(root: &Path, built: &str, main: &str) -> Result<(), String> {
    let mut built = built.split_whitespace();
    let from = built.next().ok_or("name the checker's revision")?;
    let paths: Vec<_> = built.collect();
    let changed =
        git(root, &[&["diff", "--name-only", from, main, "--"], &paths[..]].concat(), None)?;
    if changed.is_empty() {
        return Ok(());
    }
    Err("the checker on main changed after this one was built; run the command again".into())
}

/// The gate's base when the caller names none, read without a network. On a branch it is the
/// commit where the branch left the last fetched `main` of `origin`, so later landings select
/// nothing. A clean checkout of a commit of `main` is compared with the commit before it.
pub fn for_gate(root: &Path) -> Result<String, String> {
    let Ok(main) = commit(root, REMOTE) else {
        return Ok("main".into());
    };
    let missing = |_| {
        "the history that this checkout is compared with is missing; fetch it, or pass --base"
            .to_string()
    };
    let head = commit(root, "HEAD")?;
    let left = git(root, &["merge-base", &head, &main], None).map_err(missing)?;
    if left == head && git(root, &["status", "--porcelain"], None)?.is_empty() {
        return commit(root, "HEAD^").map_err(missing);
    }
    Ok(left)
}

#[cfg(test)]
#[path = "base_tests.rs"]
mod tests;
