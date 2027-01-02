use super::claim;
use std::ffi::OsString;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Barrier;

const NAME: &str = "exact-sock-0123456789abcdef";

fn longest_and_one_over(root: &Path, start: &str) -> [PathBuf; 2] {
    let at = |pad| root.join(format!("{start}{}", "d".repeat(pad))).join(NAME);
    let fits = |pad: &usize| SocketAddr::from_pathname(at(*pad)).is_ok();
    let longest = (0..).take_while(fits).last().unwrap();
    [at(longest), at(longest + 1)].map(|path| {
        std::fs::create_dir(path.parent().unwrap()).unwrap();
        path
    })
}

fn siblings(path: &Path) -> Vec<OsString> {
    let entries = std::fs::read_dir(path.parent().unwrap()).unwrap();
    entries.map(|entry| entry.unwrap().file_name()).collect()
}

fn assert_serves(path: &Path, listener: &UnixListener) {
    let _client = UnixStream::connect(path).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener.accept().expect("another listener has the name");
}

#[test]
fn claim_serves_the_longest_path_reclaims_it_when_stale_and_refuses_one_byte_more() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    for start in ["d", "éé"] {
        let [longest, over] = longest_and_one_over(root.path(), start);
        for state in ["free", "stale"] {
            let listener = claim(&longest).unwrap().expect(state);
            assert_serves(&longest, &listener);
            assert!(claim(&longest).unwrap().is_none(), "live after {state}");
            assert_eq!(siblings(&longest), [NAME]);
        }
        let refused = claim(&over).unwrap_err().to_string();
        assert!(refused.contains("TMPDIR"), "{refused}");
        assert!(siblings(&over).is_empty());
    }
}

#[test]
fn concurrent_claims_of_different_names_in_one_directory_all_serve() {
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let [longest, _] = longest_and_one_over(root.path(), "d");
    let gate = Barrier::new(8);
    std::thread::scope(|scope| {
        let claims = [0, 1, 2, 3, 4, 5, 6, 7].map(|n| {
            let path = longest.with_file_name(format!("exact-sock-{n:016x}"));
            let gate = &gate;
            scope.spawn(move || {
                gate.wait();
                let listener = claim(&path).unwrap().unwrap();
                (path, listener)
            })
        });
        let claimed = claims.map(|claim| claim.join().unwrap());
        assert_eq!(siblings(&longest).len(), claimed.len());
        for (path, listener) in claimed {
            assert_serves(&path, &listener);
        }
    });
}
