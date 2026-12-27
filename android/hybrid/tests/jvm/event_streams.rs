//! The reader of declared streams (LLP 1016.000 D12) against servers in the test process.
use super::*;

const HOST: &str = "app/src/main/java/exact/android";

/// Each copy has its own package, so the JVM loads it beside the others.
#[test]
#[ignore = "compiles the Android reader of event_streams with kotlinc and runs it on the JVM"]
fn a_stream_reaches_the_engine_in_order_and_each_seed_is_refused() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let stage = tempfile::tempdir().unwrap();
    let source = fs::read_to_string(root.join(HOST).join("streams/EventStreams.kt")).unwrap();
    let seeds = [
        ("real", "", "", ""),
        (
            "compressed",
            "the server gets the headers of the request and no wish for gzip",
            "\"identity\"",
            "\"gzip\"",
        ),
        (
            "following",
            "a redirect ends the stream",
            "instanceFollowRedirects = false",
            "instanceFollowRedirects = true",
        ),
        (
            "flooding",
            "the engine takes one small part at a time",
            "                taken.acquire()\n",
            "",
        ),
        (
            "patient",
            "a server that never ends its headers is silent",
            "if (started) return host.input(id, IDLE, 0, ByteArray(0))",
            "if (started) return",
        ),
        (
            "deaf",
            "each byte renews the time that a server may be silent",
            "        hear()\n        taken.release()",
            "        taken.release()",
        ),
        (
            "hasty",
            "a connection waits before it opens and can be stopped until then",
            "SystemClock.elapsedRealtime() + wait",
            "SystemClock.elapsedRealtime()",
        ),
        (
            "asleep",
            "an app that slept hears once that the stream was silent",
            "kind >= CLOSED && due",
            "false && due",
        ),
        (
            "lingering",
            "a stopped stream closes its socket and says nothing more",
            "        connection?.disconnect()\n        taken.release()",
            "        taken.release()",
        ),
    ];
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([&stdlib, &android_jar]).unwrap());
    for (name, _, from, to) in seeds {
        assert!(
            name == "real" || source.matches(from).count() == 1,
            "{name}"
        );
        let package = format!("package exact.android.{name}\n\nimport exact.android.*\n");
        let copy = (source.replacen(from, to, 1)).replacen("package exact.android\n", &package, 1);
        let staged = stage.path().join(format!("{name}.kt"));
        fs::write(&staged, copy).unwrap();
        compile.arg(staged);
    }
    let tests = root.join("tests/jvm/streams");
    let jar = stage.path().join("streams.jar");
    run_checked(
        compile
            .arg(tests.join("SystemClock.kt"))
            .arg(tests.join("EventStreamsTest.kt"))
            .arg("-d")
            .arg(&jar),
        "kotlinc EventStreams",
    );
    let stdout = run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([&jar, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.EventStreamsTest")
            .args(seeds[1..].iter().flat_map(|(name, case, ..)| [name, case])),
        "java EventStreamsTest",
    );
    let receipt = format!("EventStreamsTest passed; refused {} seeds", seeds.len() - 1);
    assert!(stdout.lines().any(|line| line == receipt), "{stdout}");
}

/// The activity compiles against either file, so both declare the same functions.
#[test]
fn the_stub_declares_what_the_reader_declares() {
    let host = repo_root().join("android/hybrid").join(HOST);
    let declared = |file: &str| -> Vec<String> {
        let source = fs::read_to_string(host.join(file)).unwrap();
        let outer = source.lines().filter(|line| line.starts_with("internal "));
        let mut names: Vec<_> = outer
            .filter(|line| line.contains("fun ") || line.contains("const "))
            .map(|line| {
                let line = line.replace("inline ", "").replace("StreamSlot.", "");
                let line = line.replace("EventStreams.", "");
                line.split([':', '{', '='])
                    .next()
                    .unwrap()
                    .trim()
                    .to_owned()
            })
            .collect();
        names.sort();
        names
    };
    let mut real = declared("streams/EventStreams.kt");
    // The class has these two as members.
    real.extend(["internal fun close()".into(), "internal fun wake()".into()]);
    real.sort();
    assert_eq!(declared("EventStreamsStub.kt"), real);
}
