//! Runs a program beside the package of an app, on a desktop of its own.
use super::*;

/// Copy `program` beside a package of `source`, and run `check` against it.
pub fn packaged(
    program: &str,
    source: &str,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    installed(program, source, Default::default(), check)
}

pub fn installed(
    program: &str,
    source: &str,
    window: exact_windows_api::Window,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let root = tempfile::tempdir().unwrap();
    installed_from(root.path(), program, source, window, check)
}

pub fn installed_from(
    root: &Path,
    program: &str,
    source: &str,
    window: exact_windows_api::Window,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let plan = contract::compile(source).unwrap();
    installed_plan(root, program, source, plan, window, check)
}

pub fn installed_plan(
    root: &Path,
    program: &str,
    source: &str,
    plan: exact_plan::Plan,
    window: exact_windows_api::Window,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let folder = tempfile::tempdir().unwrap();
    let mut app = App {
        id: format!("test.exact.desktop{}", std::process::id()),
        window,
        ..describe(root, false).unwrap()
    };
    let copies = source.contains("copyText(");
    app.grants = copies
        .then(|| "clipboard.write".into())
        .into_iter()
        .collect();
    let runner = admit(&plan, &app).unwrap();
    assert!(program.contains(&runner.program()), "{runner:?}");
    let art = Art::collect(root, &plan).unwrap();
    let copy = folder.path().join("App.exe");
    std::fs::copy(program, &copy).unwrap();
    let bytes = encode(&app, &plan, &art).unwrap();
    std::fs::write(folder.path().join("app.exact"), bytes).unwrap();
    operated(&copy, &app.id, check)
}

/// The folder of an app that these tests run.
pub fn kept(id: &str) -> std::path::PathBuf {
    let data = std::env::var_os("LOCALAPPDATA").unwrap();
    Path::new(&data).join("Exact").join("apps").join(id)
}

/// Clears that folder when the test ends, also when it fails.
pub struct Kept(pub std::path::PathBuf);

impl Drop for Kept {
    fn drop(&mut self) {
        // A process that was just ended frees its files a little later.
        let gone = soon(|| {
            let _ = std::fs::remove_dir_all(&self.0);
            (!self.0.exists()).then_some(())
        });
        if gone.is_none() {
            eprintln!("left behind: {}", self.0.display());
        }
    }
}

/// Run `check` against `program` on a desktop of its own, and forget what the app keeps.
pub fn operated(
    program: &Path,
    id: &str,
    check: unsafe fn(&HSTRING, &Path) -> Result<()>,
) -> Result<()> {
    let _kept = Kept(kept(id));
    let desktop = isolated::enter()?;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = check(desktop.as_ref(), program);
        CoUninitialize();
        result
    }
}
