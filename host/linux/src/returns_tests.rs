use super::*;

fn plan(state: &str) -> Plan {
    let source = format!("component App:\n  state draft = \"\"{state}\n  view:\n    text draft\n");
    contract::compile(&source).unwrap()
}

fn open(root: &Path) -> Option<Arc<Returns>> {
    Returns::open(&plan(" restore"), || Ok(root.join("app")))
}

fn files(root: &Path) -> Vec<String> {
    let files = fs::read_dir(root.join("app/windows")).unwrap();
    let mut names: Vec<_> = files
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "lock")
        .collect();
    names.sort();
    names
}

#[test]
fn an_app_without_a_restore_state_has_no_records() {
    let none = Returns::open(&plan(""), || panic!("asked for the folder"));
    assert!(none.is_none());
    let refused = Returns::open(&plan(" restore"), || Err("no home".into()));
    assert!(refused.is_none());
}

#[test]
fn the_next_launch_finds_the_windows_that_did_not_close() {
    let root = tempfile::tempdir().unwrap();
    let returns = open(root.path()).unwrap();
    assert!(returns.places().is_empty());
    for (place, saved) in [(0, "first"), (1, "second"), (10, "last")] {
        returns
            .record(place, true, false)
            .save(1, Some(saved.into()));
    }
    returns.forget(1);
    returns.forget(7);
    drop(returns);
    // What a launch that ended during a write left is no window.
    fs::write(root.path().join("app/windows/3.new"), "half").unwrap();

    let returns = open(root.path()).unwrap();
    assert_eq!(returns.places(), [0, 10]);
    let mut first = returns.record(0, true, false);
    assert_eq!(first.take().as_deref(), Some(&b"first"[..]));
    assert_eq!(first.take(), None, "a window returns once");
    assert_eq!(returns.record(10, false, false).take(), None);
    assert_eq!(returns.record(1, true, false).take(), None);
    // A version of the app with one window has no use for the other.
    let only = returns.only(true).take();
    assert_eq!(only.as_deref(), Some(&b"first"[..]));
    assert_eq!(returns.places(), [0]);
}

#[test]
fn a_second_copy_of_the_app_leaves_the_records_alone() {
    let root = tempfile::tempdir().unwrap();
    let returns = open(root.path()).unwrap();
    let record = returns.record(0, true, false);
    drop(returns);
    // The last window holds the records until it has saved.
    assert!(open(root.path()).is_none());
    drop(record);
    assert!(open(root.path()).is_some());
}

#[test]
fn a_record_is_written_when_the_page_changes() {
    let root = tempfile::tempdir().unwrap();
    let returns = open(root.path()).unwrap();
    let mut record = returns.record(0, true, false);
    record.follow(1, || Some("one".into()));
    assert_eq!(files(root.path()), ["0"]);
    returns.forget(0);
    record.follow(1, || panic!("the page did not change"));
    record.follow(2, || Some("one".into()));
    assert!(files(root.path()).is_empty(), "the same record was written");
    record.follow(3, || Some("two".into()));
    assert_eq!(
        returns.record(0, true, false).take().as_deref(),
        Some(&b"two"[..])
    );
}

/// After a sign-out the engine exports nothing, and the older record is not left to come back.
#[test]
fn seeded_a_window_that_exports_nothing_has_no_file() {
    let root = tempfile::tempdir().unwrap();
    let returns = open(root.path()).unwrap();
    let mut record = returns.record(0, true, false);
    record.save(1, Some("private".into()));
    record.follow(2, || None);
    assert!(files(root.path()).is_empty());
    // The file of an earlier launch goes too, before this one has saved.
    fs::write(root.path().join("app/windows/0"), "private").unwrap();
    returns.record(0, false, false).save(0, None);
    assert!(files(root.path()).is_empty());
}

/// The window that closed last can be one that another window opened, and then it comes back first.
#[test]
fn a_window_comes_back_as_the_kind_it_was() {
    let root = tempfile::tempdir().unwrap();
    let returns = open(root.path()).unwrap();
    for rooted in [true, false] {
        returns
            .record(1, false, rooted)
            .save(1, Some("page".into()));
        let mut back = returns.record(1, true, !rooted);
        assert_eq!(back.rooted(), rooted);
        assert_eq!(back.take().as_deref(), Some(&b"page"[..]));
        assert_eq!(returns.record(1, false, !rooted).rooted(), !rooted);
    }
    // A file that no launch wrote is no record.
    fs::write(root.path().join("app/windows/1"), "page").unwrap();
    assert_eq!(returns.record(1, true, true).take(), None);
}
