use crate::{census::Census, census_tests::RouteResults, regressions_tests::fixture};
use std::fmt::Write;

/// A site whose pages differ in what they show and in what their shared script needs to know of
/// them. `last` stands on the pages of its route alone.
fn site(pages: usize, last: &[(usize, &str)]) -> String {
    let mut source = String::from("routes nav:\n  p0 \"/\" render=build\n");
    for i in 1..pages {
        writeln!(source, "  p{i} \"/p{i}\" render=build").unwrap();
    }
    source += "component App:\n  state n = 0\n  action add:\n    n = n + 1\n  view:\n    main:\n      button \"Add\" press=add\n";
    for i in 0..pages {
        let test = if i == 0 { "if" } else { "elif" };
        let own = last.iter().find(|(page, _)| *page == i);
        write!(
            source,
            r##"      {test} top(nav).name == "p{i}":
        column padding={} box-shadow=(n == {i} ? "0 1px 2px light-dark(#000000, #ffffff)" : "none"):
          text `Page {i}, ${{n}}`{}
"##,
            i % 5,
            own.map_or("", |(_, more)| more),
        )
        .unwrap();
    }
    source
}

/// What one build tells: its files, or its findings in order.
#[derive(Debug, PartialEq)]
struct Told {
    files: std::collections::BTreeMap<String, Vec<u8>>,
    findings: Vec<String>,
    emitted: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Check { development: bool },
    Development,
    Release,
}

const KINDS: [Kind; 4] = [
    Kind::Check { development: false },
    Kind::Check { development: true },
    Kind::Development,
    Kind::Release,
];

fn build(source: &str, kind: Kind, threads: usize, results: RouteResults) -> (Told, Census) {
    let (_dir, mut request) = fixture(source);
    request.development = matches!(kind, Kind::Development | Kind::Check { development: true });
    let mut census = Census::default();
    census.check_only = matches!(kind, Kind::Check { .. });
    census.unpublished = census.check_only;
    let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    work.available_threads = Some(threads);
    work.route_results = results;
    let built = crate::prepare_recorded(&request, &mut census);
    let used = census.publication_work.projection_threads.borrow().len();
    let lost = usize::from(results == RouteResults::LastLost);
    assert_eq!(
        used,
        if threads == 1 { 0 } else { threads - lost },
        "{kind:?}"
    );
    let (files, findings) = match built {
        Ok(site) => (site.files, Vec::new()),
        Err(found) => (Default::default(), found),
    };
    let told = Told {
        files,
        findings: findings.iter().map(|d| format!("{d:?}")).collect(),
        emitted: (census.emitted.iter())
            .map(|(key, classes)| format!("{key} {:?}", classes.iter().collect::<Vec<_>>()))
            .collect(),
    };
    (told, census)
}

#[test]
fn four_workers_tell_the_same_as_one() {
    let fine = site(33, &[]);
    let missing = |name| format!(" aria-labelledby=\"{name}\"");
    // The second of these ends its page, and the third is on a page of the last worker.
    let broken = "\n          column cut=add:\n            text \"cut\"";
    let refused = site(
        33,
        &[(3, &missing("first")), (12, broken), (30, &missing("last"))],
    );
    for kind in KINDS {
        for source in [&fine, &refused] {
            let told = |threads, results| build(source, kind, threads, results).0;
            let one = told(1, RouteResults::InOrder);
            assert_eq!(one.findings.is_empty(), source == &fine, "{kind:?}");
            for results in [RouteResults::InOrder, RouteResults::Reversed] {
                let four = told(4, results);
                assert_eq!(one.findings, four.findings, "{kind:?}, {results:?}");
                assert!(one == four, "{kind:?}, {results:?}");
            }
            // A check that passes tells nothing of its pages.
            if source == &refused || !matches!(kind, Kind::Check { .. }) {
                assert!(one != told(4, RouteResults::LastLost), "{kind:?}");
            }
        }
    }
}

/// The pages show different shadows, and their script holds the views of every page.
#[test]
fn the_pages_of_a_check_share_a_script_whatever_shadow_they_show() {
    let source = site(33, &[]);
    for threads in [1, 4] {
        for kind in [KINDS[0], KINDS[1]] {
            let (_, census) = build(&source, kind, threads, RouteResults::InOrder);
            let cache = census.activation_cache.as_ref().unwrap();
            assert_eq!(cache.spent().printed, 1, "{kind:?}, {threads} workers");
        }
    }
}
