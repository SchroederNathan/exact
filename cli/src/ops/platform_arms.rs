//! Why a check for a host reads both alternatives of a condition on the platform (LLP 1258.003
//! D4): beside a refusal in one of them, and as the answer of `exact why <host>/platform`.

use super::check_admit::rel_display;
use contract::CompileSession;
use exact_diag::{ids, Applicability, Diagnostic, Fix, Range, Related, Severity};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Add to each refusal in an alternative that stayed what its condition waits for.
pub(super) fn explain(
    (cwd, path, host): (&Path, &Path, &str),
    session: &mut CompileSession,
    findings: &mut [Diagnostic],
) {
    let indexed = findings.iter().enumerate();
    let mut refused = indexed
        .filter(|(_, d)| d.severity == Severity::Error && d.range.is_some())
        .peekable();
    if refused.peek().is_none() {
        return;
    }
    let Ok(arms) = session.undecided_platform(path, host) else {
        return;
    };
    if arms.is_empty() {
        return;
    }
    let start = |r: &Range| (r.start, rel_display(cwd, &r.file));
    let mut by_start = BTreeMap::<_, BTreeSet<_>>::new();
    for (i, d) in refused {
        for r in d.range.iter().chain(d.related.iter().map(|r| &r.range)) {
            by_start.entry(start(r)).or_default().insert(i);
        }
    }
    for arm in arms {
        let matches = arm.kept.iter().filter_map(|r| by_start.get(&start(r)));
        let (line, reason, advice) = (arm.condition.line, arm.reason, arm.advice);
        for i in matches.flatten().copied().collect::<BTreeSet<_>>() {
            let note = format!("Every alternative of the condition on line {line} is checked, because {reason}. {advice}");
            let range = shown(cwd, &arm.input);
            // A later condition can keep the input this note points to.
            by_start.entry(start(&range)).or_default().insert(i);
            findings[i].related.push(Related { range, note });
        }
    }
}

fn shown(cwd: &Path, range: &Range) -> Range {
    Range {
        file: rel_display(cwd, &range.file),
        ..range.clone()
    }
}

/// The host of the subject `<host>/platform`.
pub(crate) fn subject(subject: &str) -> Option<&'static str> {
    let host = subject.strip_suffix("/platform")?;
    exact_plan::page::PLATFORMS.into_iter().find(|h| *h == host)
}

pub(crate) fn why(request: &Request, host: &str) -> Outcome {
    let path = request.cwd.join("app.contract");
    let Ok(undecided) = CompileSession::new().undecided_platform(&path, host) else {
        let message = "No app.contract that compiles in this folder.";
        let hosts = crate::operation("check").map_or(&[][..], |check| check.hosts);
        let host = hosts.iter().copied().filter(|h| *h == host);
        let argv = ["exact", "check"].into_iter().chain(host);
        let check = Fix::command("See what stops it", Applicability::None, argv);
        return Outcome::refused(vec![
            Diagnostic::new(ids::SESSION_WHY_UNANSWERED, message).fix(check)
        ]);
    };
    let mut text = match undecided.len() {
        0 => format!("A build for {host} decides every condition on the platform.\n"),
        _ => format!("A build for {host} keeps every alternative of these conditions:\n"),
    };
    let mut conditions = Vec::new();
    for undecided in undecided {
        let (reason, advice) = (undecided.reason, undecided.advice);
        let at = [&undecided.condition, &undecided.input].map(|range| shown(&request.cwd, range));
        let place = |r: &Range| format!("{}:{}:{}", r.file, r.line, r.column);
        text += &format!(
            "  {}\n    {}: {reason}. {advice}\n",
            place(&at[0]),
            place(&at[1])
        );
        let [condition, input] = at;
        conditions.push(
            json!({"condition": condition, "input": input, "reason": reason, "advice": advice}),
        );
    }
    let why = json!({"platform": {"host": host, "undecided": conditions}});
    let subject = request.target.as_deref();
    Outcome::new(json!({"subject": subject, "why": why, "text": text}), text)
}
