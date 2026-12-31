use super::format::{refusals_at, revision_refusals, revision_refusals_with_work};
use crate::{hourly::timings::FILE, pieces::REPLAY, tests::Repo};

const FIRST: &str = "loop/tables/units/first.toml";
const SECOND: &str = "copied/second.toml";
const OLD: &str = r#"{"command":"true # old","seconds":1,"build_seconds":0}"#;
const FMT: &str = "cargo fmt --all -- --check";

fn fixture() -> Repo {
    let repo = Repo::new();
    repo.write(FIRST, "check = 'true # old'\ngate = false\npaths = ['leaf']\n");
    let mut records = format!("{OLD}\n");
    for command in [
        "cargo test -p leaf",
        "cargo test -p app",
        "cargo test -p spare",
        "cargo test --workspace --no-fail-fast",
        "cargo clippy --workspace --all-targets --keep-going",
        FMT,
    ] {
        records.push_str(&format!(r#"{{"command":{command:?},"seconds":1,"build_seconds":0}}"#));
        records.push('\n');
    }
    repo.write(FILE, &records);
    repo.commit();
    repo
}

fn changed(repo: &Repo) {
    repo.write(FIRST, "check = 'false # first'\nbuild_prepare = 'true # build'\nbuilds = 'fixture'\nhourly_seconds = 13\ngate = false\npaths = ['leaf']\n");
}

fn replay_ceilings(seconds: &str, measured: &str) -> String {
    format!(
        "[seconds]\nceiling = 11\ngrow = [{seconds}]\n\
         [shared_writers]\nceiling = 50\ngrow = []\n\
         [measured_seconds]\nceiling = 10\ngrow = [{measured}]\n"
    )
}

fn replay_fixture() -> (Repo, String) {
    let repo = fixture();
    let records = std::fs::read_to_string(repo.directory.path().join(FILE)).unwrap();
    let records = records.replace(
        OLD,
        r#"{"command":"cargo test -p leaf --lib critical","seconds":10,"build_seconds":0,"evidence":"apportioned"}"#,
    ) + "{\"command\":\"cargo test -p leaf --lib parallel\",\"seconds\":1,\"build_seconds\":0,\"evidence\":\"apportioned\"}\n";
    repo.write(
        FIRST,
        "check = 'cargo test -p leaf --lib critical'\ngate = false\npaths = ['leaf']\nexclusive = ['fixture']\n",
    );
    repo.write(
        SECOND,
        "[[copy]]\ncheck = 'cargo test -p leaf --lib parallel'\ngate = false\npaths = ['leaf']\n",
    );
    repo.write(FILE, &records);
    repo.write(REPLAY, &replay_ceilings("", ""));
    repo.commit();
    (repo, records)
}

#[test]
fn timing_paths_accept_the_first_record_and_keep_checking_format() {
    for misformatted in [false, true] {
        let repo = fixture();
        let records = std::fs::read_to_string(repo.directory.path().join(FILE)).unwrap();
        repo.command(&["git", "rm", FILE]);
        repo.write(crate::hourly::timings::AUDIT_SOURCE, "");
        repo.write(REPLAY, &replay_ceilings("", ""));
        let pin = super::format::channel();
        repo.write("rust-toolchain.toml", &format!("[toolchain]\nchannel = {pin:?}\n"));
        repo.commit();
        let failures = revision_refusals(&repo, |repo| {
            repo.write(crate::hourly::timings::RECORD_PATHS.0[1], &records);
            if misformatted {
                repo.write("leaf/src/added.rs", "fn added( ) {}\n");
            }
        });
        if misformatted {
            assert_eq!(failures.len(), 1, "{failures:?}");
            assert_eq!(failures[0].unit, "revision:rustfmt", "{failures:?}");
            assert!(failures[0].reason.contains("leaf/src/added.rs:1:"), "{failures:?}");
        } else {
            assert!(failures.is_empty(), "{failures:?}");
        }
    }
}

#[test]
fn a_model_only_edit_replays_with_the_changed_worker_cap() {
    let (repo, _) = replay_fixture();
    let path = "loop/src/hourly/replay.rs";
    let model = |workers| format!("const WORKERS: usize = {workers};\n");
    repo.write(path, &model(18));
    repo.commit();
    let control = revision_refusals(&repo, |repo| {
        repo.write(path, &format!("{}\n", model(18)));
    });
    assert!(control.is_empty(), "{control:?}");

    let mut work = crate::work::Work::default();
    work.replay_workers = Some(1);
    let failures = revision_refusals_with_work(
        &repo,
        |repo| repo.write(path, &model(1)),
        std::rc::Rc::new(work),
    );
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].unit, "revision:hourly-timing");
    assert!(failures[0].reason.contains("17.000 s above the 11 s ceiling"), "{failures:?}");
}

#[test]
fn a_ceiling_parser_only_edit_replays_the_retained_bounds() {
    let (repo, _) = replay_fixture();
    let parser = "piece-table/src/lib.rs";
    let failures = revision_refusals(&repo, |repo| repo.write(parser, "// First parser.\n"));
    assert!(failures.is_empty(), "{failures:?}");

    let bounds = replay_ceilings("", "");
    let low = bounds.replace("ceiling = 11", "ceiling = 0");
    assert_ne!(low, bounds);
    repo.write(REPLAY, &low);
    repo.commit();
    let failures = revision_refusals(&repo, |repo| repo.write(parser, "// Changed parser.\n"));
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].unit, "revision:hourly-timing");
    assert!(failures[0].reason.contains("[seconds]"), "{failures:?}");
    assert!(failures[0].reason.contains("above the 0 s ceiling"), "{failures:?}");
}

#[test]
fn a_manifest_only_edit_replays_with_a_retained_reading() {
    let (repo, records) = replay_fixture();
    repo.write(
        FILE,
        &(records + "{\"command\":\"cargo test -p extra\",\"seconds\":20,\"build_seconds\":0}\n"),
    );
    repo.write(
        "extra/Cargo.toml",
        "[package]\nname = 'extra'\nversion = '0.1.0'\nedition = '2021'\n",
    );
    repo.write("extra/src/lib.rs", "");
    repo.commit();
    let failures = revision_refusals(&repo, |repo| {
        repo.write(
            "Cargo.toml",
            "[workspace]\nmembers = ['leaf', 'app', 'spare', 'extra']\nresolver = '2'\n",
        );
    });
    assert_eq!(failures.len(), 2, "{failures:?}");
    assert!(
        failures
            .iter()
            .all(|f| { f.unit == "revision:hourly-timing" && f.reason.contains("20.000 s") }),
        "{failures:?}"
    );
}

#[test]
fn replay_counts_only_real_shared_writers_and_prints_exact_growth() {
    let (repo, _) = replay_fixture();
    let ceilings = |growth| {
        format!(
            "[seconds]\nceiling = 50\n\
             [shared_writers]\nceiling = 0\ngrow = [{growth}]\n\
             [measured_seconds]\nceiling = 50\n"
        )
    };
    let control = revision_refusals(&repo, |repo| {
        repo.write(REPLAY, &ceilings("[1, 'first writer']"));
        repo.write(
            FIRST,
            "check = 'cargo test -p leaf --lib critical'\ngate = false\npaths = ['leaf']\nexclusive = ['build-directory']\n",
        );
    });
    assert!(control.is_empty(), "{control:?}");
    let failures = revision_refusals(&repo, |repo| {
        repo.write(
            SECOND,
            "[[copy]]\ncheck = 'cargo test -p leaf --lib parallel'\ngate = false\npaths = ['leaf']\nexclusive = ['build-directory']\n",
        );
    });
    assert_eq!(failures.len(), 1, "{failures:?}");
    let failure = &failures[0];
    assert_eq!(failure.unit, "revision:hourly-timing");
    for text in [REPLAY, "[shared_writers]", "2 shared writers", "1 writer ceiling", "append [1, "]
    {
        assert!(failure.reason.contains(text), "{failure:?}");
    }
    let accepted = revision_refusals(&repo, |repo| {
        repo.write(REPLAY, &ceilings("[1, 'first writer'], [1, 'second writer']"));
    });
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[test]
fn replay_charges_the_larger_temperature_against_additive_time_ceilings() {
    for (compile, winner, reading, growth) in [(3, "warm", 19, [3, 2]), (12, "cold", 24, [8, 7])] {
        let repo = fixture();
        repo.command(&["git", "rm", FIRST]);
        let recorded = std::fs::read_to_string(repo.directory.path().join(FILE)).unwrap();
        let mut records = String::new();
        for line in recorded.lines() {
            let mut row: serde_json::Value = serde_json::from_str(line).unwrap();
            row["seconds"] = 0.into();
            if row["command"] == FMT {
                row["build_seconds"] = compile.into();
            }
            records.push_str(&format!("{row}\n"));
        }
        for (index, (resources, seconds, late)) in [
            ("'b'", 8, false),
            ("'c', 'build-directory'", 6, true),
            ("'a', 'build-directory'", 6, true),
            ("'c'", 3, false),
            ("'c', 'b'", 7, false),
        ]
        .into_iter()
        .enumerate()
        {
            let command = format!("cargo test -p leaf --lib row_{index}");
            let prepare =
                if late { "builds = 'prepare its row'\nbuild_prepare = 'true'\n" } else { "" };
            repo.write(
                &format!("loop/tables/units/row-{index}.toml"),
                &format!("check = '{command}'\ngate = false\npaths = ['leaf']\nexclusive = [{resources}]\n{prepare}"),
            );
            let mut row =
                serde_json::json!({"command": command, "seconds": seconds, "build_seconds": 0});
            if late {
                row["build_prepare"] = "true".into();
            }
            records.push_str(&format!("{row}\n"));
        }
        repo.write(FILE, &records);
        repo.commit();
        let ceilings = |full: &str, measured: &str| {
            format!(
                "[seconds]\nceiling = 15\ngrow = [[2, 'add'], [-1, 'remove']{full}]\n\
             [measured_seconds]\nceiling = 15\ngrow = [[2, 'add']{measured}]\n\
             [shared_writers]\nceiling = 2\n"
            )
        };
        let failures = revision_refusals(&repo, |repo| repo.write(REPLAY, &ceilings("", "")));
        assert_eq!(failures.len(), 2, "{failures:?}");
        for (failure, (section, growth)) in
            failures.iter().zip(["seconds", "measured_seconds"].into_iter().zip(growth))
        {
            let reason = format!("[{section}] {winner} replay reads {reading}.000 s");
            assert!(failure.reason.contains(&reason), "{failure:?}");
            assert!(failure.reason.contains(&format!("append [{growth}, ")), "{failure:?}");
        }
        let accepted = revision_refusals(&repo, |repo| {
            repo.write(
                REPLAY,
                &ceilings(
                    &format!(", [{}, 'critical path']", growth[0]),
                    &format!(", [{}, 'measured path']", growth[1]),
                ),
            )
        });
        assert!(accepted.is_empty(), "{accepted:?}");
    }
}

#[test]
#[cfg(debug_assertions)]
fn the_gate_refuses_excess_visits_within_a_simulation() {
    let (repo, _) = replay_fixture();
    let mut work = crate::work::Work::default();
    work.seed_replay_scans = true;
    let work = std::rc::Rc::new(work);
    let failures = revision_refusals_with_work(
        &repo,
        |repo| repo.write(REPLAY, &format!("{}\n# Replay again.\n", replay_ceilings("", ""))),
        work.clone(),
    );
    assert_eq!(failures.len(), 2, "{failures:?}");
    for failure in &failures {
        assert_eq!(failure.unit, "revision:hourly-timing");
        assert!(
            failure.reason.contains("163 admission visits exceed the 162 visit limit"),
            "{failure:?}"
        );
    }
    assert_eq!(work.counts().replay_admission_visits, 326);
}

#[test]
fn replay_blocks_a_critical_timing_append_and_accepts_its_growth() {
    let (repo, records) = replay_fixture();
    let failures = revision_refusals(&repo, |repo| {
        repo.write(
            FILE,
            &(records + "{\"command\":\"cargo test -p leaf --lib critical\",\"seconds\":13.25,\"build_seconds\":0}\n"),
        );
    });
    assert_eq!(failures.len(), 2, "{failures:?}");
    for (failure, (section, growth)) in
        failures.iter().zip([("seconds", 3), ("measured_seconds", 4)])
    {
        assert_eq!(failure.unit, "revision:hourly-timing");
        for text in [REPLAY, "13.250", &format!("[{section}]"), &format!("[{growth}, ")] {
            assert!(failure.reason.contains(text), "{failure:?}");
        }
    }
    let accepted = revision_refusals(&repo, |repo| {
        repo.write(REPLAY, &replay_ceilings("[3, 'critical row']", "[4, 'measured row']"));
    });
    assert!(accepted.is_empty(), "{accepted:?}");
    let lowered = revision_refusals(&repo, |repo| {
        repo.write(REPLAY, &replay_ceilings("[3, 'critical row']", "[3, 'measured row']"));
    });
    assert_eq!(lowered.len(), 1, "{lowered:?}");
    assert!(lowered[0].reason.contains("[measured_seconds]"), "{lowered:?}");
}

#[test]
fn a_command_without_a_reading_takes_its_declared_time() {
    let unit = |time: &str| {
        format!(
            "check = 'true # new'\ngate = false\npaths = ['leaf']\nexclusive = ['fixture']\n{time}"
        )
    };
    // The row waits for the critical row, whose reading is 10 s, under a ceiling of 11 s.
    for (time, total) in [
        ("", None),
        ("hourly_seconds = 1\n", None),
        ("hourly_seconds = 13\n", Some("23.000")),
        ("hourly_seconds = 13\nmeasured_ms = 1\n", Some("23.000")),
        ("measured_ms = 4000\n", Some("14.000")),
    ] {
        let (repo, _) = replay_fixture();
        let failures = revision_refusals(&repo, |repo| {
            repo.write("loop/tables/units/new.toml", &unit(time));
        });
        // The time is declared and not measured, so only the full ceiling counts it.
        assert_eq!(failures.len(), usize::from(total.is_some()), "{time}: {failures:?}");
        for (failure, total) in failures.iter().zip(total) {
            assert_eq!(failure.unit, "revision:hourly-timing");
            assert!(failure.reason.contains("[seconds]"), "{failure:?}");
            assert!(failure.reason.contains(total), "{failure:?}");
        }
    }
}

#[test]
fn a_landing_leaves_the_replay_ceilings_to_main() {
    let refusals = |admission, records: &str| {
        let (repo, retained) = replay_fixture();
        let change = |repo: &Repo| repo.write(FILE, &format!("{retained}{records}\n"));
        refusals_at(&repo, change, admission, Default::default())
    };
    let slow =
        r#"{"command":"cargo test -p leaf --lib critical","seconds":13.25,"build_seconds":0}"#;
    assert_eq!(refusals(false, slow).len(), 2);
    assert!(refusals(true, slow).is_empty());
    let malformed = refusals(true, "{bad json}");
    assert_eq!(malformed.len(), 1, "{malformed:?}");
}

#[test]
fn a_landing_leaves_a_timing_fault_of_main_to_main() {
    let refusals = |admission| {
        let repo = fixture();
        repo.write(
            SECOND,
            "[[copy]]\ncheck = 'true # old'\nrequires = ['true']\ngate = false\npaths = ['leaf']\n",
        );
        repo.commit();
        let change = |repo: &Repo| {
            let unit = "check = 'true'\ngate = false\npaths = ['app']\n";
            repo.write("loop/tables/units/other.toml", unit);
        };
        refusals_at(&repo, change, admission, Default::default())
    };
    let found = refusals(false);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].reason.contains("share hourly timing identity"), "{found:?}");
    assert!(refusals(true).is_empty());
}

#[test]
fn replay_accepts_an_off_path_timing_append_until_ownership_serializes_it() {
    let (repo, records) = replay_fixture();
    let accepted = revision_refusals(&repo, |repo| {
        repo.write(
            FILE,
            &(records + "{\"command\":\"cargo test -p leaf --lib parallel\",\"seconds\":3,\"build_seconds\":0}\n"),
        );
    });
    assert!(accepted.is_empty(), "{accepted:?}");
    let serialized = revision_refusals(&repo, |repo| {
        repo.write(
            SECOND,
            "[[copy]]\ncheck = 'cargo test -p leaf --lib parallel'\ngate = false\npaths = ['leaf']\nexclusive = ['fixture']\n",
        );
    });
    assert_eq!(serialized.len(), 1, "{serialized:?}");
    assert!(serialized[0].reason.contains("13.000"), "{serialized:?}");
    assert!(serialized[0].reason.contains("[seconds]"), "{serialized:?}");
}

#[test]
fn a_configured_replay_refuses_a_missing_index() {
    let repo = Repo::new();
    let (path, text) = crate::pieces::REPLAY_PATHS.checkout();
    repo.write(path, &text);
    repo.commit();
    let failures = revision_refusals(&repo, changed);
    assert_eq!(failures.len(), 1, "{failures:?}");
    let failure = &failures[0];
    assert_eq!(failure.unit, "revision:hourly-timing");
    assert!(failure.reason.contains("neither exists"), "{failure:?}");
    for path in crate::hourly::timings::RECORD_PATHS.0 {
        assert!(failure.reason.contains(path), "{failure:?}");
    }

    let failures = revision_refusals(&repo, |repo| repo.write(FILE, ""));
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn unrelated_and_nested_copy_edits_read_no_timing_input() {
    let repo = fixture();
    repo.write(FILE, "{bad json}\n");
    repo.write(REPLAY, &replay_ceilings("", ""));
    repo.commit();
    let work = std::rc::Rc::new(crate::work::Work::default());
    let root = repo.directory.path();
    let tree = super::format::git(&repo, &["rev-parse", "HEAD^{tree}"]);
    let inputs = crate::tree::inventory_with(root, &tree, None, work.clone()).unwrap();
    let units = crate::units::Units::load(root, None).unwrap();
    for path in ["leaf/readme.md", "copied/notes/example.toml"] {
        #[cfg(debug_assertions)]
        let before = work.counts();
        assert!(crate::hourly::timings::refusals(
            &units,
            &inputs,
            &[path.into()],
            || panic!("read base timings"),
            false,
            &work,
        )
        .unwrap()
        .is_empty());
        #[cfg(debug_assertions)]
        assert_eq!(work.counts(), before, "{path} read the timing input");
    }
}

#[test]
fn distinct_jobs_cannot_share_a_reading() {
    let failures = revision_refusals(&fixture(), |repo| {
        repo.write(
            SECOND,
            "[[copy]]\ncheck = 'true # old'\nrequires = ['true']\ngate = false\npaths = ['leaf']\n",
        );
    });
    assert_eq!(failures.len(), 1, "{failures:?}");
    let failure = &failures[0];
    assert_eq!(failure.unit, "revision:hourly-timing");
    for text in ["share hourly timing identity", FIRST, "copied/second.toml#copy[0]", "true # old"]
    {
        assert!(failure.reason.contains(text), "{failure:?}");
    }
}

fn restore_measured_line(replacement: &str) {
    let repo = fixture();
    let records = std::fs::read_to_string(repo.directory.path().join(FILE)).unwrap();
    let provisional = OLD.replace('}', ",\"evidence\":\"apportioned\"}");
    let records = format!("{records}{provisional}\n");
    repo.write(FILE, &records);
    repo.commit();
    let failures = revision_refusals(&repo, |repo| {
        repo.write(FILE, &records.replacen(&format!("{OLD}\n"), replacement, 1));
    });
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert_eq!(failures[0].unit, "revision:hourly-timing");
    assert!(failures[0].reason.contains("restore base timing line 1"), "{failures:?}");
}

#[test]
fn a_provisional_line_cannot_replace_measured_evidence() {
    restore_measured_line("");
}

#[test]
fn a_candidate_cannot_edit_a_measured_line() {
    restore_measured_line(&format!("{}\n", OLD.replace("\"seconds\":1", "\"seconds\":2")));
}

#[test]
fn an_appended_line_reads_an_identity_again_once() {
    let repo = fixture();
    let records = std::fs::read_to_string(repo.directory.path().join(FILE)).unwrap();
    let again = OLD.replace("\"seconds\":1", "\"seconds\":2");
    let failures =
        revision_refusals(&repo, |repo| repo.write(FILE, &format!("{records}{again}\n")));
    assert!(failures.is_empty(), "{failures:?}");
    // Two, as a merge of two changes that each read it would hold, are refused by line.
    let twice = again.replace("\"seconds\":2", "\"seconds\":3");
    let failures = revision_refusals(&fixture(), |repo| {
        repo.write(FILE, &format!("{records}{again}\n{twice}\n"));
    });
    let n = records.lines().count();
    assert_eq!(failures.len(), 1, "{failures:?}");
    let lines = format!("{FILE}:{} and {FILE}:{}: append one reading", n + 1, n + 2);
    assert!(failures[0].reason.contains(&lines), "{failures:?}");
}

#[test]
fn malformed_timings_print_a_reproducer_that_reads_them() {
    let repo = fixture();
    repo.write(FILE, "{bad json}\n");
    let mut options = repo.options();
    let verdict = crate::tests::gate(&options);
    let failure = verdict.failures.iter().find(|f| f.reason.contains(FILE)).unwrap();
    let base = failure.command.strip_prefix("scripts/gate --base ").expect(&failure.command);
    options.base = base.into();
    let reproduced = crate::tests::gate(&options);
    assert!(reproduced.failures.iter().any(|f| f.reason == failure.reason), "{reproduced:?}");
}

#[test]
fn invalid_durations_name_the_timing_line_before_replay() {
    for (seconds, build_seconds) in [("1e20", "0"), ("0", "1e20"), ("-1", "0"), ("0", "1e400")] {
        let (repo, records) = replay_fixture();
        let line = records.lines().count() + 1;
        let failures = revision_refusals(&repo, |repo| {
            repo.write(FILE, &format!(
                "{records}{{\"command\":\"retained row\",\"seconds\":{seconds},\"build_seconds\":{build_seconds}}}\n"
            ));
        });
        assert_eq!(failures.len(), 1, "{seconds}, {build_seconds}: {failures:?}");
        assert_eq!(failures[0].unit, "revision:hourly-timing");
        assert!(failures[0].reason.contains(&format!("{FILE}:{line}:")), "{failures:?}");
        if build_seconds != "1e400" {
            assert!(failures[0].reason.contains("86400"), "{failures:?}");
        }
    }
}

#[test]
fn inserting_a_reading_before_a_base_line_is_refused() {
    let (repo, records) = replay_fixture();
    let inserted = r#"{"command":"cargo test -p leaf --lib critical","seconds":2,"build_seconds":0,"evidence":"apportioned"}"#;
    let failures = revision_refusals(&repo, |repo| {
        repo.write(FILE, &format!("{inserted}\n{records}"));
    });
    assert!(
        failures.iter().any(|f| f.reason.contains("restore base timing line 1")),
        "{failures:?}"
    );
}
