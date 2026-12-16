//! Resolve the tools the three Android JVM probes will actually run.

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn unavailable(reason: &str) -> ! {
    // Only a single scheduled probe can report an unavailable process without
    // discarding results from other tests in the same binary.
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--ignored")
        && args.iter().any(|arg| arg == "--exact")
        && args.iter().filter(|arg| !arg.starts_with('-')).count() == 1
    {
        eprintln!("Android JVM probe unavailable (exit 77): {reason}");
        std::process::exit(77);
    }
    panic!("Android JVM probe unavailable: {reason}");
}

pub struct Jdk(Option<PathBuf>);

impl Jdk {
    pub fn resolve() -> Self {
        let studio = PathBuf::from("/Applications/Android Studio.app/Contents/jbr/Contents/Home");
        let home = env::var_os("JAVA_HOME")
            .map(PathBuf::from)
            .into_iter()
            .chain([studio])
            .find(|dir| dir.join("bin/java").is_file());
        let jdk = Self(home);
        for name in ["java", "javac"] {
            let version = jdk
                .command(name)
                .arg("--version")
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| {
                    String::from_utf8_lossy(&out.stdout)
                        .split_whitespace()
                        .nth(1)?
                        .split(['.', '-'])
                        .next()?
                        .parse::<u32>()
                        .ok()
                });
            if version.is_none_or(|major| major < 17) {
                unavailable(&format!("{name} 17 or newer required"));
            }
        }
        jdk
    }

    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let program = Path::new(program.as_ref());
        let Some(home) = &self.0 else {
            let mut cmd = Command::new(program);
            cmd.env_remove("JAVA_HOME");
            return cmd;
        };
        let bin = home.join("bin");
        let mut cmd = if program == Path::new("java") || program == Path::new("javac") {
            Command::new(bin.join(program))
        } else {
            Command::new(program)
        };
        let path = env::var_os("PATH").unwrap_or_default();
        let path = env::join_paths([bin].into_iter().chain(env::split_paths(&path))).unwrap();
        cmd.env("JAVA_HOME", home).env("PATH", path);
        cmd
    }
}

pub fn android_jar(minimum: u32, allow_newer: bool) -> PathBuf {
    let mut roots = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        roots.extend([home.join("Library/Android/sdk"), home.join("Android/Sdk")]);
    }
    for root in roots {
        let platforms = root.join("platforms");
        if !allow_newer {
            let jar = platforms.join(format!("android-{minimum}/android.jar"));
            if jar.is_file() {
                return jar;
            }
            continue;
        }
        let Ok(entries) = platforms.read_dir() else {
            continue;
        };
        let best = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let api: u32 = name
                    .to_str()?
                    .strip_prefix("android-")?
                    .split(['.', '-'])
                    .next()?
                    .parse()
                    .ok()?;
                let jar = entry.path().join("android.jar");
                (api >= minimum && jar.is_file()).then_some((api, jar))
            })
            .max();
        if let Some((_, jar)) = best {
            return jar;
        }
    }
    let suffix = if allow_newer { "+" } else { "" };
    unavailable(&format!(
        "Android API {minimum}{suffix} android.jar required"
    ))
}

pub fn kotlin() -> (Option<PathBuf>, Option<PathBuf>) {
    let studio = "/Applications/Android Studio.app/Contents/plugins/Kotlin/kotlinc/bin/kotlinc";
    let path = env::var_os("PATH").unwrap_or_default();
    let candidates = [
        env::var_os("KOTLINC").map(PathBuf::from),
        Some(PathBuf::from(studio)),
        env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/kotlinc/bin/kotlinc")),
    ];
    let library = env::var_os("KOTLIN_STDLIB")
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let mut first = None;
    for candidate in candidates
        .into_iter()
        .flatten()
        .chain(env::split_paths(&path).map(|dir| dir.join("kotlinc")))
    {
        if !candidate.is_file() {
            continue;
        }
        let Ok(compiler) = candidate.canonicalize() else {
            continue;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !compiler
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                continue;
            }
        }
        if let Some(stdlib) = library.clone().or_else(|| {
            let root = compiler.parent()?.parent()?;
            ["lib", "libexec/lib"]
                .map(|dir| root.join(dir).join("kotlin-stdlib.jar"))
                .into_iter()
                .find(|p| p.is_file())
        }) {
            return (Some(compiler), Some(stdlib));
        }
        first.get_or_insert(compiler);
    }
    // Predictive Back can supply a missing compiler or library from Gradle.
    (first, library)
}
