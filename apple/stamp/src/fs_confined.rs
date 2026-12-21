//! Safe, confined filesystem helpers (`#![forbid(unsafe_code)]`, `O_NOFOLLOW` on Unix).

use crate::StampError;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

fn io_err(op: &str, path: &Path, err: impl Display) -> StampError {
    StampError::new("stamp.io", format!("{op} `{}`: {err}", path.display()))
}

/// Checks every path prefix under `root` up to `rel` is free of symlinks.
pub fn join_confined(root: &Path, rel: impl AsRef<Path>) -> Result<PathBuf, StampError> {
    let rel = rel.as_ref();
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                cur.push(part);
                if cur.is_symlink() {
                    return Err(StampError::new(
                        "stamp.symlink-refused",
                        format!("symlink refused at `{}`", cur.display()),
                    ));
                }
            }
            Component::CurDir => {}
            _ => {
                return Err(StampError::new(
                    "stamp.path-escape",
                    format!("unsafe relative component in `{}`", rel.display()),
                ));
            }
        }
    }
    if cur == root {
        return Err(StampError::new(
            "stamp.invalid-path",
            format!("path `{}` names no file", rel.display()),
        ));
    }
    Ok(cur)
}

fn metadata(path: &Path) -> Result<fs::Metadata, StampError> {
    let meta = fs::symlink_metadata(path).map_err(|e| io_err("stat", path, e))?;
    if meta.file_type().is_symlink() {
        return Err(StampError::new(
            "stamp.symlink-refused",
            format!("symlink refused at `{}`", path.display()),
        ));
    }
    Ok(meta)
}

/// Reads a regular file without following symlinks (`O_NOFOLLOW` on Unix).
pub fn read_no_follow(path: &Path) -> Result<Vec<u8>, StampError> {
    let meta = metadata(path)?;
    if !meta.is_file() {
        return Err(StampError::new(
            "stamp.not-file",
            format!("expected regular file at `{}`", path.display()),
        ));
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(path).map_err(|e| io_err("open", path, e))?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.read_to_end(&mut bytes)
        .map_err(|e| io_err("read", path, e))?;
    Ok(bytes)
}

/// Writes a regular file with deterministic mode (`0o755` if executable, else `0o644`).
pub fn write_file_mode(path: &Path, bytes: &[u8], executable: bool) -> Result<(), StampError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err("mkdir", parent, e))?;
    }
    if path.is_symlink() {
        return Err(StampError::new(
            "stamp.symlink-refused",
            format!("refusing to write through symlink `{}`", path.display()),
        ));
    }
    fs::write(path, bytes).map_err(|e| io_err("write", path, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|e| io_err("chmod", path, e))?;
    }
    Ok(())
}

/// A device link may list sibling frameworks. A reusable template lists no nested code.
pub fn reserved_ios_entry(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        "_codesignature" | "coderesources" | "embedded.mobileprovision"
    ) || [".app", ".appex", ".xpc", ".dylib", ".plugin", ".framework"]
        .iter()
        .any(|s| name.ends_with(s))
}

/// Leave the main executable to the caller, which holds the verified bytes.
pub(crate) fn copy_dir_confined(
    from: &Path,
    to: Option<&Path>,
    executable: Option<&Path>,
) -> Result<(), StampError> {
    if !metadata(from)?.is_dir() {
        return Err(StampError::new(
            "stamp.symlink-refused",
            format!("expected real directory at `{}`", from.display()),
        ));
    }
    if let Some(dir) = to {
        fs::create_dir_all(dir).map_err(|e| io_err("mkdir", dir, e))?;
    }
    for entry in sorted_entries(from)? {
        let name = entry.file_name();
        let src = entry.path();
        let refuse = || {
            StampError::new(
                "stamp.signed-template-refused",
                format!("Remove `{}` from the host template. Supply only the unsigned host executable and its resources.", src.display()),
            )
        };
        if executable.is_some() && reserved_ios_entry(&name) {
            return Err(refuse());
        }
        let meta = metadata(&src)?;
        if executable == Some(src.as_path()) {
            continue;
        }
        let dst = to.map(|dir| dir.join(&name));
        if meta.is_dir() {
            copy_dir_confined(&src, dst.as_deref(), executable)?;
        } else if meta.is_file() {
            let bytes = read_no_follow(&src)?;
            #[cfg(unix)]
            let exec = {
                use std::os::unix::fs::PermissionsExt;
                meta.permissions().mode() & 0o111 != 0
            };
            #[cfg(not(unix))]
            let exec = false;
            if executable.is_some() && (exec || !exact_toolchain_api::macho::ios_resource(&bytes)) {
                return Err(refuse());
            }
            if let Some(dst) = dst {
                write_file_mode(&dst, &bytes, exec)?;
            }
        }
    }
    Ok(())
}

/// Sums regular file byte lengths inside `dir` in sorted deterministic order.
pub fn dir_bytes(dir: &Path) -> Result<(u64, Vec<(String, u64)>), StampError> {
    let mut files = Vec::new();
    collect_sizes(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok((files.iter().map(|(_, n)| *n).sum(), files))
}

fn collect_sizes(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) -> Result<(), StampError> {
    for entry in sorted_entries(dir)? {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| io_err("stat", &path, e))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_sizes(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| io_err("strip", &path, e))?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, meta.len()));
        }
    }
    Ok(())
}

pub(crate) fn sorted_entries(dir: &Path) -> Result<Vec<fs::DirEntry>, StampError> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| io_err("read_dir", dir, e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| io_err("entry", dir, e))?;
    entries.sort_by_key(|e| e.file_name());
    Ok(entries)
}
