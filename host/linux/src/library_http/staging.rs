//! Shared file-staging, upload-slice, atomic replacement, and response-length helpers for Linux
//! (`libsoup-3.0`) and Windows (`WinHTTP`) streaming HTTP clients (LLP 1279 step 5b).

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_PART_SEQ: AtomicU64 = AtomicU64::new(1);

/// Atomically replaces `dest` with `tmp` without any delete-first window where `dest` is missing.
pub fn atomic_replace(tmp: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::rename(tmp, dest)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(src: *const u16, dst: *const u16, flags: u32) -> i32;
        }
        let src: Vec<u16> = tmp.as_os_str().encode_wide().chain([0]).collect();
        let dst: Vec<u16> = dest.as_os_str().encode_wide().chain([0]).collect();
        let ok = unsafe {
            MoveFileExW(
                src.as_ptr(),
                dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

/// Staged file writer for [`exact_service_http::HopDest::File`]. Writes into a unique sibling
/// temp file (`create_new`), fsyncs, and atomically publishes at `final_path` on EOF; removes the
/// temp file on drop if uncommitted.
pub struct StagingFile {
    tmp_path: PathBuf,
    final_path: PathBuf,
    file: Option<File>,
    written: u64,
}

impl StagingFile {
    pub fn create(final_path: &str, id: u64) -> Result<Self, String> {
        let dest = PathBuf::from(final_path);
        let parent = dest
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|e| format!("create directory {}: {e}", parent.display()))?;
        let pid = std::process::id();
        let seq = NEXT_PART_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".exact-part-{pid}-{id}-{seq}"));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("create staging file {}: {e}", tmp_path.display()))?;
        Ok(Self {
            tmp_path,
            final_path: dest,
            file: Some(file),
            written: 0,
        })
    }

    pub fn write_chunk(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let Some(file) = self.file.as_mut() else {
            return Err("staging file already closed".into());
        };
        file.write_all(bytes)
            .map_err(|e| format!("write staging file {}: {e}", self.tmp_path.display()))?;
        self.written = self.written.saturating_add(bytes.len() as u64);
        Ok(())
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn commit(mut self) -> Result<u64, String> {
        if let Some(file) = self.file.take() {
            file.sync_all()
                .map_err(|e| format!("sync staging file {}: {e}", self.tmp_path.display()))?;
        }
        match atomic_replace(&self.tmp_path, &self.final_path) {
            Ok(()) => {
                self.tmp_path = PathBuf::new();
                Ok(self.written)
            }
            Err(e) => Err(format!(
                "publish downloaded file {}: {e}",
                self.final_path.display()
            )),
        }
    }
}

impl Drop for StagingFile {
    fn drop(&mut self) {
        self.file = None;
        if !self.tmp_path.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.tmp_path);
        }
    }
}

/// Writes an empty file atomically at `final_path` for 2xx zero-length `HopDest::File` responses.
pub fn write_empty_file(final_path: &str, id: u64) -> Result<u64, String> {
    StagingFile::create(final_path, id)?.commit()
}

/// Opens `path` for upload starting at `start`, returning `(file, upload_len, total_file_len)`
/// positioned at `start`.
pub fn open_upload_file(
    path: &str,
    start: u64,
    length: Option<u64>,
) -> Result<(File, u64, u64), String> {
    let mut file =
        File::open(Path::new(path)).map_err(|e| format!("open upload file {path}: {e}"))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("stat upload file {path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("upload path is not a regular file: {path}"));
    }
    let file_len = meta.len();
    if start > file_len {
        return Err(format!(
            "upload byte range start ({start}) exceeds file size ({file_len})"
        ));
    }
    let avail = file_len - start;
    let upload_len = match length {
        Some(n) => {
            if n > avail {
                return Err(format!(
                    "upload byte range length ({n}) exceeds remaining file bytes ({avail})"
                ));
            }
            n
        }
        None => avail,
    };
    if start > 0 {
        file.seek(SeekFrom::Start(start))
            .map_err(|e| format!("seek upload file {path}: {e}"))?;
    }
    Ok((file, upload_len, file_len))
}

/// Reads up to `buf.len()` bytes from an upload file, failing if the file shrank before `remaining`
/// reached zero instead of silently truncating a declared `Content-Length` upload.
pub fn read_upload_exact(file: &mut File, buf: &mut [u8], remaining: u64) -> Result<usize, String> {
    let want = remaining.min(buf.len() as u64) as usize;
    if want == 0 {
        return Ok(0);
    }
    loop {
        match file.read(&mut buf[..want]) {
            Ok(0) => {
                return Err("upload file shrank before expected length was sent".into());
            }
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read upload file failed: {e}")),
        }
    }
}

/// Declared uncompressed `Content-Length` if the response body must match it exactly.
/// Inspects every `Transfer-Encoding`, `Content-Encoding`, and `Content-Length` header.
pub fn declared_length(status: u16, headers: &[(String, String)]) -> Option<u64> {
    if status == 204 || status == 304 {
        return None;
    }
    let mut found: Option<u64> = None;
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("transfer-encoding") {
            return None;
        }
        if k.eq_ignore_ascii_case("content-encoding") && !v.trim().eq_ignore_ascii_case("identity")
        {
            return None;
        }
        if k.eq_ignore_ascii_case("content-length") {
            let parsed = v.trim().parse::<u64>().ok()?;
            if let Some(prev) = found {
                if prev != parsed {
                    return None;
                }
            } else {
                found = Some(parsed);
            }
        }
    }
    found
}
