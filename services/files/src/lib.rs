//! Engine-free app folders, bundled assets, picked-file leases, OPFS-compatible private files,
//! and native OS file/folder watchers for compiled app code (LLP 1279 step 5).
//!
//! Native code already has `std::fs` (and Swift `FileManager` / Kotlin `java.io.File`), so this
//! crate does not duplicate standard file I/O. It gives native code what it cannot find itself:
//! app directories, bundled assets, security-scoped/SAF picked items kept across launches, and
//! filesystem change events. All state hangs off a per-session instance (P12).

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The app's own directories on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppFolders {
    /// Kept app data (Application Support / `filesDir` / XDG data / test temp `data`).
    pub data: PathBuf,
    /// OS-evictable caches (`Caches` / `cacheDir` / XDG cache / test temp `caches`).
    pub caches: PathBuf,
    /// Temporary scratch (`NSTemporaryDirectory` / `cacheDir/tmp` / test temp `temp`).
    pub temp: PathBuf,
    /// Shared folder with widgets/extensions (Apple App Group / Android `filesDir` / test `shared`).
    pub shared: Option<PathBuf>,
    /// Bundled read-only assets directory when exposed directly on the host filesystem.
    pub assets: Option<PathBuf>,
}

/// Request to open the platform file/folder picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickRequest {
    pub is_dir: bool,
    pub multiple: bool,
    pub writable: bool,
    pub persist: bool,
    pub types: Vec<String>,
}

/// One picked file or folder returned by the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedItem {
    /// Live host lease id (`0` when not actively open; non-zero while security-scoped/fd is held).
    pub lease_id: u64,
    /// Opaque persistent bookmark (Apple security-scoped bookmark base64, Android SAF URI, or test token).
    pub bookmark: String,
    pub name: String,
    pub is_dir: bool,
    /// Directly openable filesystem path (Apple, desktop, `exact test`).
    pub path: Option<PathBuf>,
    /// Detached open file descriptor (Android SAF `ContentResolver.openFileDescriptor().detachFd()`).
    /// When `Some(fd)`, ownership of a valid OS file descriptor transfers to the caller so
    /// session teardown and cancelled requests can close it safely.
    pub fd: Option<i32>,
}

/// Kind of filesystem change event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FileChangeKind {
    Created = 1,
    Modified = 2,
    Removed = 3,
    Renamed = 4,
    Rescan = 5,
}

/// One filesystem change delivered to a library watching a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub watch_id: u64,
    pub kind: FileChangeKind,
    pub path: PathBuf,
}

/// Typed file-service error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileError {
    pub code: &'static str,
    pub message: String,
}

impl FileError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for FileError {}

/// Platform-specific reader for bundled app assets (e.g. Android `AssetManager` or filesystem).
pub trait AssetBackend: Send + Sync {
    fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError>;
}

/// Default asset backend reading safely beneath an `assets` directory (rejecting traversal).
pub struct DirAssetBackend {
    root: Option<PathBuf>,
}

impl DirAssetBackend {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root }
    }
}

impl AssetBackend for DirAssetBackend {
    fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError> {
        let root = self.root.as_ref().ok_or_else(|| {
            FileError::new("E_UNAVAILABLE", "this app has no bundled assets directory")
        })?;
        let target = safe_join(root, rel_path)?;
        fs::read(&target).map_err(|e| {
            let code = if e.kind() == std::io::ErrorKind::NotFound {
                "E_NOT_FOUND"
            } else {
                "E_IO"
            };
            FileError::new(code, format!("read asset `{rel_path}`: {e}"))
        })
    }
}

/// Platform-specific picker and persistent security-scoped / SAF bookmark backend.
pub trait PickedBackend: Send + Sync {
    fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError>;
    fn pick_for(
        &self,
        _opening: u64,
        _request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        self.pick(request)
    }
    fn cancel_pick(&self, _opening: u64, _request_id: u64) {}
    fn cancel_opening(&self, _opening: u64) {}
    fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError>;
    fn release_picked(&self, lease_id: u64);
}

/// Fallback picker backend when a host has not attached a UI document picker.
pub struct UnsupportedPicker {
    reason: String,
}

impl UnsupportedPicker {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl PickedBackend for UnsupportedPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Err(FileError::new("E_UNSUPPORTED", self.reason.clone()))
    }
    fn open_picked(&self, _: &str, _: bool) -> Result<PickedItem, FileError> {
        Err(FileError::new("E_UNSUPPORTED", self.reason.clone()))
    }
    fn release_picked(&self, _: u64) {}
}

/// Joins a relative path under `root`, refusing absolute paths, `..`, NULs, and backslashes.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf, FileError> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        return Err(FileError::new(
            "E_INVALID",
            format!("invalid relative path `{rel}`"),
        ));
    }
    let path = Path::new(rel);
    let mut out = root.to_path_buf();
    let mut depth = 0usize;
    for comp in path.components() {
        match comp {
            Component::Normal(part) => {
                out.push(part);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(FileError::new(
                    "E_INVALID",
                    format!("path `{rel}` escapes its root"),
                ));
            }
        }
    }
    if depth == 0 {
        return Err(FileError::new("E_INVALID", "path must name an entry"));
    }
    Ok(out)
}

#[cfg(feature = "watch")]
struct ActiveWatch {
    _watcher: notify::RecommendedWatcher,
}

#[cfg(not(feature = "watch"))]
struct ActiveWatch;

/// Per-session file service (P12: owns all watchers and releases them on drop).
pub struct HostFileService {
    folders: AppFolders,
    assets: Arc<dyn AssetBackend>,
    picker: Arc<dyn PickedBackend>,
    on_change: Arc<dyn Fn(FileChange) + Send + Sync>,
    watches: Mutex<BTreeMap<u64, ActiveWatch>>,
    next_watch: Mutex<u64>,
    next_tmp: std::sync::atomic::AtomicU64,
}

impl HostFileService {
    pub fn new(
        folders: AppFolders,
        assets: Arc<dyn AssetBackend>,
        picker: Arc<dyn PickedBackend>,
        on_change: impl Fn(FileChange) + Send + Sync + 'static,
    ) -> Self {
        Self {
            folders,
            assets,
            picker,
            on_change: Arc::new(on_change),
            watches: Mutex::default(),
            next_watch: Mutex::new(0),
            next_tmp: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// Returns the app's own folders, creating `data`, `caches`, `temp`, and `shared` if absent.
    pub fn dirs(&self) -> Result<AppFolders, FileError> {
        for dir in [&self.folders.data, &self.folders.caches, &self.folders.temp] {
            fs::create_dir_all(dir)
                .map_err(|e| FileError::new("E_IO", format!("create {}: {e}", dir.display())))?;
        }
        if let Some(shared) = &self.folders.shared {
            fs::create_dir_all(shared)
                .map_err(|e| FileError::new("E_IO", format!("create {}: {e}", shared.display())))?;
        }
        Ok(self.folders.clone())
    }

    pub fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, FileError> {
        self.assets.read_asset(rel_path)
    }

    pub fn pick(&self, request: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        self.picker.pick(request)
    }

    pub fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        request: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        self.picker.pick_for(opening, request_id, request)
    }

    pub fn cancel_pick(&self, opening: u64, request_id: u64) {
        self.picker.cancel_pick(opening, request_id);
    }

    pub fn cancel_opening(&self, opening: u64) {
        self.picker.cancel_opening(opening);
    }

    pub fn open_picked(&self, bookmark: &str, writable: bool) -> Result<PickedItem, FileError> {
        self.picker.open_picked(bookmark, writable)
    }

    pub fn release_picked(&self, lease_id: u64) {
        self.picker.release_picked(lease_id);
    }

    /// Starts watching `path` via the OS's native watcher (`FSEvents`/`kqueue`/`inotify`/Win32).
    pub fn watch(&self, path: &Path, recursive: bool) -> Result<u64, FileError> {
        #[cfg(feature = "watch")]
        {
            use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
            let watch_id = {
                let mut next = self.next_watch.lock().unwrap_or_else(|e| e.into_inner());
                *next += 1;
                *next
            };
            let sink = self.on_change.clone();
            let fallback_path = path.to_path_buf();
            let mut watcher = RecommendedWatcher::new(
                move |res: notify::Result<notify::Event>| match res {
                    Ok(ev) => {
                        let kind = match ev.kind {
                            EventKind::Create(_) => FileChangeKind::Created,
                            EventKind::Modify(notify::event::ModifyKind::Name(_)) => {
                                FileChangeKind::Renamed
                            }
                            EventKind::Modify(_) => FileChangeKind::Modified,
                            EventKind::Remove(_) => FileChangeKind::Removed,
                            EventKind::Other | EventKind::Any => FileChangeKind::Rescan,
                            EventKind::Access(_) => return,
                        };
                        if ev.paths.is_empty() {
                            sink(FileChange {
                                watch_id,
                                kind,
                                path: fallback_path.clone(),
                            });
                        } else {
                            for p in ev.paths {
                                sink(FileChange {
                                    watch_id,
                                    kind,
                                    path: p,
                                });
                            }
                        }
                    }
                    Err(_) => sink(FileChange {
                        watch_id,
                        kind: FileChangeKind::Rescan,
                        path: fallback_path.clone(),
                    }),
                },
                Config::default(),
            )
            .map_err(|e| FileError::new("E_IO", format!("start watcher: {e}")))?;

            let mode = if recursive {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            watcher
                .watch(path, mode)
                .map_err(|e| FileError::new("E_IO", format!("watch {}: {e}", path.display())))?;
            self.watches
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(watch_id, ActiveWatch { _watcher: watcher });
            Ok(watch_id)
        }
        #[cfg(not(feature = "watch"))]
        {
            let _ = (path, recursive);
            Err(FileError::new(
                "E_UNSUPPORTED",
                "file watching is not linked in this build",
            ))
        }
    }

    pub fn unwatch(&self, watch_id: u64) {
        self.watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&watch_id);
    }

    pub fn unwatch_all(&self) {
        self.watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn private_root(&self) -> Result<PathBuf, FileError> {
        let root = self.folders.data.join("private");
        fs::create_dir_all(&root)
            .map_err(|e| FileError::new("E_IO", format!("create private store: {e}")))?;
        Ok(root)
    }

    /// Reads an app-private file (mirrors web OPFS `exact_app::files::private::read`).
    pub fn private_read(&self, rel_path: &str) -> Result<Option<Vec<u8>>, FileError> {
        let root = self.private_root()?;
        let path = safe_join(&root, rel_path)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(FileError::new("E_IO", format!("read `{rel_path}`: {e}"))),
        }
    }

    /// Writes an app-private file atomically (mirrors web OPFS `exact_app::files::private::write`).
    pub fn private_write(&self, rel_path: &str, data: &[u8]) -> Result<(), FileError> {
        let root = self.private_root()?;
        let path = safe_join(&root, rel_path)?;
        let parent = path.parent().unwrap_or(&root);
        fs::create_dir_all(parent)
            .map_err(|e| FileError::new("E_IO", format!("mkdir for `{rel_path}`: {e}")))?;
        let seq = self
            .next_tmp
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = parent.join(format!(".exact-tmp-{}-{seq}", std::process::id()));
        if let Err(e) = fs::write(&tmp, data) {
            let _ = fs::remove_file(&tmp);
            return Err(FileError::new("E_IO", format!("write `{rel_path}`: {e}")));
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(FileError::new("E_IO", format!("rename `{rel_path}`: {e}")));
        }
        Ok(())
    }

    /// Removes an app-private file (mirrors web OPFS `exact_app::files::private::remove`).
    pub fn private_remove(&self, rel_path: &str) -> Result<(), FileError> {
        let root = self.private_root()?;
        let path = safe_join(&root, rel_path)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(FileError::new("E_IO", format!("remove `{rel_path}`: {e}"))),
        }
    }

    /// Lists entry names in an app-private folder (`""` for root; mirrors web OPFS `list`).
    pub fn private_list(&self, rel_dir: &str) -> Result<Vec<String>, FileError> {
        let root = self.private_root()?;
        let dir = if rel_dir.is_empty() {
            root
        } else {
            safe_join(&root, rel_dir)?
        };
        let mut names = Vec::new();
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(FileError::new("E_IO", format!("list `{rel_dir}`: {e}"))),
        };
        for entry in entries {
            let entry = entry.map_err(|e| FileError::new("E_IO", e.to_string()))?;
            if let Some(name) = entry.file_name().to_str() {
                if !name.starts_with(".exact-tmp-") {
                    names.push(name.to_owned());
                }
            }
        }
        names.sort();
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn folders_assets_private_files_and_native_watcher_work_end_to_end() {
        let tmp = tempfile::tempdir().unwrap();
        let assets = tmp.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("hello.txt"), b"bundled").unwrap();

        let folders = AppFolders {
            data: tmp.path().join("data"),
            caches: tmp.path().join("caches"),
            temp: tmp.path().join("temp"),
            shared: Some(tmp.path().join("shared")),
            assets: Some(assets.clone()),
        };
        let (tx, rx) = mpsc::channel();
        let svc = HostFileService::new(
            folders,
            Arc::new(DirAssetBackend::new(Some(assets))),
            Arc::new(UnsupportedPicker::new("no picker in unit test")),
            move |change| {
                let _ = tx.send(change);
            },
        );

        let dirs = svc.dirs().unwrap();
        assert!(dirs.data.is_dir());
        assert!(dirs.caches.is_dir());
        assert!(dirs.temp.is_dir());
        assert!(dirs.shared.as_ref().unwrap().is_dir());

        // Bundled asset + traversal refusal
        assert_eq!(svc.read_asset("hello.txt").unwrap(), b"bundled");
        assert_eq!(
            svc.read_asset("../escape.txt").unwrap_err().code,
            "E_INVALID"
        );

        // Private store (OPFS-compatible)
        svc.private_write("notes/a.txt", b"one").unwrap();
        assert_eq!(
            svc.private_read("notes/a.txt").unwrap().as_deref(),
            Some(&b"one"[..])
        );
        assert_eq!(svc.private_list("notes").unwrap(), vec!["a.txt"]);
        svc.private_remove("notes/a.txt").unwrap();
        assert_eq!(svc.private_read("notes/a.txt").unwrap(), None);

        // Native OS watcher receives real filesystem event
        let watch_id = svc.watch(&dirs.data, false).unwrap();
        let watched_file = dirs.data.join("watched.txt");
        fs::write(&watched_file, b"changed").unwrap();
        let ev = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("OS file watch event");
        assert_eq!(ev.watch_id, watch_id);
        svc.unwatch(watch_id);
    }

    #[test]
    fn seeded_path_traversal_and_absolute_paths_are_refused() {
        let root = Path::new("/tmp/exact-seeded-root");
        assert!(safe_join(root, "../outside").is_err());
        assert!(safe_join(root, "/etc/passwd").is_err());
        assert!(safe_join(root, "nested/../../escape").is_err());
        assert_eq!(
            safe_join(root, "notes/item.txt").unwrap(),
            root.join("notes/item.txt")
        );
    }

    #[test]
    fn private_write_is_atomic_under_concurrent_readers_and_writers() {
        let tmp = tempfile::tempdir().unwrap();
        let folders = AppFolders {
            data: tmp.path().join("data"),
            caches: tmp.path().join("caches"),
            temp: tmp.path().join("temp"),
            shared: None,
            assets: None,
        };
        let svc = Arc::new(HostFileService::new(
            folders,
            Arc::new(DirAssetBackend::new(None)),
            Arc::new(UnsupportedPicker::new("none")),
            |_| {},
        ));
        let size = 65_536usize;
        svc.private_write("shared.bin", &vec![b'A'; size]).unwrap();

        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut threads = Vec::new();
        for fill in [b'A', b'B', b'C', b'D'] {
            let svc = svc.clone();
            let payload = vec![fill; size];
            threads.push(std::thread::spawn(move || {
                for _ in 0..40 {
                    svc.private_write("shared.bin", &payload).unwrap();
                }
            }));
        }
        let mut readers = Vec::new();
        for _ in 0..2 {
            let svc = svc.clone();
            let done = done.clone();
            readers.push(std::thread::spawn(move || {
                let mut reads = 0usize;
                while !done.load(std::sync::atomic::Ordering::Relaxed) || reads < 10 {
                    if let Some(bytes) = svc.private_read("shared.bin").unwrap() {
                        reads += 1;
                        assert_eq!(
                            bytes.len(),
                            size,
                            "non-atomic write exposed truncated private file ({} bytes)",
                            bytes.len()
                        );
                        let first = bytes[0];
                        assert!(
                            bytes.iter().all(|&b| b == first),
                            "non-atomic write exposed torn private file bytes"
                        );
                    }
                }
            }));
        }
        for t in threads {
            t.join().unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        for r in readers {
            r.join().unwrap();
        }
        let listed = svc.private_list("").unwrap();
        assert_eq!(listed, vec!["shared.bin"]);
    }
}
