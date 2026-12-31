#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn tool(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn signing() -> &'static str {
    let package = include_str!("../../package-apk.sh");
    let (_, rest) = package.split_once("\"$stage/aligned.apk\"\n").unwrap();
    rest.split_once("echo \"[6/6]").unwrap().0
}

#[test]
fn an_apk_is_signed_with_the_key_of_the_app_unless_it_is_a_development_build() {
    let checks = include_str!("../../kotlin.sh");
    let start = checks.find("require_signing_key() {").unwrap();
    let (check, _) = checks[start..].split_once("require_ndk()").unwrap();
    let sign = signing();
    let probe = format!(
        r#"set -eu
{check}
development=$1 play_input=$2 stage=$3 storage=$3 build_tools=$3
PATH="$3:$PATH"
exec 3> /dev/null
require_signing_key
echo compiling
{sign}"#
    );
    let dir = tempfile::tempdir().unwrap();
    tool(
        dir.path(),
        "java",
        r#"test "$EXACT_STORE_PASSWORD" != wrong && test "$EXACT_KEY_PASSWORD" != wrong"#,
    );
    tool(
        dir.path(),
        "apksigner",
        r#"echo "apksigner $* ${EXACT_KEY_PASSWORD:-}""#,
    );
    fs::write(dir.path().join("debug.keystore"), "").unwrap();
    let run = |development: &str, play: &str, settings: &[(&str, &str)]| {
        let output = Command::new("/bin/sh")
            .args(["-c", &probe, "sh", development, play])
            .arg(dir.path())
            .env("XDG_CACHE_HOME", dir.path().join("cache"))
            .env_remove("EXACT_STORE_KEYSTORE")
            .env_remove("EXACT_STORE_ALIAS")
            .env_remove("EXACT_STORE_PASSWORD")
            .env_remove("EXACT_KEY_PASSWORD")
            .envs(settings.iter().copied())
            .output()
            .unwrap();
        let text = [output.stdout, output.stderr].map(|bytes| String::from_utf8(bytes).unwrap());
        (output.status.code(), text.concat())
    };
    let key = [
        ("EXACT_STORE_KEYSTORE", "/keys/my app.p12"),
        ("EXACT_STORE_ALIAS", "release"),
        ("EXACT_STORE_PASSWORD", "open sesame"),
    ];
    let own = "--ks /keys/my app.p12 --ks-pass env:EXACT_STORE_PASSWORD --ks-key-alias release --key-pass env:EXACT_KEY_PASSWORD";
    let (code, text) = run("0", "", &key);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains(own) && text.ends_with(" open sesame\n"),
        "{text}"
    );
    let separate = [&key[..], &[("EXACT_KEY_PASSWORD", "own")]].concat();
    let (_, text) = run("0", "", &separate);
    assert!(text.contains(own) && text.ends_with(" own\n"), "{text}");

    assert!(!dir.path().join("cache").exists());

    let test = "debug.keystore --ks-pass pass:android --ks-key-alias exact --key-pass pass:android";
    for (development, play, settings) in [
        ("0", "", &[][..]),
        ("1", "", &key),
        ("1", "", &key[..1]),
        ("0", "play", &key[..1]),
    ] {
        let (code, text) = run(development, play, settings);
        assert_eq!(code, Some(0), "{text}");
        assert!(text.contains(test), "{text}");
    }
    // A part of the settings or a wrong password stops the build before it compiles.
    let mut wrong = key;
    wrong[2].1 = "wrong";
    let wrong_key = [&key[..], &[("EXACT_KEY_PASSWORD", "wrong")]].concat();
    for (settings, reason) in [
        (
            &[("EXACT_KEY_PASSWORD", "own")][..],
            "or none of them for a test key",
        ),
        (&key[..1], "or none of them for a test key"),
        (&key[1..], "or none of them for a test key"),
        (
            &wrong_key[..],
            "Cannot use the key release in /keys/my app.p12",
        ),
        (&wrong, "Cannot use the key release in /keys/my app.p12"),
    ] {
        let (code, text) = run("0", "", settings);
        assert_eq!(code, Some(2), "{text}");
        assert!(
            text.contains(reason) && !text.contains("compiling"),
            "{text}"
        );
    }
}

#[test]
fn a_new_checkout_signs_with_the_test_key_of_the_first_one() {
    let sign = signing();
    let probe = format!(
        r#"set -eu
own_key=0 stage=$1/stage storage=$1 build_tools=$2
exec 3>/dev/null
keytool() {{
    while [ "$1" != -keystore ]; do shift; done
    name=${{storage##*/}}
    echo "$name" > "$2"
    # Another build can publish its key while this one generates a pair.
    if [ "$name" = racing ]; then
        echo winner > "$XDG_CACHE_HOME/exact/android/debug.keystore"
    fi
}}
{sign}"#
    );
    let dir = tempfile::tempdir().unwrap();
    tool(
        dir.path(),
        "apksigner",
        r#"while [ "$1" != --ks ]; do shift; done
test -s "$2"
cat "$2""#,
    );
    let run = |cache: &str, checkout: &str| {
        let checkout = dir.path().join(checkout);
        let cache = dir.path().join(cache);
        fs::create_dir_all(checkout.join("stage")).unwrap();
        Command::new("/bin/sh")
            .args(["-c", &probe, "sh"])
            .arg(checkout)
            .arg(dir.path())
            .env("XDG_CACHE_HOME", cache)
            .output()
            .unwrap()
    };
    let key = |cache: &str, checkout: &str| {
        let output = run(cache, checkout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        let local = dir.path().join(checkout).join("debug.keystore");
        assert_eq!(fs::read(local).unwrap(), output.stdout);
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(key("cache", "first"), "first\n");
    assert_eq!(key("cache", "second"), "first\n");

    // An older checkout seeds an empty cache, but leaves a populated one alone.
    let old = dir.path().join("old");
    fs::create_dir(&old).unwrap();
    let existing = old.join("debug.keystore");
    fs::write(&existing, "").unwrap();
    assert!(!run("other", "old").status.success());
    let shared = dir.path().join("other/exact/android/debug.keystore");
    assert!(!shared.exists());
    fs::write(&existing, "old").unwrap();
    fs::set_permissions(&existing, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(key("cache", "old"), "old");
    assert_eq!(key("cache", "third"), "first\n");
    assert_eq!(key("other", "old"), "old");
    assert_eq!(key("other", "fourth"), "old");
    let mode = fs::metadata(shared).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let broken = dir.path().join("broken/exact/android");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("debug.keystore"), "").unwrap();
    assert!(!run("broken", "clean").status.success());
    assert!(!dir.path().join("clean/debug.keystore").exists());

    fs::create_dir_all(dir.path().join("race/exact/android")).unwrap();
    assert_eq!(key("race", "racing"), "winner\n");

    // The installed builder uses the shared directory as its own storage.
    assert_eq!(key("installed", "installed/exact/android"), "android\n");
    assert_eq!(key("installed", "checkout"), "android\n");

    let blocked = dir.path().join("blocked/exact/android/debug.keystore");
    fs::create_dir_all(&blocked).unwrap();
    let output = run("blocked", "old");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("debug.keystore"));
    assert!(fs::read_dir(blocked).unwrap().next().is_none());
}
