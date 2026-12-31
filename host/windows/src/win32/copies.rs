//! Writes wait for the window thread and expire when focus leaves.
use std::collections::VecDeque;

/// Whether the window lost the focus. `keeps` says whether the window that takes it, such as a
/// text editor, belongs to this one. While a child has the focus, only WM_ACTIVATE reports a
/// switch to another window.
pub(crate) fn expires(message: u32, wparam: usize, keeps: impl FnOnce(usize) -> bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    match message {
        WM_CANCELMODE | WM_CLOSE | WM_ENDSESSION => true,
        WM_KILLFOCUS => !keeps(wparam),
        WM_ACTIVATE => wparam as u32 & 0xffff == WA_INACTIVE,
        _ => false,
    }
}

pub(crate) enum Output {
    Copy(String),
    #[cfg(feature = "outside")]
    Open(String),
    #[cfg(feature = "outside")]
    Preview(Box<dyn FnOnce() + Send>),
}

impl Output {
    pub(crate) fn for_window(self, active: bool) -> Option<Self> {
        #[cfg(feature = "outside")]
        if !active && matches!(self, Self::Preview(_)) {
            eprintln!("showFile: the press expired before the window could open the file");
        }
        active.then_some(self)
    }
}

#[cfg(feature = "outside")]
pub(crate) fn preview(
    pending: &std::sync::Mutex<Pending>,
    press: u64,
    launch: impl FnOnce() + Send + 'static,
    wake: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    let output = Output::Preview(Box::new(launch));
    if !pending.lock().unwrap().queue(Some(press), output, || true) {
        return Err("the press expired or the window queue is full");
    }
    if !wake() {
        // Each window has one preview worker. No later preview can be in the queue yet.
        let mut queue = pending.lock().unwrap();
        if let Some(index) = queue
            .writes
            .iter()
            .rposition(|w| matches!(w, Output::Preview(_)))
        {
            queue.writes.remove(index);
        }
        return Err("could not notify the window");
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Pending {
    interval: u64,
    #[cfg(all(windows, feature = "tray"))]
    outside: Option<u64>,
    writes: VecDeque<Output>,
    #[cfg(feature = "text-export")]
    save: Option<(String, String)>,
    #[cfg(feature = "player")]
    pub(crate) playlist: Option<crate::PlaylistNames>,
    #[cfg(feature = "text-export")]
    pub busy: bool,
    #[cfg(feature = "text-export")]
    pub closed: bool,
    #[cfg(all(windows, feature = "text-export"))]
    pub error: Option<String>,
}

impl Pending {
    pub(crate) fn interval(&self) -> u64 {
        self.interval
    }

    /// A press on an icon in the notification area. Its writes need no focus.
    #[cfg(all(windows, feature = "tray"))]
    pub(super) fn press_outside(&mut self) -> u64 {
        *self.outside.insert(self.interval)
    }

    #[cfg(all(windows, feature = "tray"))]
    pub(super) fn outside(&self) -> bool {
        self.outside == Some(self.interval)
    }

    pub(crate) fn cancel(&mut self) {
        self.interval += 1;
        for write in self.writes.drain(..) {
            drop(write.for_window(false));
        }
        #[cfg(feature = "text-export")]
        self.save.take();
    }

    pub(crate) fn queue(
        &mut self,
        press: Option<u64>,
        output: Output,
        wake: impl FnOnce() -> bool,
    ) -> bool {
        let text = match &output {
            Output::Copy(text) => text,
            #[cfg(feature = "outside")]
            Output::Open(address) => address,
            #[cfg(feature = "outside")]
            Output::Preview(_) => "",
        };
        if press != Some(self.interval)
            || text.len() > 64 * 1024
            || text.contains('\0')
            || self.writes.len() >= 16
            || !wake()
        {
            return false;
        }
        self.writes.push_back(output);
        true
    }

    pub(crate) fn take(&mut self) -> Option<Output> {
        self.writes.pop_front()
    }

    #[cfg(feature = "text-export")]
    pub(crate) fn saving(&self) -> bool {
        self.busy || self.save.is_some()
    }

    #[cfg(feature = "text-export")]
    pub fn offer(
        &mut self,
        press: Option<u64>,
        name: &str,
        text: &str,
        wake: impl FnOnce() -> bool,
    ) -> bool {
        if press != Some(self.interval)
            || self.closed
            || self.saving()
            || text.len() > 64 * 1024
            || text.contains('\0')
        {
            return false;
        }
        match extension(name) {
            None => return false,
            #[cfg(feature = "player")]
            Some("m3u8") => {
                let Some(names) = &self.playlist else {
                    return false;
                };
                if names.order(text).is_none() {
                    return false;
                }
            }
            _ => {}
        }
        if !wake() {
            return false;
        }
        self.save = Some((name.into(), text.into()));
        true
    }

    #[cfg(feature = "text-export")]
    pub fn begin(&mut self) -> Option<(String, String)> {
        let request = self.save.take()?;
        self.busy = true;
        Some(request)
    }
}

#[cfg(feature = "text-export")]
pub fn extension(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    let base = stem.split('.').next()?.trim_end().to_ascii_uppercase();
    if base.is_empty()
        || name.encode_utf16().count() > 255
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ["COM", "LPT"].iter().any(|p| {
            base.strip_prefix(p)
                .is_some_and(|s| s.chars().next().is_some_and(char::is_numeric))
        })
    {
        return None;
    }
    [
        "tsv",
        "txt",
        "md",
        "json",
        #[cfg(feature = "player")]
        "m3u8",
    ]
    .into_iter()
    .find(|safe| ext.eq_ignore_ascii_case(safe))
}

#[cfg(feature = "text-export")]
pub fn write_new(path: &std::path::Path, ext: &str, text: &str) -> std::io::Result<()> {
    use std::io::{Error, Write};
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(extension)
        != Some(ext)
    {
        return Err(Error::other("Keep the suggested file extension."));
    }
    let dir = path
        .parent()
        .ok_or_else(|| Error::other("Choose a folder."))?;
    let mut stage = tempfile::NamedTempFile::new_in(dir)?;
    stage.write_all(text.as_bytes())?;
    stage.as_file().sync_all()?;
    stage.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(())
}
