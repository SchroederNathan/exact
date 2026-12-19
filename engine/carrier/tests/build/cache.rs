use super::*;

#[test]
fn the_source_is_the_one_implementation() {
    assert_eq!(
        source("pub struct A;\nimpl DataSource for A {\n}").unwrap(),
        "A"
    );
    let two = "impl DataSource for A {}\nimpl DataSource for B {}";
    assert!(source(two).unwrap_err().contains("2 times"));
    assert!(source("").unwrap_err().contains("0 times"));
}

#[test]
fn the_package_is_named_in_its_section() {
    let manifest = "[package]\nname = \"caltrain-data\"\n\n[lib]\nname = \"caltrain_data\"\n";
    assert_eq!(package(manifest).as_deref(), Some("caltrain-data"));
}

#[test]
fn patches_are_the_one_section_made_absolute() {
    let manifest =
        "[a]\n[patch.crates-io]\ncrate_a = { path = \"vendor/crate_a\" }\n\n[profile.release]\n";
    let made = patches(manifest, Path::new("/t")).unwrap();
    let table = made.parse::<toml::Table>().unwrap();
    assert_eq!(table.len(), 1);
    assert_eq!(
        table["patch"]["crates-io"]["crate_a"]["path"]
            .as_str()
            .map(Path::new),
        Some(Path::new("/t/vendor/crate_a"))
    );
    assert_eq!(patches("[a]\n", Path::new("/t")).unwrap(), "");
    assert!(patches("[patch.crates-io]\n[patch.crates-io]\n", Path::new("/t")).is_err());
}

#[cfg(unix)]
fn write_script(path: &Path, tag: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, format!("#!/bin/sh\necho {tag}\n")).map_err(|e| e.to_string())?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())
}

#[cfg(unix)]
#[test]
fn concurrent_same_digest_builds_serialize_and_produce_valid_binary() {
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Barrier,
    };
    let root =
        std::env::temp_dir().join(format!("exact-carrier-same-digest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("0000000000000001");
    let barrier = Barrier::new(4);
    let builds = AtomicUsize::new(0);
    let active = AtomicBool::new(false);
    let paths: Vec<PathBuf> = std::thread::scope(|scope| {
        (0..4)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    build_cached(&root, &dir, |dir, target| {
                        assert!(
                            !active.swap(true, Ordering::SeqCst),
                            "concurrent compile overlapped under build.lock"
                        );
                        builds.fetch_add(1, Ordering::SeqCst);
                        std::fs::write(dir.join("Cargo.toml"), "manifest").unwrap();
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        let product = target.join("fixture-carrier");
                        write_script(&product, "same-digest")?;
                        active.store(false, Ordering::SeqCst);
                        Ok(product)
                    })
                    .unwrap()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect()
    });
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    let expected = dir.join("carrier");
    for path in paths {
        assert_eq!(path, expected);
        let out = Command::new(&path).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "same-digest");
    }
    assert!(
        std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|entry| !entry.file_name().to_string_lossy().ends_with(".new")),
        "no leftover staging files"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn concurrent_different_digest_builds_do_not_clobber_shared_target() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Barrier,
    };
    let root =
        std::env::temp_dir().join(format!("exact-carrier-diff-digest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let barrier = Barrier::new(4);
    let active = AtomicBool::new(false);
    let results: Vec<(String, PathBuf)> = std::thread::scope(|scope| {
        (0..4)
            .map(|i| {
                let root = &root;
                let barrier = &barrier;
                let active = &active;
                scope.spawn(move || {
                    let tag = format!("digest-{i}");
                    let dir = root.join(&tag);
                    barrier.wait();
                    let exe = build_cached(root, &dir, |_dir, target| {
                        assert!(
                            !active.swap(true, Ordering::SeqCst),
                            "concurrent compile overlapped under build.lock"
                        );
                        let product = target.join("fixture-carrier");
                        write_script(&product, &tag)?;
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        active.store(false, Ordering::SeqCst);
                        Ok(product)
                    })
                    .unwrap();
                    (tag, exe)
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect()
    });
    for (tag, exe) in results {
        let out = Command::new(&exe).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), tag);
    }
    let _ = std::fs::remove_dir_all(&root);
}
