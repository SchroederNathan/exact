//! Resources for the staged executable (LLP 1271.001 D2).
use exact_linux_api::Raster;
use std::path::Path;

/// The version and the picture that `app.json` declares.
pub(super) type Resources = (Option<String>, Option<Raster>);

/// Refuse every value that Windows cannot show.
pub(super) fn read(root: &Path, manifest: &contract::Manifest) -> Result<Resources, Vec<String>> {
    let version = manifest.version();
    let version = version.map(|v| numbers(v).map(|_| v.to_owned()));
    match (version.transpose(), icon(root, manifest)) {
        (Ok(version), Ok(icon)) => Ok((version, icon)),
        (version, icon) => Err(version.err().into_iter().chain(icon.err()).collect()),
    }
}

fn icon(root: &Path, manifest: &contract::Manifest) -> Result<Option<Raster>, String> {
    let Some((src, bytes)) = manifest.square_png_icon(root)? else {
        return Ok(None);
    };
    exact_linux_api::png(&bytes)
        .map(Some)
        .map_err(|e| format!("app.json: Windows cannot use the icon {src:?}: {e}"))
}

fn numbers(version: &str) -> Result<[u32; 2], String> {
    // Both strings must fit in one resource with a 16-bit byte length.
    if version.len() > 16_000 {
        return Err("Shorten app.version to fit the Windows version resource".into());
    }
    let mut parts = [0u16; 3];
    for (slot, part) in parts.iter_mut().zip(version.split('.')) {
        *slot = part
            .parse()
            .map_err(|_| "Windows needs each part of app.version to be between 0 and 65535")?;
    }
    let [major, minor, patch] = parts.map(u32::from);
    Ok([major << 16 | minor, patch << 16])
}

/// Refuse a signed program, whose signature a new resource would break.
#[cfg(any(windows, test))]
fn unsigned(program: &Path) -> Result<(), String> {
    let file = std::fs::read(program).map_err(|e| format!("{}: {e}", program.display()))?;
    match super::image::signed(&file) {
        Some(false) => Ok(()),
        Some(true) => Err("Use an unsigned Windows runner. Sign the app after building it with its icon and version.".into()),
        None => Err(format!("{} is not a Windows program", program.display())),
    }
}

#[cfg(windows)]
mod pe;
#[cfg(windows)]
pub(super) use pe::write;

#[test]
fn a_signed_program_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("Meter.exe");
    let check = |bytes: &[u8]| {
        std::fs::write(&program, bytes).unwrap();
        unsigned(&program)
    };
    let mut file = super::image::header();
    assert_eq!(check(&file), Ok(()));
    file[0x12c] = 8; // Certificate table size.
    assert!(check(&file).unwrap_err().contains("unsigned"));
    let error = check(b"MZ").unwrap_err();
    assert!(error.contains("not a Windows program"), "{error}");
}
