//! Gradle-free Maven package resolver, AAR/JAR unpacker, lock file (`kotlin.lock.json`), and
//! `code.kotlin` configuration loader for `app.kt` (LLP 1279 D6).

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DEFAULT_REPOS: &[&str] = &[
    "https://repo1.maven.org/maven2",
    "https://dl.google.com/dl/android/maven2",
];

pub(crate) const LOCK_FILE: &str = "kotlin.lock.json";

/// Parsed `code.kotlin` settings from `<app>/app.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KotlinConfig {
    pub(crate) sources: Vec<PathBuf>,
    pub(crate) dependencies: Vec<String>,
    pub(crate) repositories: Vec<String>,
    pub(crate) local_jars: Vec<PathBuf>,
    pub(crate) plugins: Vec<String>,
    pub(crate) coroutines: Option<bool>,
    pub(crate) flags: Vec<String>,
    pub(crate) watch: Vec<PathBuf>,
}

/// Resolved JVM/Android artifacts staged for `kotlinc`, `D8`/`R8`, and hostless `URLClassLoader`.
#[derive(Clone, Debug, Default)]
pub(crate) struct ResolvedKotlinDeps {
    pub(crate) classpath_jars: Vec<PathBuf>,
    pub(crate) proguard_files: Vec<PathBuf>,
    pub(crate) jni_libs: BTreeMap<String, Vec<PathBuf>>,
    pub(crate) watch_files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Coord {
    group: String,
    artifact: String,
    version: String,
    classifier: Option<String>,
    packaging: Option<String>,
}

impl Coord {
    fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let (coords, packaging) = match trimmed.split_once('@') {
            Some((c, ext)) if !ext.is_empty() => (c, Some(ext.to_owned())),
            Some(_) => {
                return Err(format!(
                    "app.json: invalid Maven coordinate `{raw}`; expected `group:artifact:version`."
                ))
            }
            None => (trimmed, None),
        };
        let parts: Vec<&str> = coords.split(':').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return Err(format!(
                "app.json: invalid Maven coordinate `{raw}`; expected `group:artifact:version`."
            ));
        }
        if parts.iter().any(|p| p.trim().is_empty()) {
            return Err(format!(
                "app.json: invalid Maven coordinate `{raw}`; empty coordinate segment."
            ));
        }
        Ok(Self {
            group: parts[0].trim().to_owned(),
            artifact: parts[1].trim().to_owned(),
            version: parts[2].trim().to_owned(),
            classifier: parts.get(3).map(|s| s.trim().to_owned()),
            packaging,
        })
    }

    fn ga(&self) -> String {
        match &self.classifier {
            Some(c) => format!("{}:{}:{c}", self.group, self.artifact),
            None => format!("{}:{}", self.group, self.artifact),
        }
    }

    fn canonical(&self) -> String {
        match &self.classifier {
            Some(c) => format!("{}:{}:{}:{c}", self.group, self.artifact, self.version),
            None => format!("{}:{}:{}", self.group, self.artifact, self.version),
        }
    }

    fn rel_dir(&self) -> String {
        format!(
            "{}/{}/{}",
            self.group.replace('.', "/"),
            self.artifact,
            self.version
        )
    }

    fn file_name(&self, ext: &str) -> String {
        match &self.classifier {
            Some(c) => format!("{}-{}-{c}.{ext}", self.artifact, self.version),
            None => format!("{}-{}.{ext}", self.artifact, self.version),
        }
    }
}

/// Loads `code.kotlin` (plus matching host override) from `<app>/app.json`.
pub(crate) fn load_kotlin_config(app: &Path, target: &str) -> Result<KotlinConfig, String> {
    let manifest_path = app.join("app.json");
    if !manifest_path.is_file() {
        return Ok(KotlinConfig::default());
    }
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("app.json could not be parsed: {e}"))?;
    let Some(section) = json.pointer("/code/kotlin") else {
        return Ok(KotlinConfig::default());
    };
    let obj = section
        .as_object()
        .ok_or_else(|| "app.json: `code.kotlin` must be an object.".to_owned())?;

    let app_canon = app.canonicalize().unwrap_or_else(|_| app.to_path_buf());
    let mut cfg = KotlinConfig::default();
    cfg.watch.push(app_canon.join("app.json"));
    merge_kotlin_layer(&app_canon, "kotlin", obj, &mut cfg)?;

    let host_key = if target.starts_with("wasm32") {
        Some("web")
    } else if target.contains("android") {
        Some("android")
    } else {
        None
    };
    if let Some(hk) = host_key {
        if let Some(sub) = obj.get(hk) {
            let sub_obj = sub
                .as_object()
                .ok_or_else(|| format!("app.json: `code.kotlin.{hk}` must be an object."))?;
            merge_kotlin_layer(&app_canon, &format!("kotlin.{hk}"), sub_obj, &mut cfg)?;
        }
    }
    let dedup: BTreeSet<PathBuf> = cfg.watch.into_iter().collect();
    cfg.watch = dedup.into_iter().collect();
    Ok(cfg)
}

fn merge_kotlin_layer(
    app: &Path,
    ctx: &str,
    obj: &serde_json::Map<String, Value>,
    out: &mut KotlinConfig,
) -> Result<(), String> {
    if let Some(sources) = obj.get("sources") {
        let arr = sources.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.sources` must be a list of file paths.")
        })?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.sources` entries must be strings.")
            })?;
            let path = resolve_file(app, rel, &format!("code.{ctx}.sources"))?;
            if !out.sources.contains(&path) {
                out.sources.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(deps) = obj.get("dependencies") {
        let arr = deps.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.dependencies` must be a list of Maven coordinates.")
        })?;
        for item in arr {
            let spec = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.dependencies` entries must be strings.")
            })?;
            let _ = Coord::parse(spec)?;
            if !out.dependencies.iter().any(|d| d == spec) {
                out.dependencies.push(spec.to_owned());
            }
        }
    }
    if let Some(repos) = obj.get("repositories") {
        let arr = repos.as_array().ok_or_else(|| {
            format!("app.json: `code.{ctx}.repositories` must be a list of URLs or directories.")
        })?;
        for item in arr {
            let raw = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.repositories` entries must be strings.")
            })?;
            let repo = normalize_repo(app, raw, &format!("code.{ctx}.repositories"))?;
            if !out.repositories.contains(&repo) {
                out.repositories.push(repo);
            }
        }
    }
    if let Some(libs) = obj.get("libraries") {
        let arr = libs
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.libraries` must be a list."))?;
        for item in arr {
            let rel = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.libraries` entries must be .jar or .aar paths.")
            })?;
            let path = resolve_file(app, rel, &format!("code.{ctx}.libraries"))?;
            if !out.local_jars.contains(&path) {
                out.local_jars.push(path.clone());
            }
            out.watch.push(path);
        }
    }
    if let Some(plugins) = obj.get("plugins") {
        let arr = plugins
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.plugins` must be a list of strings."))?;
        for item in arr {
            let p = item.as_str().ok_or_else(|| {
                format!("app.json: `code.{ctx}.plugins` entries must be strings.")
            })?;
            if p.trim().is_empty() {
                return Err(format!(
                    "app.json: `code.{ctx}.plugins` cannot contain empty entries."
                ));
            }
            if !out.plugins.iter().any(|x| x == p) {
                out.plugins.push(p.to_owned());
            }
        }
    }
    if let Some(coro) = obj.get("coroutines") {
        let b = coro
            .as_bool()
            .ok_or_else(|| format!("app.json: `code.{ctx}.coroutines` must be a boolean."))?;
        out.coroutines = Some(b);
    }
    if let Some(flags) = obj.get("flags") {
        let arr = flags
            .as_array()
            .ok_or_else(|| format!("app.json: `code.{ctx}.flags` must be a list of strings."))?;
        for item in arr {
            let f = item
                .as_str()
                .ok_or_else(|| format!("app.json: `code.{ctx}.flags` entries must be strings."))?;
            if f.is_empty() || f.contains('\0') {
                return Err(format!(
                    "app.json: `code.{ctx}.flags` cannot contain empty or NUL flags."
                ));
            }
            out.flags.push(f.to_owned());
        }
    }
    Ok(())
}

fn resolve_file(app: &Path, rel: &str, field: &str) -> Result<PathBuf, String> {
    let joined = app.join(rel);
    let canon = joined.canonicalize().map_err(|_| {
        format!("app.json: `{field}` names `{rel}`, which does not exist beside app.contract.")
    })?;
    if !canon.is_file() {
        return Err(format!(
            "app.json: `{field}` names `{rel}`, which is not a file."
        ));
    }
    Ok(canon)
}

fn normalize_repo(app: &Path, raw: &str, field: &str) -> Result<String, String> {
    let s = raw.trim().trim_end_matches('/');
    if s.starts_with("https://") || s.starts_with("http://") || s.starts_with("file://") {
        return Ok(s.to_owned());
    }
    let dir = app.join(s);
    let canon = dir.canonicalize().map_err(|_| {
        format!(
            "app.json: `{field}` names `{raw}`, which is neither a URL nor an existing directory."
        )
    })?;
    if !canon.is_dir() {
        return Err(format!(
            "app.json: `{field}` names `{raw}`, which is not a directory."
        ));
    }
    Ok(format!("file://{}", canon.display()))
}

/// Resolves bundled or local Kotlin compiler plugin flags (`-Xplugin=...`, plus optional runtime
/// jars such as `parcelize-runtime.jar`).
pub(crate) fn resolve_kotlin_plugins(
    app: &Path,
    kotlin_home: &Path,
    plugins: &[String],
) -> Result<(Vec<String>, Vec<PathBuf>), String> {
    let lib = kotlin_home.join("lib");
    let mut flags = Vec::new();
    let mut runtime_jars = Vec::new();
    for spec in plugins {
        if spec.starts_with("plugin:") {
            flags.push("-P".to_owned());
            flags.push(spec.clone());
            continue;
        }
        let bundled = match spec.as_str() {
            "serialization" | "kotlinx-serialization" => {
                Some(("kotlinx-serialization-compiler-plugin.jar", None))
            }
            "parcelize" => Some(("parcelize-compiler.jar", Some("parcelize-runtime.jar"))),
            "allopen" => Some(("allopen-compiler-plugin.jar", None)),
            "noarg" => Some(("noarg-compiler-plugin.jar", None)),
            "sam-with-receiver" => Some(("sam-with-receiver-compiler-plugin.jar", None)),
            "atomicfu" => Some(("atomicfu-compiler-plugin.jar", None)),
            "power-assert" => Some(("power-assert-compiler-plugin.jar", None)),
            _ => None,
        };
        if let Some((compiler_jar, rt_jar)) = bundled {
            let jar_path = lib.join(compiler_jar);
            if !jar_path.is_file() {
                return Err(format!(
                    "Kotlin compiler plugin `{spec}` needs {} inside EXACT_KOTLIN_HOME.",
                    jar_path.display()
                ));
            }
            flags.push(format!("-Xplugin={}", jar_path.display()));
            if let Some(rt) = rt_jar {
                let rt_path = lib.join(rt);
                if rt_path.is_file() {
                    runtime_jars.push(rt_path);
                }
            }
        } else {
            let path = resolve_file(app, spec, "code.kotlin.plugins")?;
            flags.push(format!("-Xplugin={}", path.display()));
        }
    }
    Ok((flags, runtime_jars))
}

/// Resolves Maven coordinates (with `kotlin.lock.json`) and local `.jar`/`.aar` libraries.
pub(crate) fn resolve_dependencies(
    app: &Path,
    work: &Path,
    jar_tool: &Path,
    cfg: &KotlinConfig,
    release: bool,
) -> Result<ResolvedKotlinDeps, String> {
    let mut out = ResolvedKotlinDeps::default();
    let extract_root = work.join("kotlin-maven-extracted");
    fs::create_dir_all(&extract_root).map_err(|e| format!("{}: {e}", extract_root.display()))?;

    // 1. Local .jar / .aar files listed under `code.kotlin.libraries`.
    for local in &cfg.local_jars {
        let bytes = fs::read(local).map_err(|e| format!("{}: {e}", local.display()))?;
        let digest = sha256_hex(&bytes);
        let ext = local
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("jar")
            .to_ascii_lowercase();
        ingest_artifact(local, &ext, &digest, &extract_root, jar_tool, &mut out)?;
        out.watch_files.push(local.clone());
    }

    if cfg.dependencies.is_empty() {
        return Ok(out);
    }

    let repos: Vec<String> = if cfg.repositories.is_empty() {
        DEFAULT_REPOS.iter().map(|s| (*s).to_owned()).collect()
    } else {
        cfg.repositories.clone()
    };
    let lock_path = app.join(LOCK_FILE);
    let cache_root = work.join("kotlin-maven-cache");
    fs::create_dir_all(&cache_root).map_err(|e| format!("{}: {e}", cache_root.display()))?;

    let locked = if lock_path.is_file() {
        Some(parse_lockfile(&lock_path)?)
    } else {
        None
    };
    let lock_matches = locked
        .as_ref()
        .is_some_and(|l| l.dependencies == cfg.dependencies && l.repositories == repos);

    let artifacts = if lock_matches {
        let lock = locked.unwrap();
        out.watch_files
            .push(lock_path.canonicalize().unwrap_or(lock_path.clone()));
        let mut fetched = Vec::with_capacity(lock.artifacts.len());
        for entry in lock.artifacts {
            let coord = Coord::parse(&entry.coordinate)?;
            let local_path = cached_artifact_path(&cache_root, &coord, &entry.packaging);
            if !local_path.is_file() {
                fetch_url_to_file(&entry.url, &local_path)?;
            }
            let bytes =
                fs::read(&local_path).map_err(|e| format!("{}: {e}", local_path.display()))?;
            let got = sha256_hex(&bytes);
            if got != entry.sha256 {
                return Err(format!(
                    "kotlin.lock.json: SHA-256 mismatch for {} (expected {}, got {}).",
                    entry.coordinate, entry.sha256, got
                ));
            }
            fetched.push((local_path, entry.packaging, entry.sha256));
        }
        fetched
    } else if release {
        if lock_path.is_file() {
            return Err(format!(
                "kotlin.lock.json does not match code.kotlin.dependencies in app.json; run `exact check android` to update {LOCK_FILE} before a release build."
            ));
        }
        return Err(format!(
            "Release builds with code.kotlin.dependencies require {LOCK_FILE} beside app.kt; run `exact check android` to generate it."
        ));
    } else {
        let resolved = resolve_maven_graph(&cfg.dependencies, &repos, &cache_root)?;
        write_lockfile(&lock_path, &cfg.dependencies, &repos, &resolved)?;
        out.watch_files
            .push(lock_path.canonicalize().unwrap_or(lock_path.clone()));
        resolved
            .into_iter()
            .map(|r| (r.local_path, r.packaging, r.sha256))
            .collect()
    };

    for (path, packaging, digest) in artifacts {
        ingest_artifact(
            &path,
            &packaging,
            &digest,
            &extract_root,
            jar_tool,
            &mut out,
        )?;
    }

    Ok(out)
}

#[derive(Clone, Debug)]
struct LockedArtifact {
    coordinate: String,
    packaging: String,
    url: String,
    sha256: String,
}

struct LockFile {
    dependencies: Vec<String>,
    repositories: Vec<String>,
    artifacts: Vec<LockedArtifact>,
}

fn parse_lockfile(path: &Path) -> Result<LockFile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    let version = val.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version != 1 {
        return Err(format!(
            "{}: unsupported kotlin.lock.json version {version}.",
            path.display()
        ));
    }
    let str_vec = |key: &str| -> Result<Vec<String>, String> {
        let arr = val
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{}: missing `{key}` array.", path.display()))?;
        arr.iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{}: `{key}` entries must be strings.", path.display()))
            })
            .collect()
    };
    let dependencies = str_vec("dependencies")?;
    let repositories = str_vec("repositories")?;
    let art_arr = val
        .get("artifacts")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{}: missing `artifacts` array.", path.display()))?;
    let mut artifacts = Vec::with_capacity(art_arr.len());
    for item in art_arr {
        let get = |k: &str| -> Result<String, String> {
            item.get(k)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("{}: artifact missing `{k}`.", path.display()))
        };
        artifacts.push(LockedArtifact {
            coordinate: get("coordinate")?,
            packaging: get("packaging")?,
            url: get("url")?,
            sha256: get("sha256")?,
        });
    }
    Ok(LockFile {
        dependencies,
        repositories,
        artifacts,
    })
}

fn write_lockfile(
    path: &Path,
    dependencies: &[String],
    repositories: &[String],
    resolved: &[ResolvedArtifact],
) -> Result<(), String> {
    let artifacts: Vec<Value> = resolved
        .iter()
        .map(|r| {
            json!({
                "coordinate": r.coordinate,
                "packaging": r.packaging,
                "repository": r.repository,
                "url": r.url,
                "sha256": r.sha256,
            })
        })
        .collect();
    let doc = json!({
        "version": 1,
        "repositories": repositories,
        "dependencies": dependencies,
        "artifacts": artifacts,
    });
    let text = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("serialize {LOCK_FILE}: {e}"))?
        + "\n";
    crate::write_changed(path, &text)
}

struct ResolvedArtifact {
    coordinate: String,
    packaging: String,
    repository: String,
    url: String,
    sha256: String,
    local_path: PathBuf,
}

fn is_provided_kotlin_stdlib(group: &str, artifact: &str) -> bool {
    group == "org.jetbrains.kotlin"
        && matches!(
            artifact,
            "kotlin-stdlib" | "kotlin-stdlib-common" | "kotlin-stdlib-jdk7" | "kotlin-stdlib-jdk8"
        )
}

fn resolve_maven_graph(
    roots: &[String],
    repos: &[String],
    cache_root: &Path,
) -> Result<Vec<ResolvedArtifact>, String> {
    let mut queue: VecDeque<(Coord, BTreeSet<(String, String)>)> = VecDeque::new();
    for spec in roots {
        queue.push_back((Coord::parse(spec)?, BTreeSet::new()));
    }
    // Selected version per group:artifact[:classifier].
    let mut chosen: BTreeMap<String, (Coord, String, PomModel)> = BTreeMap::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();

    while let Some((coord, exclusions)) = queue.pop_front() {
        if is_provided_kotlin_stdlib(&coord.group, &coord.artifact) {
            continue;
        }
        if is_excluded(&coord.group, &coord.artifact, &exclusions) {
            continue;
        }
        let key = coord.ga();
        if let Some((prev, _, _)) = chosen.get(&key) {
            if cmp_maven_version(&coord.version, &prev.version) <= std::cmp::Ordering::Equal {
                continue;
            }
        }
        let full = coord.canonical();
        if !visited.insert(full) {
            continue;
        }

        let (repo, pom) = fetch_pom_with_parents(&coord, repos, cache_root)?;
        for dep in &pom.dependencies {
            if dep.optional {
                continue;
            }
            if !matches!(dep.scope.as_str(), "" | "compile" | "runtime") {
                continue;
            }
            if is_provided_kotlin_stdlib(&dep.group, &dep.artifact) {
                continue;
            }
            if is_excluded(&dep.group, &dep.artifact, &exclusions) {
                continue;
            }
            let version = if !dep.version.is_empty() {
                dep.version.clone()
            } else if let Some(v) = pom
                .managed_versions
                .get(&(dep.group.clone(), dep.artifact.clone()))
            {
                v.clone()
            } else {
                continue;
            };
            let mut next_excl = exclusions.clone();
            next_excl.extend(dep.exclusions.iter().cloned());
            queue.push_back((
                Coord {
                    group: dep.group.clone(),
                    artifact: dep.artifact.clone(),
                    version,
                    classifier: dep.classifier.clone(),
                    packaging: dep.dep_type.clone(),
                },
                next_excl,
            ));
        }
        chosen.insert(key, (coord, repo, pom));
    }

    let mut result = Vec::new();
    for (_key, (coord, repo, pom)) in chosen {
        let pkg = coord
            .packaging
            .clone()
            .unwrap_or_else(|| pom.packaging.clone());
        let ext = match pkg.as_str() {
            "pom" => continue,
            "aar" => "aar",
            _ => "jar",
        };
        let url = format!("{}/{}/{}", repo, coord.rel_dir(), coord.file_name(ext));
        let local_path = cached_artifact_path(cache_root, &coord, ext);
        if !local_path.is_file() {
            fetch_url_to_file(&url, &local_path)?;
        }
        let bytes = fs::read(&local_path).map_err(|e| format!("{}: {e}", local_path.display()))?;
        let sha256 = sha256_hex(&bytes);
        result.push(ResolvedArtifact {
            coordinate: coord.canonical(),
            packaging: ext.to_owned(),
            repository: repo,
            url,
            sha256,
            local_path,
        });
    }
    Ok(result)
}

fn is_excluded(group: &str, artifact: &str, exclusions: &BTreeSet<(String, String)>) -> bool {
    exclusions
        .iter()
        .any(|(eg, ea)| (eg == "*" || eg == group) && (ea == "*" || ea == artifact))
}

fn cached_artifact_path(cache_root: &Path, coord: &Coord, ext: &str) -> PathBuf {
    cache_root.join(coord.rel_dir()).join(coord.file_name(ext))
}

fn fetch_url_bytes(url: &str) -> Result<Vec<u8>, String> {
    if let Some(rest) = url.strip_prefix("file://") {
        let path = Path::new(rest);
        return fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    }
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", url])
        .output()
        .map_err(|e| format!("fetch {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "fetch {url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

fn fetch_url_to_file(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let bytes = fetch_url_bytes(url)?;
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, dest).map_err(|e| format!("{}: {e}", dest.display()))
}

#[derive(Clone, Debug, Default)]
struct PomDep {
    group: String,
    artifact: String,
    version: String,
    scope: String,
    dep_type: Option<String>,
    classifier: Option<String>,
    optional: bool,
    exclusions: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
struct PomModel {
    packaging: String,
    properties: BTreeMap<String, String>,
    managed_versions: BTreeMap<(String, String), String>,
    dependencies: Vec<PomDep>,
}

fn fetch_pom_with_parents(
    coord: &Coord,
    repos: &[String],
    cache_root: &Path,
) -> Result<(String, PomModel), String> {
    let mut last_err = String::new();
    let mut found_repo = None;
    let pom_path = cached_artifact_path(cache_root, coord, "pom");
    let pom_text = if pom_path.is_file() {
        // Still determine which repo holds this coordinate so the lockfile records its URL.
        for repo in repos {
            let url = format!("{}/{}/{}", repo, coord.rel_dir(), coord.file_name("pom"));
            if url.starts_with("file://") {
                if Path::new(&url["file://".len()..]).is_file() {
                    found_repo = Some(repo.clone());
                    break;
                }
            } else {
                found_repo = Some(repo.clone());
                break;
            }
        }
        fs::read_to_string(&pom_path).map_err(|e| format!("{}: {e}", pom_path.display()))?
    } else {
        let mut loaded = None;
        for repo in repos {
            let url = format!("{}/{}/{}", repo, coord.rel_dir(), coord.file_name("pom"));
            match fetch_url_bytes(&url) {
                Ok(bytes) => {
                    if let Some(parent) = pom_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&pom_path, &bytes);
                    found_repo = Some(repo.clone());
                    loaded = Some(String::from_utf8_lossy(&bytes).into_owned());
                    break;
                }
                Err(e) => last_err = e,
            }
        }
        loaded.ok_or_else(|| {
            format!(
                "Could not resolve Maven dependency `{}` from configured repositories ({last_err}).",
                coord.canonical()
            )
        })?
    };

    let repo = found_repo.unwrap_or_else(|| repos[0].clone());
    let raw = parse_pom_xml(&pom_text, coord);

    let mut props = BTreeMap::new();
    let mut managed = BTreeMap::new();
    if let Some(parent) = &raw.parent {
        if let Ok((_, parent_model)) = fetch_pom_with_parents(parent, repos, cache_root) {
            props.extend(parent_model.properties);
            managed.extend(parent_model.managed_versions);
        }
    }
    props.insert("project.groupId".into(), coord.group.clone());
    props.insert("project.artifactId".into(), coord.artifact.clone());
    props.insert("project.version".into(), coord.version.clone());
    props.insert("pom.version".into(), coord.version.clone());
    props.extend(raw.properties);

    // Import any BOMs in dependencyManagement.
    for bom in &raw.boms {
        let b_coord = Coord {
            group: interpolate(&bom.group, &props),
            artifact: interpolate(&bom.artifact, &props),
            version: interpolate(&bom.version, &props),
            classifier: None,
            packaging: Some("pom".into()),
        };
        if let Ok((_, bom_model)) = fetch_pom_with_parents(&b_coord, repos, cache_root) {
            for (k, v) in bom_model.managed_versions {
                managed.entry(k).or_insert(v);
            }
        }
    }
    for (k, v) in raw.managed {
        managed.insert(
            (interpolate(&k.0, &props), interpolate(&k.1, &props)),
            interpolate(&v, &props),
        );
    }

    let mut deps = Vec::with_capacity(raw.dependencies.len());
    for mut d in raw.dependencies {
        d.group = interpolate(&d.group, &props);
        d.artifact = interpolate(&d.artifact, &props);
        d.version = interpolate(&d.version, &props);
        d.scope = interpolate(&d.scope, &props);
        d.dep_type = d.dep_type.map(|t| interpolate(&t, &props));
        d.classifier = d.classifier.map(|c| interpolate(&c, &props));
        deps.push(d);
    }

    let packaging = if raw.packaging.is_empty() {
        "jar".to_owned()
    } else {
        interpolate(&raw.packaging, &props)
    };
    Ok((
        repo,
        PomModel {
            packaging,
            properties: props,
            managed_versions: managed,
            dependencies: deps,
        },
    ))
}

#[derive(Default)]
struct RawPom {
    parent: Option<Coord>,
    packaging: String,
    properties: BTreeMap<String, String>,
    managed: BTreeMap<(String, String), String>,
    boms: Vec<PomDep>,
    dependencies: Vec<PomDep>,
}

fn parse_pom_xml(xml: &str, coord: &Coord) -> RawPom {
    let clean = strip_xml_comments(xml);
    let mut raw = RawPom::default();

    if let Some(body) = find_tag_body(&clean, "parent") {
        let g = find_tag_body(body, "groupId").unwrap_or("").trim();
        let a = find_tag_body(body, "artifactId").unwrap_or("").trim();
        let v = find_tag_body(body, "version").unwrap_or("").trim();
        if !g.is_empty() && !a.is_empty() && !v.is_empty() {
            raw.parent = Some(Coord {
                group: g.to_owned(),
                artifact: a.to_owned(),
                version: v.to_owned(),
                classifier: None,
                packaging: Some("pom".into()),
            });
        }
    }

    // Extract top-level packaging (outside <parent> and <dependencies>).
    let top_no_deps = remove_section(
        &remove_section(&clean, "dependencyManagement"),
        "dependencies",
    );
    let top_no_parent = remove_section(&top_no_deps, "parent");
    if let Some(pkg) = find_tag_body(&top_no_parent, "packaging") {
        raw.packaging = pkg.trim().to_owned();
    }

    if let Some(props_body) = find_tag_body(&clean, "properties") {
        for (k, v) in parse_flat_elements(props_body) {
            raw.properties.insert(k, v);
        }
    }

    if let Some(dm) = find_tag_body(&clean, "dependencyManagement") {
        if let Some(deps_body) = find_tag_body(dm, "dependencies") {
            for dep in parse_dependency_list(deps_body, coord) {
                if dep.scope == "import" && dep.dep_type.as_deref() == Some("pom") {
                    raw.boms.push(dep);
                } else if !dep.version.is_empty() {
                    raw.managed.insert((dep.group, dep.artifact), dep.version);
                }
            }
        }
    }

    let without_dm = remove_section(&clean, "dependencyManagement");
    if let Some(deps_body) = find_tag_body(&without_dm, "dependencies") {
        raw.dependencies = parse_dependency_list(deps_body, coord);
    }
    raw
}

fn parse_dependency_list(body: &str, self_coord: &Coord) -> Vec<PomDep> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some((dep_body, after)) = next_tag_body(rest, "dependency") {
        rest = after;
        let without_excl = remove_section(dep_body, "exclusions");
        let group = find_tag_body(&without_excl, "groupId")
            .unwrap_or(&self_coord.group)
            .trim()
            .to_owned();
        let artifact = find_tag_body(&without_excl, "artifactId")
            .unwrap_or("")
            .trim()
            .to_owned();
        if group.is_empty() || artifact.is_empty() {
            continue;
        }
        let version = find_tag_body(&without_excl, "version")
            .unwrap_or("")
            .trim()
            .to_owned();
        let scope = find_tag_body(&without_excl, "scope")
            .unwrap_or("")
            .trim()
            .to_owned();
        let dep_type = find_tag_body(&without_excl, "type")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let classifier = find_tag_body(&without_excl, "classifier")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let optional = find_tag_body(&without_excl, "optional")
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"));
        let mut exclusions = Vec::new();
        if let Some(ex_body) = find_tag_body(dep_body, "exclusions") {
            let mut erest = ex_body;
            while let Some((one, eafter)) = next_tag_body(erest, "exclusion") {
                erest = eafter;
                let eg = find_tag_body(one, "groupId").unwrap_or("").trim();
                let ea = find_tag_body(one, "artifactId").unwrap_or("").trim();
                if !eg.is_empty() && !ea.is_empty() {
                    exclusions.push((eg.to_owned(), ea.to_owned()));
                }
            }
        }
        out.push(PomDep {
            group,
            artifact,
            version,
            scope,
            dep_type,
            classifier,
            optional,
            exclusions,
        });
    }
    out
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 4..].find("-->") {
            rest = &rest[start + 4 + end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn find_tag_body<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    next_tag_body(xml, tag).map(|(body, _)| body)
}

fn next_tag_body<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut pos = 0usize;
    while let Some(rel) = xml[pos..].find(&open) {
        let idx = pos + rel;
        let after_name = idx + open.len();
        let next_ch = xml.as_bytes().get(after_name).copied();
        if !matches!(next_ch, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
            pos = after_name;
            continue;
        }
        let gt = xml[after_name..].find('>')? + after_name;
        if xml.as_bytes().get(gt.saturating_sub(1)) == Some(&b'/') {
            return Some(("", &xml[gt + 1..]));
        }
        let body_start = gt + 1;
        let mut depth = 1usize;
        let mut scan = body_start;
        while depth > 0 {
            let next_open = xml[scan..].find(&open).map(|i| scan + i);
            let next_close = xml[scan..].find(&close).map(|i| scan + i)?;
            if let Some(no) = next_open {
                if no < next_close {
                    let an = no + open.len();
                    if matches!(
                        xml.as_bytes().get(an),
                        Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')
                    ) {
                        if let Some(ogt) = xml[an..].find('>') {
                            if xml.as_bytes().get(an + ogt - 1) != Some(&b'/') {
                                depth += 1;
                            }
                            scan = an + ogt + 1;
                            continue;
                        }
                    }
                    scan = an;
                    continue;
                }
            }
            depth -= 1;
            if depth == 0 {
                return Some((
                    &xml[body_start..next_close],
                    &xml[next_close + close.len()..],
                ));
            }
            scan = next_close + close.len();
        }
    }
    None
}

fn remove_section(xml: &str, tag: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let open = format!("<{tag}");
    let mut rest = xml;
    while let Some(idx) = rest.find(&open) {
        let after_name = idx + open.len();
        if !matches!(
            rest.as_bytes().get(after_name),
            Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')
        ) {
            out.push_str(&rest[..after_name]);
            rest = &rest[after_name..];
            continue;
        }
        out.push_str(&rest[..idx]);
        if let Some((_, after)) = next_tag_body(&rest[idx..], tag) {
            rest = after;
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn parse_flat_elements(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('!') {
            if let Some(gt) = rest.find('>') {
                rest = &rest[gt + 1..];
            } else {
                break;
            }
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let head = &rest[..gt];
        if head.ends_with('/') {
            rest = &rest[gt + 1..];
            continue;
        }
        let tag = head.split_whitespace().next().unwrap_or("");
        rest = &rest[gt + 1..];
        let close = format!("</{tag}>");
        if let Some(end) = rest.find(&close) {
            out.push((tag.to_owned(), rest[..end].trim().to_owned()));
            rest = &rest[end + close.len()..];
        }
    }
    out
}

fn interpolate(input: &str, props: &BTreeMap<String, String>) -> String {
    let mut cur = input.to_owned();
    for _ in 0..4 {
        if !cur.contains("${") {
            break;
        }
        let mut next = String::with_capacity(cur.len());
        let mut rest = cur.as_str();
        let mut changed = false;
        while let Some(s) = rest.find("${") {
            next.push_str(&rest[..s]);
            if let Some(e) = rest[s + 2..].find('}') {
                let key = &rest[s + 2..s + 2 + e];
                if let Some(val) = props.get(key) {
                    next.push_str(val);
                    changed = true;
                } else {
                    next.push_str(&rest[s..s + 2 + e + 1]);
                }
                rest = &rest[s + 2 + e + 1..];
            } else {
                next.push_str(&rest[s..]);
                rest = "";
                break;
            }
        }
        next.push_str(rest);
        cur = next;
        if !changed {
            break;
        }
    }
    cur
}

fn cmp_maven_version(a: &str, b: &str) -> std::cmp::Ordering {
    let pa: Vec<&str> = a.split(['.', '-', '_']).collect();
    let pb: Vec<&str> = b.split(['.', '-', '_']).collect();
    for (x, y) in pa.iter().zip(pb.iter()) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) => nx.cmp(&ny),
            _ => x.cmp(y),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    pa.len().cmp(&pb.len())
}

/// Unpacks an `.aar` (extracting `classes.jar`, `libs/*.jar`, `proguard.txt`, `jni/<abi>/*.so`)
/// or scans a `.jar` for `META-INF/proguard/*.pro` into `extract_root/<sha256>/`.
pub(crate) fn ingest_artifact(
    artifact: &Path,
    packaging: &str,
    digest: &str,
    extract_root: &Path,
    jar_tool: &Path,
    out: &mut ResolvedKotlinDeps,
) -> Result<(), String> {
    let unpacked = extract_root.join(digest);
    let stamp = unpacked.join(".extracted");
    if !stamp.is_file() {
        let _ = fs::remove_dir_all(&unpacked);
        fs::create_dir_all(&unpacked).map_err(|e| format!("{}: {e}", unpacked.display()))?;
        let canon = artifact
            .canonicalize()
            .unwrap_or_else(|_| artifact.to_path_buf());
        let mut cmd = Command::new(jar_tool);
        cmd.current_dir(&unpacked).arg("xf").arg(&canon);
        crate::run(cmd, &format!("unpack {}", artifact.display()))?;
        fs::write(&stamp, b"ok").map_err(|e| format!("{}: {e}", stamp.display()))?;
    }

    if packaging == "aar" {
        let classes_jar = unpacked.join("classes.jar");
        if classes_jar.is_file() {
            out.classpath_jars.push(classes_jar);
        }
        let libs_dir = unpacked.join("libs");
        if libs_dir.is_dir() {
            for jar in crate::collect_ext(&libs_dir, "jar")? {
                out.classpath_jars.push(jar);
            }
        }
        let pg = unpacked.join("proguard.txt");
        if pg.is_file() && fs::metadata(&pg).map_or(0, |m| m.len()) > 0 {
            out.proguard_files.push(pg);
        }
        let jni_dir = unpacked.join("jni");
        if jni_dir.is_dir() {
            for abi_entry in fs::read_dir(&jni_dir).into_iter().flatten().flatten() {
                let abi_path = abi_entry.path();
                if !abi_path.is_dir() {
                    continue;
                }
                let Some(abi) = abi_path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                for so in crate::collect_ext(&abi_path, "so")? {
                    out.jni_libs.entry(abi.to_owned()).or_default().push(so);
                }
            }
        }
    } else {
        out.classpath_jars.push(artifact.to_path_buf());
        let meta_pg = unpacked.join("META-INF/proguard");
        if meta_pg.is_dir() {
            for pro in crate::collect_ext(&meta_pg, "pro")? {
                out.proguard_files.push(pro);
            }
        }
    }
    Ok(())
}

/// FIPS 180-4 SHA-256 hex digest (zero external dependencies).
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(hex, "{word:08x}");
    }
    hex
}
