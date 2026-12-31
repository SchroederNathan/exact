//! The client of `exact:http`, compiled with the transport whose frames it shares.
use super::*;

/// Each copy has its own package, so the JVM loads it beside the others. The copies wait less
/// than the app for a byte to move.
#[test]
#[ignore = "compiles the Android client of exact:http with kotlinc and runs AppHttpTest on the JVM"]
fn app_http_sends_a_body_once_and_refuses_each_seed() {
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let android_jar = tools::android_jar(36, true);
    let root = repo_root().join("android/hybrid");
    let host = root.join("app/src/main/java/exact/android");
    let nanos = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    let stage = TempDir(
        std::env::temp_dir().join(format!("exact-app-http-{}-{nanos}", std::process::id())),
    );
    fs::create_dir_all(&stage.0).unwrap();
    let source = fs::read_to_string(host.join("ibex/AppHttp.kt")).unwrap();
    let seeds = [
        ("real", "", "STILL_MS = 60_000", "STILL_MS = 1_500"),
        (
            "forgetful",
            "the settings are on disk before a request",
            "                first()\n",
            "",
        ),
        (
            "unheard",
            "the app hears a server that refuses before it has read the body",
            "client.shutdownOutput()",
            "close()",
        ),
        (
            "blocked",
            "the app hears a server that refuses before it has read the body",
            "            upstream.close()\n",
            "",
        ),
        (
            "hoarding",
            "the parts of a body leave no copies behind",
            "        data.get(part, 0, size)\n        connect().outputStream.write(part, 0, size)",
            "        connect().outputStream.write(ByteArray(size).also { data.get(it) })",
        ),
        (
            "draining",
            "a lost network ends the body",
            "if (\"reset\" in error.message.orEmpty()) break",
            "if (error.message != null) break",
        ),
        (
            "endless",
            "a server that stops reading ends the request",
            "TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - moved).toInt()",
            "0",
        ),
        (
            "impatient",
            "a body that keeps moving takes as long as it needs",
            "if (open) moved = System.nanoTime()",
            "",
        ),
        (
            "abrupt",
            "a response that keeps moving takes as long as it needs",
            "            moved = System.nanoTime()\n            to.write",
            "            to.write",
        ),
        (
            "masked",
            "the app hears why TLS failed",
            "else error.message",
            "else \"the connection was lost\"",
        ),
        (
            "nameless",
            "a device sees its own name and nothing that the app did not write",
            "if (plain) connection.setRequestProperty",
            "if (false) connection.setRequestProperty",
        ),
        (
            "remembering",
            "a device sees its own name and nothing that the app did not write",
            "${UUID.randomUUID()}.$PLAIN_HTTP",
            "$PLAIN_HTTP",
        ),
        (
            "stuck",
            "closing a request ends its blocked body",
            "        sockets.forEach { runCatching(it::close) }\n",
            "",
        ),
    ];
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect"])
        .arg("-cp")
        .arg(std::env::join_paths([&stdlib, &android_jar]).unwrap());
    let mut add = |file: &str, package: &str, source: String| {
        let header = format!("package exact.android.{package}\n\nimport exact.android.*\n");
        let staged = stage.0.join(format!("{file}.kt"));
        fs::write(
            &staged,
            source.replacen("package exact.android\n", &header, 1),
        )
        .unwrap();
        compile.arg(staged);
    };
    for (name, _, from, to) in seeds {
        assert_eq!(source.matches(from).count(), 1, "{name} seed");
        let copy = source
            .replacen(from, to, 1)
            .replace("STILL_MS = 60_000", "STILL_MS = 1_500");
        add(name, name, copy);
    }
    // Compile the real client with uploads and the seeded copies without them.
    let upload = fs::read_to_string(host.join("ibex/AppUpload.kt")).unwrap();
    add("AppUpload", "real", upload);
    let classes = stage.0.join("classes");
    run_checked(
        compile
            .arg(host.join("HttpTransport.kt"))
            .arg(host.join("PlatformHttpEngineBackend.kt"))
            .arg(host.join("images/AppFiles.kt"))
            .arg(host.join("ibex/AppUploadStub.kt"))
            .arg(host.join("ibex/AppDownloadStub.kt"))
            .arg(root.join("tests/jvm/AppHttpTest.kt"))
            .arg("-d")
            .arg(&classes),
        "kotlinc AppHttp",
    );
    names_no_settings_stub(&classes, "AppHttpTest");
    let stdout = run_checked(
        jdk.command("java")
            .arg(SEND_HOST)
            .arg("-cp")
            .arg(std::env::join_paths([&classes, &stdlib, &android_jar]).unwrap())
            .arg("exact.android.AppHttpTest")
            .args(seeds[1..].iter().flat_map(|(name, case, ..)| [name, case])),
        "java AppHttpTest",
    );
    println!("{stdout}");
    let receipt = format!("AppHttpTest passed; refused {} seeds", seeds.len() - 1);
    assert!(stdout.lines().any(|line| line == receipt), "{stdout}");
}
