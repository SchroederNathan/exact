use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{Result, HSTRING, PCWSTR},
    Win32::{Foundation::ERROR_CANCELLED, System::Com::*, UI::Shell::*},
};

/// Choose one folder or several files matching a named filter. Cancel returns no paths.
pub fn choose(title: &str, files: Option<(&str, &str)>) -> Result<Vec<PathBuf>> {
    select(title, files, true)
}

/// Choose one existing file matching a named filter. Cancel returns None.
pub fn choose_file(title: &str, filter: (&str, &str)) -> Result<Option<PathBuf>> {
    let mut paths = select(title, Some(filter), false)?;
    if paths.len() > 1 {
        return Err(windows::Win32::Foundation::E_UNEXPECTED.into());
    }
    Ok(paths.pop())
}

/// Sort leaf names for display in Windows shell order. Use exact names for identity.
/// The shell comparison can change between Windows releases.
pub fn sort_file_names(names: &mut Vec<String>) {
    let mut keyed: Vec<_> = names
        .drain(..)
        .map(|name| (HSTRING::from(name.as_str()), name))
        .collect();
    keyed.sort_unstable_by(|(a, left), (b, right)| {
        // The strings own terminated UTF-16 buffers throughout the call.
        let order = unsafe { StrCmpLogicalW(a, b) };
        order.cmp(&0).then_with(|| left.cmp(right))
    });
    names.extend(keyed.into_iter().map(|(_, name)| name));
}

fn select(title: &str, files: Option<(&str, &str)>, multiple: bool) -> Result<Vec<PathBuf>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            let selection = if let Some((label, pattern)) = files {
                let label = HSTRING::from(label);
                let pattern = HSTRING::from(pattern);
                dialog.SetFileTypes(&[Common::COMDLG_FILTERSPEC {
                    pszName: PCWSTR(label.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                }])?;
                if multiple {
                    FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST
                } else {
                    FOS_FILEMUSTEXIST
                }
            } else {
                FOS_PICKFOLDERS
            };
            dialog.SetOptions(
                dialog.GetOptions()? | selection | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT,
            )?;
            if let Err(e) = dialog.Show(None) {
                if e.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(Vec::new());
                }
                return Err(e);
            }
            let items = dialog.GetResults()?;
            let mut paths = Vec::new();
            for index in 0..items.GetCount()? {
                let text = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = OsString::from_wide(text.as_wide());
                CoTaskMemFree(Some(text.0.cast()));
                paths.push(path.into());
            }
            Ok(paths)
        })();
        CoUninitialize();
        result
    }
}
