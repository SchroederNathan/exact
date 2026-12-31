/// The Swift files that the build links into every UIKit app, by their paths under `apple`.
/// The reference app links only the first.
pub(crate) const LINKED: [&str; 7] = [
    "swift/App.swift",
    "swift/Applier.swift",
    "swift/ApplierTake.swift",
    "swift/ApplierApply.swift",
    "swift/ApplierMount.swift",
    "swift/Snapshot.swift",
    "scene/SceneReads.swift",
];

type SwiftFiles = std::collections::BTreeMap<String, String>;

/// Every Swift file under `apple` with its text, by its path from there. Folders of tests are
/// left out.
fn swift_files_of_host(apple: &std::path::Path) -> std::io::Result<SwiftFiles> {
    let mut files = SwiftFiles::new();
    let mut folders = vec![apple.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            let name = path.strip_prefix(apple).unwrap().to_string_lossy();
            let name = name.replace('\\', "/");
            if path.is_dir() {
                if !name.ends_with("tests") && name != "target" {
                    folders.push(path);
                }
            } else if name.ends_with(".swift") {
                files.insert(name, std::fs::read_to_string(&path)?);
            }
        }
    }
    Ok(files)
}

/// The lines of the files in `LINKED`.
fn applier_lines(files: &SwiftFiles) -> usize {
    LINKED.iter().map(|file| files[*file].lines().count()).sum()
}

/// A message when `applier_lines` is over its limit.
fn applier_over(files: &SwiftFiles, limit: usize) -> Option<String> {
    let lines = applier_lines(files);
    (lines > limit)
        .then(|| format!("applier_lines: {lines} lines, ceiling {limit}; reduce the source"))
}
