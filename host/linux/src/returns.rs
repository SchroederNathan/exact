//! What the windows of an app come back with when it opens again (LLP 1231.000 D4, LLP 1271.005
//! D17): the record that the engine exports for each, with its page and its `restore` states.
//!
//! Each open window has one file, replaced whole. The files that a launch finds name the windows
//! that were open when the app ended.
use exact_plan::{Plan, WINDOW_STATE_LIMIT};
use std::{
    fs::{self, File, TryLockError},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The records of one app. One process holds them at a time.
pub struct Returns {
    dir: PathBuf,
    lock: File,
}

/// The record of one window.
pub struct Record {
    path: PathBuf,
    /// Whether the window opened without the pages below its own. The engine takes a page back only
    /// in a window of the same kind, so the file starts with a byte that says it.
    rooted: bool,
    /// What the last launch left, until the window has taken it.
    found: Option<Vec<u8>>,
    /// The last export, and the revision of the page that it was made at.
    saved: Option<(u64, Option<Vec<u8>>)>,
    _returns: Arc<Returns>,
}

// A process that the app starts can hold a copy of the descriptor until it runs its program.
impl Drop for Returns {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl Returns {
    /// The records in the app's own folder. An app without a `restore` state has none, and a second
    /// copy of a running app opens as if there were none.
    pub fn open(
        plan: &Plan,
        folder: impl FnOnce() -> Result<PathBuf, String>,
    ) -> Option<Arc<Self>> {
        if !plan.has_restoration_state() {
            return None;
        }
        let opened = folder().and_then(|folder| Self::lock(folder.join("windows")));
        opened
            .inspect_err(|e| eprintln!("This app cannot save its windows: {e}"))
            .ok()?
            .map(Arc::new)
    }

    fn lock(dir: PathBuf) -> Result<Option<Self>, String> {
        let state = |e: io::Error| format!("{}: {e}", dir.display());
        let mut folder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.recursive(true).create(&dir).map_err(state)?;
        let mut options = File::options();
        let options = options.create(true).truncate(false).write(true);
        let lock = options.open(dir.join("lock")).map_err(state)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self { dir, lock })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(state(e)),
        }
    }

    fn path(&self, place: usize) -> PathBuf {
        self.dir.join(place.to_string())
    }

    /// The places of the windows that were open when the app ended, the lowest first.
    pub fn places(&self) -> Vec<usize> {
        let files = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let name = |file: fs::DirEntry| file.file_name().to_str()?.parse().ok();
        let mut places: Vec<_> = files.filter_map(name).collect();
        places.sort_unstable();
        places
    }

    /// The record of the window at `place`. A window that `returns` takes what the last launch left,
    /// and is `rooted` if it was then.
    pub fn record(self: &Arc<Self>, place: usize, returns: bool, rooted: bool) -> Record {
        let path = self.path(place);
        let found = returns.then(|| read(&path)).flatten();
        let found = found.and_then(|mut bytes| match bytes.first()? {
            kind @ (b'0' | b'1') => Some((*kind == b'1', bytes.split_off(1))),
            _ => None,
        });
        Record {
            path,
            rooted: found.as_ref().map_or(rooted, |(rooted, _)| *rooted),
            found: found.map(|(_, record)| record),
            saved: None,
            _returns: self.clone(),
        }
    }

    /// The record of an app that opens one window. An earlier version may have left more.
    pub fn only(self: &Arc<Self>, returns: bool) -> Record {
        for place in self.places().into_iter().filter(|place| *place != 0) {
            self.forget(place);
        }
        self.record(0, returns, false)
    }

    /// The window at `place` has closed while the app goes on, so it does not come back.
    pub fn forget(&self, place: usize) {
        remove(&self.path(place));
    }
}

/// Say why a window opens without its record.
pub(crate) fn refused(why: &str) {
    eprintln!("A window opens without what it had saved: {why}");
}

/// A file that no engine wrote can be of any length. The address adds to the limit of the states.
fn read(path: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let limit = 64 * WINDOW_STATE_LIMIT as u64;
    let read = File::open(path).and_then(|file| file.take(limit).read_to_end(&mut bytes));
    match read {
        Ok(_) => Some(bytes),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => {
            eprintln!("Could not read a saved window: {e}");
            None
        }
    }
}

fn remove(path: &Path) {
    if let Err(e) = fs::remove_file(path) {
        if e.kind() != ErrorKind::NotFound {
            eprintln!("Could not remove a saved window: {e}");
        }
    }
}

fn replace(path: &Path, rooted: bool, record: &[u8]) -> io::Result<()> {
    let next = path.with_extension("new");
    let kind: &[u8] = if rooted { b"1" } else { b"0" };
    fs::write(&next, [kind, record].concat())?;
    fs::rename(next, path)
}

impl Record {
    /// Whether the window opens without the pages that its address would have below it.
    pub fn rooted(&self) -> bool {
        self.rooted
    }

    /// What the window opens with, once. An address that the launch or another window asks for goes
    /// before it, and then the caller drops it.
    pub fn take(&mut self) -> Option<Vec<u8>> {
        self.found.take()
    }

    /// Save what the engine exports for its page at `revision`, if the page has changed since.
    pub fn follow(&mut self, revision: u64, export: impl FnOnce() -> Option<Vec<u8>>) {
        if self.saved.as_ref().is_none_or(|(at, _)| *at != revision) {
            self.save(revision, export());
        }
    }

    /// Save `record`, or remove the file where the engine has none: after a sign-out in another
    /// window, or when the states take more than they may.
    pub fn save(&mut self, revision: u64, record: Option<Vec<u8>>) {
        if self.saved.as_ref().is_none_or(|(_, old)| *old != record) {
            let kept = record.as_ref().is_some_and(|bytes| {
                replace(&self.path, self.rooted, bytes)
                    .inspect_err(|e| eprintln!("Could not save a window: {e}"))
                    .is_ok()
            });
            // An older record could bring back what a sign-out has ended.
            if !kept {
                remove(&self.path);
            }
        }
        self.saved = Some((revision, record));
    }
}

#[cfg(test)]
#[path = "returns_tests.rs"]
mod tests;
