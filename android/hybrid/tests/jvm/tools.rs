//! Resolve the tools the three Android JVM probes will actually run.

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

fn setting(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub(super) fn isolated(mut args: impl Iterator<Item = String>) -> bool {
    let (mut ignored, mut exact, mut filters) = (false, false, 0);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                filters += args.count();
                break;
            }
            "--ignored" => ignored = true,
            "--exact" => exact = true,
            "--skip" | "--test-threads" | "--format" | "--logfile" | "--shuffle-seed"
            | "--color" | "-Z" => {
                args.next();
            }
            value if !value.starts_with('-') => filters += 1,
            _ => {}
        }
    }
    ignored && exact && filters == 1
}

pub fn unavailable(reason: &str) -> ! {
    // Exiting would discard the other tests' results in a combined run.
    if isolated(env::args().skip(1)) {
        eprintln!("Android JVM probe unavailable (exit 77): {reason}");
        std::process::exit(77);
    }
    panic!("Android JVM probe unavailable: {reason}");
}

pub struct Jdk(Option<PathBuf>);

impl Jdk {
    pub fn resolve() -> Self {
        let (jdk, source) = if let Some(home) = setting("JAVA_HOME") {
            (Self(Some(home)), "JAVA_HOME")
        } else {
            let studio = Self(Some(
                "/Applications/Android Studio.app/Contents/jbr/Contents/Home".into(),
            ));
            if studio.check().is_ok() {
                return studio;
            }
            (Self(None), "PATH")
        };
        if let Err(reason) = jdk.check() {
            unavailable(&format!(
                "{source} requires Java and javac 17 or newer. {reason}"
            ));
        }
        jdk
    }

    fn check(&self) -> Result<(), String> {
        for name in ["java", "javac"] {
            let mut cmd = self.command(name);
            let path = Path::new(cmd.get_program()).display().to_string();
            let out = cmd
                .arg("--version")
                .output()
                .map_err(|e| format!("{path}: {e}"))?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                return Err(format!(
                    "{path} exited with {}: {}",
                    out.status,
                    stderr.trim()
                ));
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            let major = stdout
                .split_whitespace()
                .nth(1)
                .and_then(|v| v.split(['.', '-', '+', '_']).next())
                .and_then(|v| v.parse::<u32>().ok());
            if major.is_none_or(|v| v < 17) {
                return Err(format!(
                    "{path} reported {:?}",
                    stdout.lines().next().unwrap_or_default()
                ));
            }
        }
        Ok(())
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
        .filter_map(setting)
        .collect::<Vec<_>>();
    if let Some(home) = setting("HOME") {
        roots.extend([home.join("Library/Android/sdk"), home.join("Android/Sdk")]);
    }
    for root in &roots {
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
        "Android API {minimum}{suffix} android.jar required under {roots:?}"
    ))
}

pub fn kotlin() -> (Option<PathBuf>, Option<PathBuf>) {
    let studio = "/Applications/Android Studio.app/Contents/plugins/Kotlin/kotlinc/bin/kotlinc";
    let path = env::var_os("PATH").unwrap_or_default();
    let selected = setting("KOTLINC");
    let library = setting("KOTLIN_STDLIB");
    if let Some(file) = &library {
        if !file.is_file() {
            unavailable(&format!(
                "KOTLIN_STDLIB file not found at {}",
                file.display()
            ));
        }
    }
    let mut candidates = Vec::new();
    if let Some(compiler) = &selected {
        candidates.push(compiler.clone());
    } else {
        candidates.push(PathBuf::from(studio));
        if let Some(home) = setting("HOME") {
            candidates.push(home.join(".local/kotlinc/bin/kotlinc"));
        }
        candidates.extend(
            env::split_paths(&path)
                .filter(|dir| !dir.as_os_str().is_empty())
                .map(|dir| dir.join("kotlinc")),
        );
    }
    let mut first = None;
    for candidate in candidates {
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
    if let Some(path) = selected {
        if first.is_none() {
            unavailable(&format!("KOTLINC is not executable at {}", path.display()));
        }
        unavailable(&format!("set KOTLIN_STDLIB for {}", path.display()));
    }
    // Predictive Back can supply a missing compiler or library from Gradle.
    (first, library)
}
