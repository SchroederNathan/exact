use super::*;
use crate::{abi, Carrier, Library, NoNetwork};
use exact_app::{files, secrets, Error};
use exact_plan::Value;
use exact_service_files::{
    AppFolders, AssetBackend, FileError, PickRequest, PickedBackend, PickedItem,
};
use exact_service_secrets::native::{
    GrantedSecrets, HardwareKeyStore, KeyInfo, KeyOptions, NativeSecretStore, SecretError,
    SecretOptions,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex};

/// Two-party rendezvous with timeout so sequential execution fails cleanly instead of hanging.
struct Rendezvous {
    state: Mutex<usize>,
    cv: Condvar,
    parties: usize,
}

impl Rendezvous {
    fn new(parties: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(0),
            cv: Condvar::new(),
            parties,
        })
    }

    fn arrive(&self, timeout: Duration) -> Result<(), &'static str> {
        let mut count = self.state.lock().unwrap();
        *count += 1;
        if *count >= self.parties {
            self.cv.notify_all();
            return Ok(());
        }
        let (guard, _) = self
            .cv
            .wait_timeout_while(count, timeout, |c| *c < self.parties)
            .unwrap();
        if *guard >= self.parties {
            Ok(())
        } else {
            Err("requests did not run concurrently")
        }
    }
}

struct ConcurrentStore {
    read_rv: Arc<Rendezvous>,
    sign_rv: Arc<Rendezvous>,
}

impl NativeSecretStore for ConcurrentStore {
    fn read(&self, name: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        self.read_rv
            .arrive(Duration::from_millis(400))
            .map_err(|m| SecretError::new("E_SERIAL", m))?;
        Ok(Some(name.as_bytes().to_vec()))
    }
    fn write(&self, _: &str, _: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }
    fn delete(&self, _: &str, _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }
}

impl HardwareKeyStore for ConcurrentStore {
    fn make(&self, _: &str, _: &KeyOptions) -> Result<KeyInfo, SecretError> {
        Ok(KeyInfo {
            public_key: vec![0x04; 65],
            hardware_backed: true,
            strong_box: false,
        })
    }
    fn public_key(&self, _: &str, _: &KeyOptions) -> Result<Option<KeyInfo>, SecretError> {
        Ok(None)
    }
    fn sign(&self, _: &str, data: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        self.sign_rv
            .arrive(Duration::from_millis(400))
            .map_err(|m| SecretError::new("E_SERIAL", m))?;
        Ok(data.to_vec())
    }
    fn decrypt(&self, _: &str, _: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        Err(SecretError::new("E_UNSUPPORTED", "none"))
    }
    fn agree(&self, _: &str, _: &[u8], _: &KeyOptions) -> Result<Vec<u8>, SecretError> {
        Err(SecretError::new("E_UNSUPPORTED", "none"))
    }
    fn delete(&self, _: &str, _: &KeyOptions) -> Result<(), SecretError> {
        Ok(())
    }
}

struct ConcurrentAssets(Arc<Rendezvous>);
impl AssetBackend for ConcurrentAssets {
    fn read_asset(&self, name: &str) -> Result<Vec<u8>, FileError> {
        self.0
            .arrive(Duration::from_millis(400))
            .map_err(|m| FileError::new("E_SERIAL", m))?;
        Ok(name.as_bytes().to_vec())
    }
}

struct ConcurrentPicked(Arc<Rendezvous>);
impl PickedBackend for ConcurrentPicked {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Ok(Vec::new())
    }
    fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
        self.0
            .arrive(Duration::from_millis(400))
            .map_err(|m| FileError::new("E_SERIAL", m))?;
        Ok(PickedItem {
            lease_id: 0,
            bookmark: bookmark.to_owned(),
            name: bookmark.to_owned(),
            is_dir: false,
            path: Some(PathBuf::from(bookmark)),
            fd: None,
        })
    }
    fn release_picked(&self, _: u64) {}
}

#[derive(Default)]
struct TestApp;

impl exact_app::__private::App for TestApp {
    fn call(
        self: std::rc::Rc<Self>,
        source: &str,
        args: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            let arg_text = |i: usize| match &args[i] {
                exact_app::__private::Value::Text(s) => s.clone(),
                _ => String::new(),
            };
            match source.as_str() {
                "ping" => Ok(exact_app::__private::Value::Text("pong".into()).into()),
                "read_secret" => {
                    let key = arg_text(0);
                    let got = secrets::read(&key).await?.unwrap_or_default();
                    Ok(exact_app::__private::Value::Number(got.len() as f64).into())
                }
                "sign_key" => {
                    let sig =
                        secrets::keys::sign("k", b"msg", &secrets::keys::KeyOptions::default())
                            .await?;
                    Ok(exact_app::__private::Value::Number(sig.len() as f64).into())
                }
                "read_asset" => {
                    let name = arg_text(0);
                    let got = files::asset(&name).await?;
                    Ok(exact_app::__private::Value::Number(got.len() as f64).into())
                }
                "open_picked" => {
                    let bm = arg_text(0);
                    let opened = files::open_picked(&bm, false).await?;
                    let path = opened
                        .path
                        .as_ref()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    Ok(exact_app::__private::Value::Text(path).into())
                }
                "pick_file" => {
                    let items = files::pick(&files::PickOptions::default()).await?;
                    Ok(exact_app::__private::Value::Number(items.len() as f64).into())
                }
                "drop_open_picked_and_task" => {
                    // Start open_picked and begin_background_task, drop both futures via a
                    // 0 ms timeout before the host replies arrive, then stay alive until
                    // late replies arrive so `Runtime::hear` must clean up both resources.
                    let _ = exact_app::timeout(
                        Duration::ZERO,
                        files::open_picked("/tmp/dropped-fut", false),
                    )
                    .await;
                    let _ = exact_app::timeout(
                        Duration::ZERO,
                        exact_app::life::begin_background_task("dropped-task"),
                    )
                    .await;
                    exact_app::sleep(Duration::from_millis(50)).await;
                    Ok(exact_app::__private::Value::Unit.into())
                }
                "sleep_many" => {
                    for _ in 0..8 {
                        exact_app::sleep(Duration::from_millis(1)).await;
                    }
                    exact_app::sleep(Duration::ZERO).await;
                    Ok(exact_app::__private::Value::Unit.into())
                }
                other => Err(Error::code("E_UNKNOWN", other)),
            }
        })
    }
}

fn test_lib() -> Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let table = LIB.get_or_init(|| {
        exact_app::__private::library::<TestApp>(
            exact_app::__private::exports(&[
                "ping",
                "read_secret",
                "sign_key",
                "read_asset",
                "open_picked",
                "pick_file",
                "drop_open_picked_and_task",
                "sleep_many",
            ]),
            &[],
        )
    });
    unsafe { Library::new(table) }.unwrap()
}

fn make_folders(root: &std::path::Path) -> AppFolders {
    let data = root.join("data");
    let caches = root.join("caches");
    let temp = root.join("temp");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&caches).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    AppFolders {
        data,
        caches,
        temp,
        shared: None,
        assets: None,
    }
}

#[test]
fn secret_key_asset_and_picked_leave_turn_thread_and_run_concurrently() {
    let read_rv = Rendezvous::new(2);
    let sign_rv = Rendezvous::new(2);
    let asset_rv = Rendezvous::new(2);
    let picked_rv = Rendezvous::new(2);

    let store = Arc::new(ConcurrentStore {
        read_rv: read_rv.clone(),
        sign_rv: sign_rv.clone(),
    });
    let granted = Arc::new(
        GrantedSecrets::new(
            "secret.keep a\nsecret.keep b\nsecret.keep k",
            BTreeSet::new(),
            store.clone(),
            store,
        )
        .unwrap(),
    );
    let tmp = std::env::temp_dir().join(format!("exact-svc-conc-{}", std::process::id()));
    let folders = make_folders(&tmp);
    let assets = Arc::new(ConcurrentAssets(asset_rv));
    let picker = Arc::new(ConcurrentPicked(picked_rv));

    let carrier = Carrier::start(test_lib(), move |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies.clone())
            .with_secrets(NativeSecretBackend::new(granted))
            .with_files(NativeFileBackend::new(folders, assets, picker, replies))
    });

    let ask = |source: &str, arg: Option<&str>| {
        let (tx, rx) = mpsc::channel();
        let args = match arg {
            Some(s) => Value::list(vec![Value::str(s)]).to_bytes(),
            None => Value::list(vec![]).to_bytes(),
        };
        carrier.ask(source, args, vec![], move |ans| {
            let _ = tx.send(ans);
        });
        rx
    };

    // Two plain secret reads + a ping sent together must run concurrently off the turn thread.
    let r1 = ask("read_secret", Some("a"));
    let r2 = ask("read_secret", Some("b"));
    let p = ask("ping", None);
    p.recv_timeout(Duration::from_millis(200))
        .expect("turn thread stayed responsive")
        .unwrap();
    r1.recv_timeout(Duration::from_secs(2))
        .expect("first secret read")
        .unwrap();
    r2.recv_timeout(Duration::from_secs(2))
        .expect("second secret read")
        .unwrap();

    // Two key signs with UnlockPolicy::None must run concurrently off the turn thread.
    let s1 = ask("sign_key", None);
    let s2 = ask("sign_key", None);
    s1.recv_timeout(Duration::from_secs(2))
        .expect("first key sign")
        .unwrap();
    s2.recv_timeout(Duration::from_secs(2))
        .expect("second key sign")
        .unwrap();

    // Two asset reads must run concurrently off the turn thread.
    let a1 = ask("read_asset", Some("x.txt"));
    let a2 = ask("read_asset", Some("y.txt"));
    a1.recv_timeout(Duration::from_secs(2))
        .expect("first asset read")
        .unwrap();
    a2.recv_timeout(Duration::from_secs(2))
        .expect("second asset read")
        .unwrap();

    // Two open_picked calls must run concurrently off the turn thread.
    let o1 = ask("open_picked", Some("/tmp/one"));
    let o2 = ask("open_picked", Some("/tmp/two"));
    o1.recv_timeout(Duration::from_secs(2))
        .expect("first open_picked")
        .unwrap();
    o2.recv_timeout(Duration::from_secs(2))
        .expect("second open_picked")
        .unwrap();

    carrier.close();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn os_timer_backend_removes_fired_timers_from_by_opening() {
    let counts = Arc::new(Mutex::new(0usize));
    let counts_ref = counts.clone();

    struct SpyTimers {
        inner: OsTimerBackend,
        on_check: Arc<Mutex<usize>>,
    }
    impl TimerBackend for SpyTimers {
        fn clock(&mut self) -> ClockSample {
            self.inner.clock()
        }
        fn set(&mut self, opening: u64, call: u64, timer_id: u64, delay: Duration) {
            self.inner.set(opening, call, timer_id, delay);
        }
        fn clear(&mut self, opening: u64, timer_id: u64) {
            self.inner.clear(opening, timer_id);
        }
        fn close_opening(&mut self, opening: u64) {
            *self.on_check.lock().unwrap() = self.inner.by_opening_len();
            self.inner.close_opening(opening);
        }
    }

    let carrier = Carrier::start(test_lib(), move |replies| {
        let inner = OsTimerBackend::new(replies.clone());
        ServiceBundle::new(NoNetwork(replies.clone()), replies).with_timers(SpyTimers {
            inner,
            on_check: counts_ref,
        })
    });

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "sleep_many",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();
    carrier.close();

    assert_eq!(
        *counts.lock().unwrap(),
        0,
        "fired timers must be removed from OsTimerBackend.by_opening before library close"
    );
}

#[test]
fn spawn_failure_replies_with_e_thread_instead_of_hanging() {
    let failing_spawner: ThreadSpawner = Arc::new(|_, _| {
        Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "simulated thread spawn failure",
        ))
    });

    let store = Arc::new(ConcurrentStore {
        read_rv: Rendezvous::new(1),
        sign_rv: Rendezvous::new(1),
    });
    let granted = Arc::new(
        GrantedSecrets::new(
            "secret.keep a\nsecret.keep k",
            BTreeSet::new(),
            store.clone(),
            store,
        )
        .unwrap(),
    );
    let tmp = std::env::temp_dir().join(format!("exact-svc-spawn-{}", std::process::id()));
    let folders = make_folders(&tmp);
    let assets = Arc::new(ConcurrentAssets(Rendezvous::new(1)));
    let picker = Arc::new(ConcurrentPicked(Rendezvous::new(1)));
    let spawner_a = failing_spawner.clone();
    let spawner_b = failing_spawner;

    let carrier = Carrier::start(test_lib(), move |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies.clone())
            .with_secrets(NativeSecretBackend::with_spawner(granted, spawner_a))
            .with_files(NativeFileBackend::with_spawner(
                folders, assets, picker, replies, spawner_b,
            ))
    });

    for (source, arg) in [
        ("read_secret", Some("a")),
        ("sign_key", None),
        ("read_asset", Some("x.txt")),
        ("open_picked", Some("/tmp/one")),
        ("pick_file", None),
    ] {
        let (tx, rx) = mpsc::channel();
        let args = match arg {
            Some(s) => Value::list(vec![Value::str(s)]).to_bytes(),
            None => Value::list(vec![]).to_bytes(),
        };
        carrier.ask(source, args, vec![], move |ans| {
            let _ = tx.send(ans);
        });
        let ans = rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap_or_else(|_| panic!("{source} hung instead of returning E_THREAD"));
        match ans {
            Err(crate::Failure::App { code, .. }) => {
                assert_eq!(code, "E_THREAD", "{source} expected E_THREAD");
            }
            Err(other) => panic!("{source} expected Failure::App(E_THREAD), got {other:?}"),
            Ok(_) => panic!("{source} unexpectedly succeeded despite failing spawner"),
        }
    }

    carrier.close();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn open_picked_cancelled_by_reset_releases_lease_and_fd() {
    struct GatedPicker {
        gate: Mutex<(bool, bool)>,
        cv: Condvar,
        released: Mutex<Vec<u64>>,
        fd: i32,
    }
    impl PickedBackend for GatedPicker {
        fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
            Ok(Vec::new())
        }
        fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
            let mut st = self.gate.lock().unwrap();
            st.0 = true;
            self.cv.notify_all();
            while !st.1 {
                st = self.cv.wait(st).unwrap();
            }
            Ok(PickedItem {
                lease_id: 77,
                bookmark: bookmark.to_owned(),
                name: bookmark.to_owned(),
                is_dir: false,
                path: Some(PathBuf::from(bookmark)),
                fd: (self.fd >= 0).then_some(self.fd),
            })
        }
        fn release_picked(&self, lease_id: u64) {
            self.released.lock().unwrap().push(lease_id);
            self.cv.notify_all();
        }
    }

    #[cfg(unix)]
    let (read_fd, write_fd) = {
        let mut fds = [-1i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        (fds[0], fds[1])
    };
    #[cfg(not(unix))]
    let (read_fd, write_fd) = (-1, -1);

    let picker = Arc::new(GatedPicker {
        gate: Mutex::new((false, false)),
        cv: Condvar::new(),
        released: Mutex::new(Vec::new()),
        fd: read_fd,
    });
    let tmp = std::env::temp_dir().join(format!("exact-svc-lease-{}", std::process::id()));
    let folders = make_folders(&tmp);
    let assets = Arc::new(ConcurrentAssets(Rendezvous::new(1)));
    let picker_backend = picker.clone();

    let carrier = Carrier::start(test_lib(), move |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies.clone()).with_files(
            NativeFileBackend::new(folders, assets, picker_backend, replies),
        )
    });

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "open_picked",
        Value::list(vec![Value::str("/tmp/gated")]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );

    // Wait until worker is inside `open_picked`.
    let st = picker.gate.lock().unwrap();
    let (st, _) = picker
        .cv
        .wait_timeout_while(st, Duration::from_secs(2), |s| !s.0)
        .unwrap();
    assert!(st.0, "open_picked never entered");
    drop(st);

    // Reset closes the opening while `open_picked` is still running on the worker thread.
    carrier.reset("closing");
    let _ = rx.recv_timeout(Duration::from_secs(2)).unwrap();

    // Now let `open_picked` return lease 77 + `read_fd`.
    picker.gate.lock().unwrap().1 = true;
    picker.cv.notify_all();

    // Worker must immediately release lease 77 and close `read_fd`.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while picker.released.lock().unwrap().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "cancelled open_picked leaked lease 77"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*picker.released.lock().unwrap(), vec![77]);

    #[cfg(unix)]
    {
        let mut pfd = libc::pollfd {
            fd: write_fd,
            events: libc::POLLOUT,
            revents: 0,
        };
        let n = unsafe { libc::poll(&mut pfd, 1, 500) };
        assert_eq!(n, 1);
        assert!(
            (pfd.revents & (libc::POLLERR | libc::POLLHUP)) != 0,
            "expected POLLERR or POLLHUP on write end once read_fd was closed, got revents={}",
            pfd.revents
        );
        unsafe { libc::close(write_fd) };
    }

    carrier.close();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn sdk_cleans_up_open_picked_and_life_task_when_future_is_dropped_before_reply() {
    struct DelayedPicker {
        released: Mutex<Vec<u64>>,
    }
    impl PickedBackend for DelayedPicker {
        fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
            Ok(Vec::new())
        }
        fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
            std::thread::sleep(Duration::from_millis(15));
            Ok(PickedItem {
                lease_id: 91,
                bookmark: bookmark.to_owned(),
                name: bookmark.to_owned(),
                is_dir: false,
                path: Some(PathBuf::from(bookmark)),
                fd: None,
            })
        }
        fn release_picked(&self, lease_id: u64) {
            self.released.lock().unwrap().push(lease_id);
        }
    }

    struct DelayedLife {
        ended: Arc<Mutex<Vec<u64>>>,
    }
    impl LifeBackend for DelayedLife {
        fn begin_task(&mut self, token: Token, _: String, replies: &Replies) {
            let replies = replies.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(15));
                replies.give_service(
                    token,
                    exact_library_carrier::ServiceReply::LifeTask(Ok(
                        exact_library_carrier::LifeTaskReply {
                            task_id: 88,
                            remaining_ms: Some(10_000),
                        },
                    )),
                );
            });
        }
        fn end_task(&mut self, _: u64, task_id: u64) {
            self.ended.lock().unwrap().push(task_id);
        }
        fn close_opening(&mut self, _: u64) {}
    }

    let picker = Arc::new(DelayedPicker {
        released: Mutex::new(Vec::new()),
    });
    let ended_tasks = Arc::new(Mutex::new(Vec::new()));
    let tmp = std::env::temp_dir().join(format!("exact-sdk-drop-{}", std::process::id()));
    let folders = make_folders(&tmp);
    let assets = Arc::new(ConcurrentAssets(Rendezvous::new(1)));
    let picker_c = picker.clone();
    let ended_c = ended_tasks.clone();

    let carrier = Carrier::start(test_lib(), move |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies.clone())
            .with_timers(OsTimerBackend::new(replies.clone()))
            .with_life(DelayedLife { ended: ended_c })
            .with_files(NativeFileBackend::new(folders, assets, picker_c, replies))
    });

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "drop_open_picked_and_task",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    rx.recv_timeout(Duration::from_secs(2)).unwrap().unwrap();

    // Check BEFORE closing the carrier: the SDK itself must have sent CLOSE_PICKED(91) and
    // LIFE_END_TASK(88) as soon as the late replies arrived for the dropped futures.
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while picker.released.lock().unwrap().is_empty() || ended_tasks.lock().unwrap().is_empty() {
        assert!(
            std::time::Instant::now() < deadline,
            "SDK leaked dropped-future resources: released={:?} ended_tasks={:?}",
            picker.released.lock().unwrap(),
            ended_tasks.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(*picker.released.lock().unwrap(), vec![91]);
    assert_eq!(*ended_tasks.lock().unwrap(), vec![88]);

    carrier.close();
    let _ = std::fs::remove_dir_all(&tmp);
}
