use super::{manifest, own_simulator, swiftc, APP};
use std::{fs, path::Path, process::Command};

#[test]
#[ignore = "runs the call receiver and the account scene on a simulator"]
fn account_calls_wake_prewarm_and_follow_the_mounted_reader() {
    let dir = tempfile::tempdir().unwrap();
    let calls = manifest().join("../../modules/packages/calls");
    let read = |name: &str| fs::read_to_string(calls.join(name)).unwrap();
    let receiver = read("tests/Receiver.swift");
    let mut swift =
        APP.to_owned() + &read("tests/Doubles.swift") + receiver.split_once("@main").unwrap().0;
    for source in [
        read("swift/Calls.swift"),
        fs::read_to_string(manifest().join("../intents/AccountCallSession.swift")).unwrap(),
    ] {
        for line in source
            .lines()
            .filter(|s| !s.starts_with("import ") && !s.starts_with("let exact_app_modules_"))
        {
            swift.push_str(line);
            swift.push('\n');
        }
    }
    let links = dir.path().join("Links.swift");
    let skipped = swift.replace("func windowlessView(", "func skippedView(");
    assert_ne!(swift, skipped);
    let programs = [("AccountCalls", swift), ("MissedLaunch", skipped)].map(|(name, source)| {
        fs::write(&links, source).unwrap();
        let program = dir.path().join(name);
        swiftc(
            dir.path(),
            &[
                "--sdk",
                "iphonesimulator",
                "swiftc",
                "-parse-as-library",
                "-target",
                "arm64-apple-ios16.0-simulator",
            ],
            &[
                links.clone(),
                manifest().join("swift/AccountOriginStartup.swift"),
                manifest().join("swift/AccountOriginHost.swift"),
                manifest().join("tests/scenes/Calls.swift"),
                manifest().join("../quick-actions/Collection.swift"),
                manifest().join("../restoration/OriginRecord.swift"),
            ],
            &["-o", program.to_str().unwrap()],
        );
        program
    });
    let Some(sim) = own_simulator::create(Path::new("xcrun"), "iPhone 18 Pro") else {
        eprintln!("No iOS runtime. Only compiled the account calls scene.");
        return;
    };
    for (program, expected) in programs.iter().zip([0, 12]) {
        let run = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(program)
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.code(), Some(expected), "{program:?}: {errors}");
        if expected == 0 {
            assert!(String::from_utf8_lossy(&run.stdout).contains("Account calls passed"));
        } else {
            for input in [
                "URL",
                "universal link",
                "quick action",
                "quick action button",
                "restoration",
            ] {
                assert!(errors.contains(input), "{input}: {errors}");
            }
        }
    }
}
