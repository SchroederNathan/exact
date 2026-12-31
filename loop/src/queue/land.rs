//! Lands a branch on the `main` of `origin` through a pull request (LLP 1176.000 D1).
use super::{base, git, run, Mode, QueueVerdict, SubmitOptions};
use crate::process::{capture, run_until, Interrupts};
use serde::Deserialize;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Each attempt starts at the fetch, because `main` moved into the way of the last one.
const ATTEMPTS: u32 = 3;
/// GitHub refuses a merge while it computes whether the branch merges, or when `main` moves.
const MERGE_REQUESTS: u32 = 5;
const NETWORK_LIMIT: Duration = Duration::from_secs(120);
/// Names the branch's commit in a pushed commit, so that the next landing knows its own push.
const LANDING_OF: &str = "Landing-Of";

enum Stop {
    Conflict,
    Refused(String),
}

impl From<String> for Stop {
    fn from(reason: String) -> Self {
        Self::Refused(reason)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    url: String,
    #[serde(default)]
    is_draft: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Merged {
    state: String,
    head_ref_oid: String,
    merge_commit: Option<Commit>,
}

#[derive(Deserialize)]
struct Commit {
    oid: String,
}

pub fn land(options: &SubmitOptions) -> QueueVerdict {
    let started = Instant::now();
    let mut attempt = 1;
    loop {
        let mut verdict = run(options, Mode::Land, super::integrated_gate);
        verdict.attempts = attempt;
        if verdict.passed {
            match publish(options, &mut verdict) {
                Ok(landed) => verdict.landed = Some(landed),
                Err(Stop::Conflict) if attempt < ATTEMPTS => {
                    attempt += 1;
                    continue;
                }
                Err(stop) => {
                    let reason = match stop {
                        Stop::Refused(reason) => reason,
                        Stop::Conflict => format!(
                            "main moved into the way {ATTEMPTS} times; run the command again"
                        ),
                    };
                    verdict.refuse(options, Mode::Land, [reason]);
                }
            }
        }
        verdict.wall_ms = started.elapsed().as_millis() as u64;
        return verdict;
    }
}

fn tool(root: &Path, args: &[&str]) -> Result<String, String> {
    let environment =
        [("GIT_TERMINAL_PROMPT", Path::new("0")), ("GH_PROMPT_DISABLED", Path::new("1"))];
    capture(root, args, &environment, Some(Instant::now() + NETWORK_LIMIT))
        .map(|text| text.trim_end().to_string())
}

fn json<T: for<'a> Deserialize<'a>>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| format!("gh answered {text:?}: {e}"))
}

fn publish(options: &SubmitOptions, verdict: &mut QueueVerdict) -> Result<String, Stop> {
    let interrupts = Interrupts::new().map_err(|e| format!("monitor signals: {e}"))?;
    let root = options.root.canonicalize().map_err(|e| e.to_string())?;
    let phase = Instant::now();
    let head = push(&root, &options.branch, &options.message, verdict)?;
    verdict.phase_seconds.insert("push".into(), phase.elapsed().as_secs_f64());
    interrupts.check()?;

    let phase = Instant::now();
    let (subject, body) = options.message.trim().split_once('\n').unwrap_or((&options.message, ""));
    let mut description = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut description, body.trim().as_bytes())
        .map_err(|e| e.to_string())?;
    let body = description.path().to_str().ok_or("non UTF-8 temporary path".to_string())?;
    let subject = subject.trim();
    let repository = git(&root, &["remote", "get-url", "origin"])?;
    let gh = |args: &[&str]| {
        let command: Vec<_> =
            ["gh"].into_iter().chain(args.iter().copied()).chain(["--repo", &repository]).collect();
        tool(&root, &command)
    };
    let branch = options.branch.as_str();
    let open = ["pr", "list", "--head", branch, "--base", "main", "--state", "open"];
    let open: Vec<PullRequest> =
        json(&gh(&[&open[..], &["--json", "url,isDraft", "--limit", "1"]].concat())?)?;
    let url = match open.into_iter().next() {
        Some(request) => {
            if request.is_draft {
                gh(&["pr", "ready", &request.url])?;
            }
            request.url
        }
        None => {
            let create = ["pr", "create", "--base", "main", "--head", branch];
            let printed = gh(&[&create[..], &["--title", subject, "--body-file", body]].concat())?;
            printed.lines().last().unwrap_or_default().trim().to_string()
        }
    };
    verdict.pull_request = Some(url.clone());

    let merge = ["pr", "merge", &url, "--squash", "--match-head-commit", &head];
    let merge = [&merge[..], &["--subject", subject, "--body-file", body]].concat();
    let mut refusal = String::new();
    for request in 0..MERGE_REQUESTS {
        interrupts.check()?;
        if let Err(reason) = gh(&merge) {
            refusal = reason;
        }
        // The answer can be lost after the merge, so the state decides.
        let fields = "state,mergeCommit,headRefOid";
        let merged: Merged = json(&gh(&["pr", "view", &url, "--json", fields])?)?;
        match (merged.state.as_str(), merged.merge_commit) {
            // An open request can show its former head for a moment after the push.
            ("MERGED", _) if merged.head_ref_oid != head => {
                return Err(format!(
                    "merge-request: {url} merged {}, and this landing pushed {head}; another session landed the branch, so read what it landed first",
                    merged.head_ref_oid
                )
                .into());
            }
            ("MERGED", Some(commit)) => {
                verdict.phase_seconds.insert("merge_request".into(), phase.elapsed().as_secs_f64());
                return Ok(commit.oid);
            }
            ("CLOSED", _) => {
                return Err(format!("merge-request: {url} was closed: {refusal}").into());
            }
            _ => {}
        }
        let now = base::fetched(&root)?;
        if conflicts_on_github(&root, &now.revision, &head)? {
            return Err(Stop::Conflict);
        }
        if request + 1 < MERGE_REQUESTS {
            std::thread::sleep(Duration::from_secs(1 << request));
        }
    }
    Err(format!("merge-request: {url} did not merge after {MERGE_REQUESTS} requests: {refusal}")
        .into())
}

/// Pushes one commit that holds the checked tree. The branch's own commits stay here, since the
/// check read neither their messages nor the text that a later one removed. Its only parent is
/// the checked `main`: with an earlier push as a second parent, a newer `main` that the push
/// holds would look merged, and this tree would undo it.
fn push(
    root: &Path,
    branch: &str,
    message: &str,
    verdict: &QueueVerdict,
) -> Result<String, String> {
    let (Some(main), Some(submitted), Some(candidate)) =
        (&verdict.main, &verdict.submitted, &verdict.candidate)
    else {
        return Err("the check names no candidate; run the command again".into());
    };
    let name = format!("refs/heads/{branch}");
    let remote = tool(root, &["git", "ls-remote", "origin", &name])?;
    let remote = remote.split_whitespace().next().unwrap_or_default();
    if !remote.is_empty() {
        let fetch = ["git", "fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "origin"];
        tool(root, &[&fetch[..], &[&name]].concat())?;
        if !own(root, submitted, &verdict.states, remote)? {
            return Err(format!(
                "merge-conflict: {branch} on origin is at {remote}, which this branch never held; merge that commit, or land under another branch name"
            ));
        }
    }
    let tree = format!("{candidate}^{{tree}}");
    let message = format!("{}\n\n{LANDING_OF}: {submitted}", message.trim());
    let parent = main.revision.as_str();
    let create = ["-c", "commit.gpgsign=false", "commit-tree", &tree, "-p", parent, "-m", &message];
    let head = git(root, &create)?;
    // The lease refuses if the branch on origin left the commit that was read above.
    let lease = format!("--force-with-lease={name}:{remote}");
    tool(root, &["git", "push", "--quiet", &lease, "origin", &format!("{head}:{name}")])?;
    Ok(head)
}

/// Whether the commit on `origin`, or the one that it landed, is contained in the submission or
/// among the `states` that the branch had when the check began.
fn own(root: &Path, submitted: &str, states: &[String], remote: &str) -> Result<bool, String> {
    let format = format!("--format=%(trailers:key={LANDING_OF},valueonly)");
    let landing = git(root, &["show", "-s", &format, remote])?;
    let landing = Some(landing.trim()).filter(|commit| !commit.is_empty());
    let held = |commit: &str| {
        states.iter().any(|state| state == commit)
            || git(root, &["merge-base", "--is-ancestor", commit, submitted]).is_ok()
    };
    Ok(held(remote) || landing.is_some_and(held))
}

/// GitHub merges without the `union` driver of `.gitattributes`.
fn conflicts_on_github(root: &Path, main: &str, head: &str) -> Result<bool, String> {
    let empty = git(root, &["mktree", "--missing"])?;
    let mut merge = Command::new("git");
    merge.current_dir(root).env("GIT_ATTR_SOURCE", empty).args([
        "merge-tree",
        "--write-tree",
        main,
        head,
    ]);
    let merged = run_until(merge, || false, false)?;
    match merged.code {
        Some(0) => Ok(false),
        Some(1) => Ok(true),
        _ => Err(format!("git merge-tree failed; fix the Git diagnostic: {}", merged.log.trim())),
    }
}

#[cfg(test)]
#[path = "land_tests.rs"]
mod tests;
