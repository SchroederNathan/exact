use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    if env::var("CARGO_CFG_TARGET_VENDOR").as_deref() != Ok("apple") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let swift_root = manifest_dir.parent().unwrap();
    let abi_header = swift_root
        .parent()
        .unwrap()
        .join("abi/include/exact_library.h");
    let c_include = swift_root.join("Sources/CExactLibrary");
    let sdk_dir = swift_root.join("Sources/ExactApp");
    let notes_swift = manifest_dir.join("src/Notes.swift");
    let careless_swift = manifest_dir.join("src/Careless.swift");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    println!("cargo::rerun-if-changed={}", abi_header.display());
    println!(
        "cargo::rerun-if-changed={}",
        c_include.join("module.modulemap").display()
    );
    println!(
        "cargo::rerun-if-changed={}",
        c_include.join("shim.h").display()
    );
    println!("cargo::rerun-if-changed={}", notes_swift.display());
    println!("cargo::rerun-if-changed={}", careless_swift.display());
    println!("cargo::rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    println!("cargo::rerun-if-env-changed=RUSTFLAGS");

    let mut sdk_sources: Vec<PathBuf> = fs::read_dir(&sdk_dir)
        .expect("read Sources/ExactApp")
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("swift"))
        .collect();
    sdk_sources.sort();
    for source in &sdk_sources {
        println!("cargo::rerun-if-changed={}", source.display());
    }

    let (sdk_name, swift_target) = apple_target();
    let sdk_path = xcrun_sdk_path(sdk_name);
    let release = is_release();
    let sanitizer = detect_sanitizer();
    let module_cache = out_dir.join("module-cache");
    fs::create_dir_all(&module_cache).expect("create module cache");

    // 1. Build the ExactApp module and static library.
    let mut cmd = swiftc_base(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args([
        "-parse-as-library",
        "-emit-library",
        "-static",
        "-emit-module",
    ])
    .args(["-module-name", "ExactApp"])
    .arg("-I")
    .arg(&c_include)
    .arg("-emit-module-path")
    .arg(out_dir.join("ExactApp.swiftmodule"))
    .arg("-o")
    .arg(out_dir.join("libExactApp.a"))
    .args(&sdk_sources);
    run(cmd, "compile ExactApp");

    // 2. Build the Notes fixture into its own static library.
    let mut cmd = swiftc_base(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args(["-parse-as-library", "-emit-library", "-static"])
        .args(["-module-name", "ExactNotesSwift"])
        .arg("-I")
        .arg(&c_include)
        .arg("-I")
        .arg(&out_dir)
        .arg("-o")
        .arg(out_dir.join("libexact_notes_swift.a"))
        .arg(&notes_swift);
    run(cmd, "compile Notes.swift");

    // 3. Build the test-only Swift apps in a separate static library so binaries linking only
    //    `exact_library_notes_swift` pull no test code.
    let mut cmd = swiftc_base(&sdk_path, &swift_target, &module_cache, release, sanitizer);
    cmd.args(["-parse-as-library", "-emit-library", "-static"])
        .args(["-module-name", "ExactCarelessSwift"])
        .arg("-I")
        .arg(&c_include)
        .arg("-I")
        .arg(&out_dir)
        .arg("-o")
        .arg(out_dir.join("libexact_careless_swift.a"))
        .arg(&careless_swift);
    run(cmd, "compile Careless.swift");

    println!("cargo::rustc-link-search=native={}", out_dir.display());
    println!(
        "cargo::rustc-link-search=native={}/usr/lib/swift",
        sdk_path.display()
    );
    println!("cargo::rustc-link-search=native=/usr/lib/swift");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
        // Apple swiftc emits an Apple-specific ASan version-check symbol while rustc links LLVM's
        // ASan runtime (`v8`). Alias it when rustc supplies its own runtime so plain
        // `RUSTFLAGS=-Zsanitizer=address` links without extra flags.
        if sanitizer == Some("address") && !has_rustflag("external-clangrt") {
            if let Some(sym) = apple_asan_version_symbol(&out_dir.join("libExactApp.a")) {
                println!(
                    "cargo::rustc-link-arg=-Wl,-alias,___asan_version_mismatch_check_v8,{sym}"
                );
            }
        }
    }
    println!("cargo::rustc-link-lib=static=exact_notes_swift");
    println!("cargo::rustc-link-lib=static=exact_careless_swift");
    println!("cargo::rustc-link-lib=static=ExactApp");
}

fn apple_target() -> (&'static str, String) {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".into());
    let swift_arch = match arch.as_str() {
        "aarch64" => "arm64",
        other => other,
    };
    let target = env::var("TARGET").unwrap_or_default();
    match os.as_str() {
        "ios" => {
            let sim =
                env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim") || target.contains("-sim");
            if sim {
                (
                    "iphonesimulator",
                    format!("{swift_arch}-apple-ios16.0-simulator"),
                )
            } else {
                ("iphoneos", format!("{swift_arch}-apple-ios16.0"))
            }
        }
        _ => ("macosx", format!("{swift_arch}-apple-macos14.0")),
    }
}

fn xcrun_sdk_path(sdk: &str) -> PathBuf {
    let output = Command::new("xcrun")
        .args(["--sdk", sdk, "--show-sdk-path"])
        .output()
        .expect("xcrun --show-sdk-path");
    assert!(
        output.status.success(),
        "xcrun failed for {sdk}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    PathBuf::from(String::from_utf8(output.stdout).unwrap().trim())
}

fn is_release() -> bool {
    matches!(env::var("OPT_LEVEL").as_deref(), Ok("2" | "3" | "s" | "z"))
        || env::var("PROFILE").as_deref() == Ok("release")
}

fn has_rustflag(needle: &str) -> bool {
    let encoded = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    let raw = env::var("RUSTFLAGS").unwrap_or_default();
    encoded.contains(needle) || raw.contains(needle)
}

fn detect_sanitizer() -> Option<&'static str> {
    if has_rustflag("sanitizer=address") {
        Some("address")
    } else if has_rustflag("sanitizer=thread") {
        Some("thread")
    } else {
        None
    }
}

fn apple_asan_version_symbol(archive: &Path) -> Option<String> {
    let output = Command::new("nm").args(["-u"]).arg(archive).output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .find(|sym| sym.starts_with("___asan_version_mismatch_check_apple_clang_"))
        .map(str::to_owned)
}

fn swiftc_base(
    sdk: &Path,
    target: &str,
    module_cache: &Path,
    release: bool,
    sanitizer: Option<&str>,
) -> Command {
    let mut cmd = Command::new("xcrun");
    cmd.args([
        "swiftc",
        "-swift-version",
        "6",
        "-enable-upcoming-feature",
        "NonisolatedNonsendingByDefault",
        "-warnings-as-errors",
    ])
    .arg("-sdk")
    .arg(sdk)
    .args(["-target", target])
    .arg("-module-cache-path")
    .arg(module_cache);
    if release {
        cmd.args(["-O", "-whole-module-optimization"]);
    } else {
        cmd.args(["-Onone", "-gline-tables-only"]);
    }
    if let Some(san) = sanitizer {
        cmd.arg(format!("-sanitize={san}"));
    }
    cmd
}

fn run(mut cmd: Command, what: &str) {
    let output = cmd.output().unwrap_or_else(|e| panic!("{what}: {e}"));
    assert!(
        output.status.success(),
        "{what} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
