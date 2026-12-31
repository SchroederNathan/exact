//! `on macos, ios` with its indented steps, and the order of a test's steps on each platform.
use super::steps::{launch_word, TEST_HOSTS};
use super::*;

impl Parser<'_> {
    pub(super) fn on_block(&mut self, span: Span) -> R<Step> {
        let hosts = self.host_names()?;
        self.eat_block_colon_newline()?;
        let steps = self.required_block(span, "on", |p| {
            if p.at_ident("on") {
                return p.err(
                    "syntax-expected-step",
                    "`on` blocks do not nest: end this block and start another",
                );
            }
            p.step()
        })?;
        Ok(Step::On { hosts, steps, span })
    }

    /// A launch line above the tests, or an `on` block of them.
    pub(super) fn shared_launch(&mut self, prior: &[Step]) -> R<Step> {
        let line = self.step()?;
        if let Some(step) = line.flat().iter().find(|s| !is_launch(s)) {
            let message = match (step, &line) {
                (Step::Midi { .. }, _) => "only media preferences may lead a test file; MIDI preferences belong inside a test",
                _ => "an `on` block above the tests takes launch lines only; put its other steps inside a test",
            };
            return Err(SyntaxError {
                id: "syntax-expected-declaration",
                message: message.into(),
                span: step.span(),
            });
        }
        for host in TEST_HOSTS {
            let lines = line.flat_on(host);
            for (at, step) in lines.iter().enumerate() {
                let before = prior.iter().flat_map(|s| s.flat_on(host));
                if let Some(first) = before.chain(&lines[..at]).find(|s| same_launch(s, step)) {
                    let word = launch_word(step);
                    return duplicate("launch line", word, step.span(), first.span());
                }
            }
        }
        Ok(line)
    }
}

/// Check the order of a test's steps on each platform that it runs on.
pub(super) fn check(hosts: &[String], steps: &[Step]) -> R<()> {
    let mut scoped = false;
    for step in steps {
        let Step::On {
            hosts: on, span, ..
        } = step
        else {
            continue;
        };
        scoped = true;
        if let Some(never) = on.iter().find(|h| !hosts.is_empty() && !hosts.contains(h)) {
            return Err(SyntaxError {
                id: "syntax-expected-step",
                message: format!(
                    "this test does not run on {never}: add `{never}` to the `on` of the test, or remove it from this block"
                ),
                span: *span,
            });
        }
    }
    if !scoped {
        return check_order(steps);
    }
    TEST_HOSTS
        .iter()
        .filter(|host| hosts.is_empty() || hosts.iter().any(|h| h == *host))
        .try_for_each(|host| {
            let steps: Vec<_> = steps
                .iter()
                .flat_map(|s| s.flat_on(host))
                .cloned()
                .collect();
            check_order(&steps)
        })
}

fn check_order(steps: &[Step]) -> R<()> {
    let (launch, rest) = Step::split_launch(steps);
    // Faults and preferences may also change between steps.
    let late = rest.iter().find(|s| {
        is_launch(s)
            && !matches!(
                s,
                Step::AnswerEvents { .. }
                    | Step::AnswerSocket { .. }
                    | Step::AnswerFetch { .. }
                    | Step::FailFetch { .. }
                    | Step::AnswerCall { .. }
                    | Step::FailCall { .. }
                    | Step::FailSecret { .. }
                    | Step::Prefer { .. }
            )
    });
    if let Some(late) = late {
        return Err(SyntaxError {
            id: "syntax-expected-step",
            message: format!(
                "`{}` leads a test's steps: its session opens with it, before any other step",
                launch_word(late)
            ),
            span: late.span(),
        });
    }
    for (i, a) in launch.iter().enumerate() {
        if matches!(a, Step::StoredSecret { .. })
            && launch[..i].iter().any(|s| matches!(s, Step::At { .. }))
        {
            return Err(SyntaxError {
                id: "syntax-expected-step",
                message: "Put `stored secret` before the opening path.".into(),
                span: a.span(),
            });
        }
        if let Some(first) = launch[..i].iter().find(|b| same_launch(a, b)) {
            return duplicate("launch line", launch_word(a), a.span(), first.span());
        }
    }
    if let Some(Step::ExpectPerf { span, .. }) = steps
        .iter()
        .take_while(|s| !matches!(s, Step::Perf { .. }))
        .find(|s| matches!(s, Step::ExpectPerf { .. }))
    {
        return Err(SyntaxError {
                id: "syntax-expected-step",
                message: "`expect perf` reads the counts of a `perf` block before it, and this test has none yet".into(),
                span: *span,
            });
    }
    super::screenshot::check(steps)?;
    super::layout_step::check(steps)
}
