//! Host integration tests for Apple compiled app-code Step 5a services (LLP 1279 step 5).

use super::*;
use exact_app::{background, files, life, secrets, Error, Instant, State};
use exact_library_session::{
    services::{NativeFileBackend, NativeSecretBackend},
    Carrier, Library, NoNetwork,
};
use exact_service_files::{
    AppFolders, DirAssetBackend, FileError, PickRequest, PickedBackend, PickedItem,
};
use exact_service_secrets::memory_keys::{ecies_encrypt, MemoryHardwareKeys};
use exact_service_secrets::native::{
    GrantedSecrets, NativeSecretStore, SecretError, SecretOptions,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
pub(super) struct MemNativeSecrets {
    items: Mutex<BTreeMap<String, (Vec<u8>, SecretOptions)>>,
}

impl NativeSecretStore for MemNativeSecrets {
    fn read(&self, name: &str, options: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        let map = self.items.lock().unwrap();
        Ok(map.get(name).map(|(v, stored)| {
            if stored.access_group == options.access_group {
                v.clone()
            } else {
                Vec::new()
            }
        }))
    }

    fn write(&self, name: &str, value: &[u8], options: &SecretOptions) -> Result<(), SecretError> {
        self.items
            .lock()
            .unwrap()
            .insert(name.to_owned(), (value.to_vec(), options.clone()));
        Ok(())
    }

    fn delete(&self, name: &str, _: &SecretOptions) -> Result<(), SecretError> {
        self.items.lock().unwrap().remove(name);
        Ok(())
    }
}

struct TestPicker {
    path: PathBuf,
    released: Arc<Mutex<Vec<u64>>>,
}

impl PickedBackend for TestPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Ok(vec![PickedItem {
            lease_id: 0,
            bookmark: "bm-apple-1".into(),
            name: "picked.txt".into(),
            is_dir: false,
            path: Some(self.path.clone()),
            fd: None,
        }])
    }

    fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
        if bookmark != "bm-apple-1" {
            return Err(FileError::new("E_NOT_FOUND", "unknown bookmark"));
        }
        Ok(PickedItem {
            lease_id: 77,
            bookmark: bookmark.into(),
            name: "picked.txt".into(),
            is_dir: false,
            path: Some(self.path.clone()),
            fd: None,
        })
    }

    fn release_picked(&self, lease_id: u64) {
        self.released.lock().unwrap().push(lease_id);
    }
}

#[derive(Default)]
struct AppleServicesApp {
    life_log: Rc<State<String>>,
}

impl exact_app::__private::App for AppleServicesApp {
    fn call(
        self: Rc<Self>,
        source: &str,
        args: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        let this = self.clone();
        Box::pin(async move {
            match source.as_str() {
                "timers_check" => {
                    let t0 = Instant::now();
                    exact_app::sleep(Duration::from_millis(12)).await;
                    let elapsed = t0.elapsed();
                    let mut iv = exact_app::interval(Duration::from_millis(5));
                    let _ = iv.tick().await;
                    let _ = iv.tick().await;
                    let timed_out = exact_app::timeout(
                        Duration::from_millis(5),
                        exact_app::sleep(Duration::from_secs(10)),
                    )
                    .await
                    .is_err();
                    let r1 = exact_app::random_bytes(32);
                    let r2 = exact_app::random_bytes(32);
                    let now_ok = exact_app::now_ms() > 1_700_000_000_000;
                    Ok(exact_app::__private::Value::Text(format!(
                        "ok:{}:{}:{}:{}",
                        elapsed >= Duration::from_millis(8),
                        timed_out,
                        r1 != r2,
                        now_ok
                    ))
                    .into())
                }
                "life_check" => {
                    let mut stream = exact_app::life();
                    let task = life::begin_background_task("flush").await?;
                    let rem = task.remaining().map(|d| d.as_millis()).unwrap_or(0);
                    let ev1 = stream.next().await.unwrap();
                    let ev2 = stream.next().await.unwrap();
                    let ev3 = stream.next().await.unwrap();
                    task.end();
                    Ok(exact_app::__private::Value::Text(format!(
                        "{rem}:{ev1:?}:{ev2:?}:{ev3:?}:{:?}",
                        life::state()
                    ))
                    .into())
                }
                "secrets_check" => {
                    // 96 KiB secret (> app.ts's 64 KiB cap) + options + denied key + hardware keys.
                    let big = vec![0xABu8; 96 * 1024];
                    let opts = secrets::Options::new()
                        .accessible(secrets::Accessible::WhenUnlockedThisDeviceOnly)
                        .unlock(secrets::UnlockPolicy::UserPresence)
                        .prompt("Confirm vault access")
                        .access_group("TEAM.shared.vault");
                    secrets::write_with("vault", &big, &opts).await?;
                    let got = secrets::read_with("vault", &opts).await?.unwrap();
                    let denied = secrets::read("ungranted").await.is_err();
                    let kopts = secrets::keys::KeyOptions::new().prompt("Sign device challenge");
                    let info = secrets::keys::make("hw_key", &kopts).await?;
                    let sig = secrets::keys::sign("hw_key", b"hello-apple", &kopts).await?;
                    let ct = ecies_encrypt(&info.public_key, b"enclave-secret").unwrap();
                    let pt = secrets::keys::decrypt("hw_key", &ct, &kopts).await?;
                    let peer = secrets::keys::make("hw_peer", &kopts).await?;
                    let s1 = secrets::keys::agree("hw_key", &peer.public_key, &kopts).await?;
                    let s2 = secrets::keys::agree("hw_peer", &info.public_key, &kopts).await?;
                    secrets::keys::delete("hw_key", &kopts).await?;
                    let gone = secrets::keys::public_key("hw_key").await?.is_none();
                    Ok(exact_app::__private::Value::Text(format!(
                        "len={}:denied={denied}:pub={}:sig={}:pt={}:ecdh={}:gone={gone}",
                        got.len(),
                        info.public_key.len(),
                        !sig.is_empty(),
                        String::from_utf8_lossy(&pt),
                        s1 == s2 && s1.len() == 32
                    ))
                    .into())
                }
                "files_check" => {
                    let dirs = files::dirs().await?;
                    let asset = files::asset_string("hello.txt").await?;
                    let target = dirs.data.join("native.txt");
                    let target_w = target.clone();
                    exact_app::blocking(move || std::fs::write(&target_w, b"from-rust").unwrap())
                        .await?;
                    let read_back =
                        exact_app::blocking(move || std::fs::read_to_string(&target).unwrap())
                            .await?;
                    let mut watcher = files::watch(&dirs.data, false).await?;
                    let watch_file = dirs.data.join("watched.txt");
                    exact_app::blocking(move || std::fs::write(&watch_file, b"ping").unwrap())
                        .await?;
                    let changed = exact_app::timeout(Duration::from_secs(3), watcher.next())
                        .await
                        .ok()
                        .flatten()
                        .is_some();
                    let picked = files::pick(&files::PickOptions::default()).await?;
                    let handle = files::open_picked(&picked[0].token, false).await?;
                    let picked_text = std::fs::read_to_string(handle.path.as_ref().unwrap())
                        .map_err(|e| Error::code("E_IO", e.to_string()))?;
                    handle.close();
                    Ok(exact_app::__private::Value::Text(format!(
                        "asset={asset}:io={read_back}:watch={changed}:picked={picked_text}"
                    ))
                    .into())
                }
                "bg_check" => {
                    let avail = background::availability().await?;
                    background::register(
                        "sync",
                        &background::TaskSpec::refresh("bg_wake")
                            .earliest(Duration::from_secs(60))
                            .requires_network(true),
                    )
                    .await?;
                    background::request("sync", &background::RequestSpec::default()).await?;
                    background::unregister("sync").await?;
                    Ok(exact_app::__private::Value::Text(avail.lifetime).into())
                }
                "bg_wake" => {
                    exact_app::sleep(Duration::from_millis(5)).await;
                    Ok(exact_app::__private::Value::Text("bg-ran".into()).into())
                }
                "bg_hang" => {
                    exact_app::sleep(Duration::from_secs(60)).await;
                    Ok(exact_app::__private::Value::Text("never".into()).into())
                }
                _ => {
                    let _ = (args, this.life_log.get());
                    Err(Error::code("E_UNKNOWN", source))
                }
            }
        })
    }
}

fn test_library() -> Library {
    let lib: &'static abi::Library =
        Box::leak(Box::new(exact_app::__private::library::<AppleServicesApp>(
            exact_app::__private::exports(&[
                "timers_check",
                "life_check",
                "secrets_check",
                "files_check",
                "bg_check",
                "bg_wake",
                "bg_hang",
            ]),
            &[],
        )));
    // SAFETY: leaked test library table produced by `exact_app`.
    unsafe { Library::new(lib) }.unwrap()
}

fn ask_text(carrier: &Carrier, source: &str) -> String {
    let (tx, rx) = mpsc::channel();
    carrier.ask(
        source,
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let bytes = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    Value::from_bytes(bytes.bytes())
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn apple_host_services_timers_life_secrets_files_and_headless_background() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = tmp.path().join("assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("hello.txt"), "apple-asset").unwrap();
    let picked_file = tmp.path().join("picked.txt");
    std::fs::write(&picked_file, "scoped-data").unwrap();

    let released_leases = Arc::new(Mutex::new(Vec::new()));
    let ended_tasks = Arc::new(Mutex::new(Vec::new()));
    let bg_calls = Arc::new(Mutex::new(Vec::new()));
    let expire_slot: Arc<Mutex<Option<Box<dyn FnOnce(u64) + Send>>>> = Arc::default();

    let grants = "secret.keep vault\nsecret.keep hw_key\nsecret.keep hw_peer\nbackground.sync";
    let mem_secrets = Arc::new(MemNativeSecrets::default());
    let mem_keys = Arc::new(MemoryHardwareKeys::new());
    let granted = Arc::new(
        GrantedSecrets::new(grants, BTreeSet::new(), mem_secrets.clone(), mem_keys).unwrap(),
    );

    let expire_c = expire_slot.clone();
    let ended_c = ended_tasks.clone();
    let life_hooks = AppleLifeHooks {
        begin_task: Some(Arc::new(move |_name, on_expire| {
            *expire_c.lock().unwrap() = Some(on_expire);
            Ok((42, Some(29_000)))
        })),
        end_task: Some(Arc::new(move |id| {
            ended_c.lock().unwrap().push(id);
        })),
    };

    let bg_reg = bg_calls.clone();
    let bg_req = bg_calls.clone();
    let bg_unreg = bg_calls.clone();
    let bg_hooks = AppleBackgroundHooks {
        is_ios: true,
        register: Some(Arc::new(move |id, kind, src, _, net, _| {
            bg_reg
                .lock()
                .unwrap()
                .push(format!("reg:{id}:{kind}:{src}:{net}"));
            Ok(())
        })),
        request: Some(Arc::new(move |id, _, _, _| {
            bg_req.lock().unwrap().push(format!("req:{id}"));
            Ok(())
        })),
        unregister: Some(Arc::new(move |id| {
            bg_unreg.lock().unwrap().push(format!("unreg:{id}"));
            Ok(())
        })),
    };

    let folders = AppFolders {
        data: tmp.path().join("data"),
        caches: tmp.path().join("caches"),
        temp: tmp.path().join("temp"),
        shared: Some(tmp.path().join("shared")),
        assets: Some(assets_dir.clone()),
    };
    let picker = Arc::new(TestPicker {
        path: picked_file,
        released: released_leases.clone(),
    });
    let assets = Arc::new(DirAssetBackend::new(Some(assets_dir)));

    let carrier = Carrier::start(test_library(), |replies| {
        compose_apple_services(
            NoNetwork(replies.clone()),
            replies.clone(),
            Some(life_hooks),
            Some((grants, bg_hooks)),
        )
        .with_secrets(NativeSecretBackend::new(granted))
        .with_files(NativeFileBackend::new(folders, assets, picker, replies))
    });

    assert_eq!(ask_text(&carrier, "timers_check"), "ok:true:true:true:true");
    assert_eq!(
        ask_text(&carrier, "secrets_check"),
        "len=98304:denied=true:pub=65:sig=true:pt=enclave-secret:ecdh=true:gone=true"
    );
    // Verify custom prompt and access_group reached the native Apple store.
    let (_, stored_opts) = mem_secrets
        .items
        .lock()
        .unwrap()
        .get("vault")
        .unwrap()
        .clone();
    assert_eq!(stored_opts.prompt.as_deref(), Some("Confirm vault access"));
    assert_eq!(
        stored_opts.access_group.as_deref(),
        Some("TEAM.shared.vault")
    );

    assert_eq!(
        ask_text(&carrier, "files_check"),
        "asset=apple-asset:io=from-rust:watch=true:picked=scoped-data"
    );
    // Give close_picked message a moment to be processed by the carrier thread.
    let _ = ask_text(&carrier, "bg_check");
    assert!(released_leases.lock().unwrap().contains(&77));
    assert_eq!(
        *bg_calls.lock().unwrap(),
        vec![
            "reg:sync:refresh:bg_wake:true".to_owned(),
            "req:sync".to_owned(),
            "unreg:sync".to_owned(),
        ]
    );

    // Life stream + begin_background_task + TaskExpiring delivery.
    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "life_check",
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |ans| {
            let _ = tx.send(ans);
        },
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let on_expire = loop {
        if let Some(cb) = expire_slot.lock().unwrap().take() {
            break cb;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "begin_background_task did not fire"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::BACKGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    on_expire(42);
    let life_ans = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let life_text = Value::from_bytes(life_ans.bytes())
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        life_text,
        "29000:Background:MemoryWarning:TaskExpiring(42):Background"
    );
    carrier.close();
    assert!(ended_tasks.lock().unwrap().contains(&42));

    // Headless screenless background task execution + expiration cancellation.
    let bg_out = run_background_task(
        test_library(),
        |replies| compose_apple_services(NoNetwork(replies.clone()), replies, None, None),
        None,
        "bg_wake",
        &[],
        Duration::from_secs(3),
        None,
    )
    .unwrap();
    assert_eq!(
        Value::from_bytes(bg_out.bytes()).unwrap().as_str(),
        Some("bg-ran")
    );

    let cancel = BackgroundCancel::new();
    let cancel_t = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        cancel_t.cancel();
    });
    let expired = run_background_task(
        test_library(),
        |replies| compose_apple_services(NoNetwork(replies.clone()), replies, None, None),
        None,
        "bg_hang",
        &[],
        Duration::from_secs(10),
        Some(cancel),
    );
    assert!(expired.is_err());
}

struct BlockingAuthSecrets {
    entered: mpsc::Sender<(u64, u64)>,
    state: Mutex<(BTreeSet<(u64, u64)>, Vec<(u64, u64)>)>,
    cond: std::sync::Condvar,
}

impl BlockingAuthSecrets {
    fn new(entered: mpsc::Sender<(u64, u64)>) -> Self {
        Self {
            entered,
            state: Mutex::new((BTreeSet::new(), Vec::new())),
            cond: std::sync::Condvar::new(),
        }
    }

    fn cancelled_scopes(&self) -> Vec<(u64, u64)> {
        self.state.lock().unwrap().1.clone()
    }
}

impl NativeSecretStore for BlockingAuthSecrets {
    fn read(&self, _: &str, options: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        let scope = options.scope;
        let _ = self.entered.send(scope);
        let mut guard = self.state.lock().unwrap();
        while !guard.0.contains(&scope) && !guard.0.contains(&(scope.0, 0)) {
            guard = self.cond.wait(guard).unwrap();
        }
        Err(SecretError::new("E_CANCELLED", "auth cancelled"))
    }

    fn write(&self, _: &str, _: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }

    fn delete(&self, _: &str, _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }

    fn cancel_request(&self, opening: u64, request: u64) {
        let mut guard = self.state.lock().unwrap();
        guard.0.insert((opening, request));
        guard.1.push((opening, request));
        self.cond.notify_all();
    }

    fn cancel_opening(&self, opening: u64) {
        let mut guard = self.state.lock().unwrap();
        guard.0.insert((opening, 0));
        guard.1.push((opening, 0));
        self.cond.notify_all();
    }
}

struct BlockingPicker {
    path: PathBuf,
    entered: mpsc::Sender<(u64, u64)>,
    state: Mutex<(BTreeSet<(u64, u64)>, Vec<(u64, u64)>)>,
    cond: std::sync::Condvar,
    next_lease: std::sync::atomic::AtomicU64,
    released: Arc<Mutex<Vec<u64>>>,
}

impl BlockingPicker {
    fn new(
        path: PathBuf,
        entered: mpsc::Sender<(u64, u64)>,
        released: Arc<Mutex<Vec<u64>>>,
    ) -> Self {
        Self {
            path,
            entered,
            state: Mutex::new((BTreeSet::new(), Vec::new())),
            cond: std::sync::Condvar::new(),
            next_lease: std::sync::atomic::AtomicU64::new(100),
            released,
        }
    }

    fn cancelled_scopes(&self) -> Vec<(u64, u64)> {
        self.state.lock().unwrap().1.clone()
    }
}

impl PickedBackend for BlockingPicker {
    fn pick(&self, req: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        self.pick_for(0, 0, req)
    }

    fn pick_for(
        &self,
        opening: u64,
        request_id: u64,
        _: &PickRequest,
    ) -> Result<Vec<PickedItem>, FileError> {
        let scope = (opening, request_id);
        let _ = self.entered.send(scope);
        let mut guard = self.state.lock().unwrap();
        while !guard.0.contains(&scope) && !guard.0.contains(&(opening, 0)) {
            guard = self.cond.wait(guard).unwrap();
        }
        Err(FileError::new("E_CANCELLED", "picker cancelled"))
    }

    fn cancel_pick(&self, opening: u64, request_id: u64) {
        let mut guard = self.state.lock().unwrap();
        guard.0.insert((opening, request_id));
        guard.1.push((opening, request_id));
        self.cond.notify_all();
    }

    fn cancel_opening(&self, opening: u64) {
        let mut guard = self.state.lock().unwrap();
        guard.0.insert((opening, 0));
        guard.1.push((opening, 0));
        self.cond.notify_all();
    }

    fn open_picked(&self, bookmark: &str, _: bool) -> Result<PickedItem, FileError> {
        let lease_id = self
            .next_lease
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(PickedItem {
            lease_id,
            bookmark: bookmark.into(),
            name: "picked.txt".into(),
            is_dir: false,
            path: Some(self.path.clone()),
            fd: None,
        })
    }

    fn release_picked(&self, lease_id: u64) {
        self.released.lock().unwrap().push(lease_id);
    }
}

#[derive(Default)]
struct LifecycleApp;

impl exact_app::__private::App for LifecycleApp {
    fn call(
        self: Rc<Self>,
        source: &str,
        _: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "hold_prompt" => {
                    let opts = secrets::Options::new()
                        .unlock(secrets::UnlockPolicy::UserPresence)
                        .prompt("Confirm");
                    let _ = secrets::read_with("vault", &opts).await?;
                    Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                }
                "hold_picker" => {
                    let _ = files::pick(&files::PickOptions::default()).await?;
                    Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                }
                "hold_resources" => {
                    let dirs = files::dirs().await?;
                    let _lease = files::open_picked("bm-1", false).await?;
                    let _watcher = files::watch(&dirs.data, false).await?;
                    let _task = life::begin_background_task("flush").await?;
                    // Hold lease, watcher, OS timer, and finish task open until opening closes.
                    exact_app::sleep(Duration::from_secs(60)).await;
                    Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                }
                "probe_fresh" => {
                    exact_app::sleep(Duration::from_millis(5)).await;
                    let dirs = files::dirs().await?;
                    let lease = files::open_picked("bm-fresh", false).await?;
                    lease.close();
                    let mut watcher = files::watch(&dirs.data, false).await?;
                    let ping = dirs.data.join("fresh-ping.txt");
                    exact_app::blocking(move || std::fs::write(&ping, b"ok").unwrap()).await?;
                    let saw = exact_app::timeout(Duration::from_secs(2), watcher.next())
                        .await
                        .ok()
                        .flatten()
                        .is_some();
                    let mut life_stream = exact_app::life();
                    let ev = exact_app::timeout(Duration::from_secs(2), life_stream.next())
                        .await
                        .ok()
                        .flatten();
                    Ok(
                        exact_app::__private::Value::Text(format!("fresh:watch={saw}:life={ev:?}"))
                            .into(),
                    )
                }
                "fail_panic" => panic!("simulated library crash"),
                "hold_task_only" => {
                    let _task = life::begin_background_task("drop-check").await?;
                    exact_app::sleep(Duration::from_secs(60)).await;
                    Ok(exact_app::__private::Value::Text("unexpected".into()).into())
                }
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

#[test]
fn apple_services_cancel_and_clean_up_on_drop_reset_failure_and_close() {
    use std::sync::atomic::{AtomicU64, Ordering};

    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let picked_file = tmp.path().join("picked.txt");
    std::fs::write(&picked_file, "ok").unwrap();

    let (prompt_tx, prompt_rx) = mpsc::channel();
    let (pick_tx, pick_rx) = mpsc::channel();
    let (task_tx, task_rx) = mpsc::channel();
    let released_leases = Arc::new(Mutex::new(Vec::new()));
    let ended_tasks = Arc::new(Mutex::new(Vec::new()));
    let next_task = Arc::new(AtomicU64::new(10));

    let auth_secrets = Arc::new(BlockingAuthSecrets::new(prompt_tx));
    let picker = Arc::new(BlockingPicker::new(
        picked_file,
        pick_tx,
        released_leases.clone(),
    ));
    let grants = "secret.keep vault";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            auth_secrets.clone(),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );

    let ended_c = ended_tasks.clone();
    let next_task_c = next_task.clone();
    let life_hooks = AppleLifeHooks {
        begin_task: Some(Arc::new(move |_name, _on_expire| {
            let id = next_task_c.fetch_add(1, Ordering::Relaxed);
            let _ = task_tx.send(id);
            Ok((id, Some(25_000)))
        })),
        end_task: Some(Arc::new(move |id| {
            ended_c.lock().unwrap().push(id);
        })),
    };

    let folders = AppFolders {
        data: data_dir,
        caches: tmp.path().join("caches"),
        temp: tmp.path().join("temp"),
        shared: None,
        assets: None,
    };

    let inner: &'static abi::Library =
        Box::leak(Box::new(exact_app::__private::library::<LifecycleApp>(
            exact_app::__private::exports(&[
                "hold_prompt",
                "hold_picker",
                "hold_resources",
                "probe_fresh",
                "fail_panic",
                "hold_task_only",
            ]),
            &[],
        )));
    let picker_c = picker.clone();
    let carrier = Carrier::start(unsafe { Library::new(inner) }.unwrap(), |replies| {
        compose_apple_services(
            NoNetwork(replies.clone()),
            replies.clone(),
            Some(life_hooks),
            None,
        )
        .with_secrets(NativeSecretBackend::new(granted))
        .with_files(NativeFileBackend::new(
            folders,
            Arc::new(DirAssetBackend::new(None)),
            picker_c,
            replies,
        ))
    });

    // 1. Single call drop cancels ONLY that prompt/picker request.
    let call_prompt = carrier.ask(
        "hold_prompt",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    let call_picker = carrier.ask(
        "hold_picker",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    let (op1, req_prompt) = prompt_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op1_pick, req_pick) = pick_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op1, op1_pick);
    carrier.drop_call(call_prompt);
    let wait_until = std::time::Instant::now() + Duration::from_secs(3);
    while !auth_secrets.cancelled_scopes().contains(&(op1, req_prompt)) {
        assert!(
            std::time::Instant::now() < wait_until,
            "prompt cancel not delivered on drop_call"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        picker.cancelled_scopes().is_empty(),
        "dropping prompt call must not cancel sibling picker call"
    );
    carrier.drop_call(call_picker);
    let wait_until = std::time::Instant::now() + Duration::from_secs(3);
    while !picker.cancelled_scopes().contains(&(op1, req_pick)) {
        assert!(
            std::time::Instant::now() < wait_until,
            "picker cancel not delivered on drop_call"
        );
        std::thread::sleep(Duration::from_millis(2));
    }

    // 2. Account change (reset) cancels prompts, pickers, leases, watchers, timers, and finish tasks,
    //    and a fresh opening works cleanly afterwards including receiving new OS life events.
    let (res_tx, res_rx) = mpsc::channel();
    let (pr_tx, pr_rx) = mpsc::channel();
    let (pk_tx, pk_rx) = mpsc::channel();
    carrier.ask(
        "hold_resources",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = res_tx.send(a);
        },
    );
    carrier.ask(
        "hold_prompt",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = pr_tx.send(a);
        },
    );
    carrier.ask(
        "hold_picker",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = pk_tx.send(a);
        },
    );
    let task1 = task_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op_r1, _) = prompt_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op_p1, _) = pick_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op_r1, op_p1);

    carrier.reset("the account changed");
    assert!(res_rx
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .is_err());
    assert!(pr_rx.recv_timeout(Duration::from_secs(3)).unwrap().is_err());
    assert!(pk_rx.recv_timeout(Duration::from_secs(3)).unwrap().is_err());
    assert!(auth_secrets.cancelled_scopes().contains(&(op_r1, 0)));
    assert!(picker.cancelled_scopes().contains(&(op_p1, 0)));
    assert!(ended_tasks.lock().unwrap().contains(&task1));
    assert!(released_leases.lock().unwrap().contains(&100));

    // Fresh opening after account change still receives OS life events, timers, leases, and watches.
    let (fresh_tx, fresh_rx) = mpsc::channel();
    carrier.ask(
        "probe_fresh",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = fresh_tx.send(a);
        },
    );
    // Deliver a life event once the new opening is running.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let fresh_ans = loop {
        carrier.push_life(LifeEvent {
            kind: abi::life_kind::BACKGROUND,
            task_id: 0,
        });
        if let Ok(ans) = fresh_rx.recv_timeout(Duration::from_millis(20)) {
            break ans.unwrap();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "fresh opening did not receive life event"
        );
    };
    assert_eq!(
        Value::from_bytes(fresh_ans.bytes()).unwrap().as_str(),
        Some("fresh:watch=true:life=Some(Background)")
    );

    // 3. Library failure (panic) cancels and releases every active resource, then reopens cleanly.
    carrier.ask(
        "hold_resources",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    carrier.ask(
        "hold_prompt",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    carrier.ask(
        "hold_picker",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    let task_crash = task_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op_crash, _) = prompt_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op_crash_p, _) = pick_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op_crash, op_crash_p);
    let (crash_tx, crash_rx) = mpsc::channel();
    carrier.ask(
        "fail_panic",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = crash_tx.send(a);
        },
    );
    assert!(crash_rx
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .is_err());
    assert!(auth_secrets.cancelled_scopes().contains(&(op_crash, 0)));
    assert!(picker.cancelled_scopes().contains(&(op_crash, 0)));
    assert!(ended_tasks.lock().unwrap().contains(&task_crash));
    assert!(released_leases.lock().unwrap().contains(&102));

    // Reopen after failure and verify timers, watches, leases, and life events still work.
    let (re_tx, re_rx) = mpsc::channel();
    carrier.ask(
        "probe_fresh",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |a| {
            let _ = re_tx.send(a);
        },
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let re_ans = loop {
        carrier.push_life(LifeEvent {
            kind: abi::life_kind::MEMORY_WARNING,
            task_id: 0,
        });
        if let Ok(ans) = re_rx.recv_timeout(Duration::from_millis(20)) {
            break ans.unwrap();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "reopened opening missed life event"
        );
    };
    assert_eq!(
        Value::from_bytes(re_ans.bytes()).unwrap().as_str(),
        Some("fresh:watch=true:life=Some(MemoryWarning)")
    );

    // 4. Session close cancels active prompt, picker, lease, watcher, timer, and finish task cleanly.
    carrier.ask(
        "hold_resources",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    carrier.ask(
        "hold_prompt",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    carrier.ask(
        "hold_picker",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    let task2 = task_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op2, _) = prompt_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (op2_p, _) = pick_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(op2, op2_p);
    assert_ne!(op2, op1);

    carrier.close();
    assert!(auth_secrets.cancelled_scopes().contains(&(op2, 0)));
    assert!(picker.cancelled_scopes().contains(&(op2, 0)));
    assert!(ended_tasks.lock().unwrap().contains(&task2));
    assert!(released_leases.lock().unwrap().contains(&104));
}

#[test]
fn apple_life_backend_drop_ends_active_finish_tasks() {
    use exact_library_session::services::LifeBackend;
    use exact_library_session::{Request, ServiceOp};

    struct SkipCloseOpening {
        life: AppleLifeBackend,
        replies: Replies,
    }
    impl Services for SkipCloseOpening {
        fn send(&mut self, _: Token, _: Request) {}
        fn stop(&mut self, _: Token) {}
        fn close_opening(&mut self, _: u64) {}
        fn clock(&mut self) -> Option<exact_library_session::ClockSample> {
            None
        }
        fn service(&mut self, op: ServiceOp) {
            if let ServiceOp::LifeBeginTask { token, name } = op {
                self.life.begin_task(token, name, &self.replies);
            }
        }
    }

    let (started_tx, started_rx) = mpsc::channel();
    let ended = Arc::new(Mutex::new(Vec::new()));
    let ended_c = ended.clone();
    let hooks = AppleLifeHooks {
        begin_task: Some(Arc::new(move |_, _| {
            let _ = started_tx.send(77u64);
            Ok((77, Some(20_000)))
        })),
        end_task: Some(Arc::new(move |id| ended_c.lock().unwrap().push(id))),
    };
    let inner: &'static abi::Library =
        Box::leak(Box::new(exact_app::__private::library::<LifecycleApp>(
            exact_app::__private::exports(&["hold_task_only"]),
            &[],
        )));
    let carrier = Carrier::start(unsafe { Library::new(inner) }.unwrap(), move |replies| {
        SkipCloseOpening {
            life: AppleLifeBackend::new(hooks),
            replies,
        }
    });
    carrier.ask(
        "hold_task_only",
        Value::list(vec![]).to_bytes(),
        vec![],
        |_| {},
    );
    assert_eq!(started_rx.recv_timeout(Duration::from_secs(3)).unwrap(), 77);
    assert!(ended.lock().unwrap().is_empty());
    // Closing the carrier drops `AppleLifeBackend` without calling `LifeBackend::close_opening`.
    carrier.close();
    assert_eq!(*ended.lock().unwrap(), vec![77]);
}

#[test]
fn apple_life_early_expiration_delivers_nonzero_task_id() {
    let (ev_tx, ev_rx) = mpsc::channel();
    let hooks = AppleLifeHooks {
        begin_task: Some(Arc::new(move |_, on_expire| {
            // Simulate iOS invoking expirationHandler synchronously before begin_task returns.
            on_expire(77);
            Ok((77, Some(1000)))
        })),
        end_task: Some(Arc::new(|_| {})),
    };
    let lib = test_library();
    let carrier = Carrier::start(lib, move |replies| {
        compose_apple_services(NoNetwork(replies.clone()), replies, Some(hooks), None)
    });
    carrier.ask(
        "life_check",
        Value::list(vec![]).to_bytes(),
        vec![],
        move |ans| {
            let _ = ev_tx.send(ans);
        },
    );
    // Feed two more events so `life_check`'s 3-event stream finishes.
    std::thread::sleep(Duration::from_millis(20));
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::FOREGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    let ans = ev_rx.recv_timeout(Duration::from_secs(3)).unwrap().unwrap();
    let text = Value::from_bytes(ans.bytes())
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    carrier.close();
    assert!(
        text.contains("TaskExpiring(77)"),
        "early expiration must deliver TaskExpiring(77), got `{text}`"
    );
}

#[test]
fn swift_bridge_begin_task_early_expire_on_false_frees_once() {
    use bridge::{
        config_from_swift, BytesDoneCb, ExactAppleServicesHooks, ExpireCb, PlatformDropCb,
        PlatformInvokeCb,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    unsafe extern "C" fn noop_release(_: *mut c_void) {}
    unsafe extern "C" fn noop_end(_: *mut c_void, _: u64) {}
    unsafe extern "C" fn noop_make_la(
        _: *mut c_void,
        _: u64,
        _: u64,
        _: u8,
        _: *const u8,
        _: usize,
    ) -> *const c_void {
        std::ptr::null()
    }
    unsafe extern "C" fn noop_cancel(_: *mut c_void, _: u64, _: u64) {}
    unsafe extern "C" fn noop_pick(
        _: *mut c_void,
        _: u64,
        _: u64,
        _: bool,
        _: bool,
        _: bool,
        _: *const u8,
        _: usize,
        _: *mut c_void,
        _: BytesDoneCb,
    ) {
    }
    unsafe extern "C" fn noop_open(
        _: *mut c_void,
        _: *const u8,
        _: usize,
        _: bool,
        _: *mut u64,
        _: *mut c_void,
        _: BytesDoneCb,
    ) -> bool {
        false
    }
    unsafe extern "C" fn noop_bg(
        _: *mut c_void,
        _: u8,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
        _: i64,
        _: bool,
        _: bool,
        _: *mut c_void,
        _: BytesDoneCb,
    ) -> bool {
        false
    }
    unsafe extern "C" fn fire_then_fail(
        _: *mut c_void,
        _: *const u8,
        _: usize,
        ctx: *mut c_void,
        on_expire: ExpireCb,
        _: *mut u64,
        _: *mut i64,
    ) -> bool {
        // Simulate early expiration firing AND begin_task subsequently failing (e.g. concurrent stop).
        on_expire(ctx, true, 55);
        false
    }
    unsafe extern "C" fn drop_then_fail(
        _: *mut c_void,
        _: *const u8,
        _: usize,
        ctx: *mut c_void,
        on_expire: ExpireCb,
        _: *mut u64,
        _: *mut i64,
    ) -> bool {
        on_expire(ctx, false, 0);
        false
    }

    struct DropCounter(Arc<AtomicUsize>);
    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    for (begin_fn, expect_fired) in [(fire_then_fail as _, 55u64), (drop_then_fail as _, 0u64)] {
        unsafe extern "C" fn noop_platform_main(
            _: *mut c_void,
            ctx: *mut c_void,
            _: PlatformInvokeCb,
            drop_cb: PlatformDropCb,
            done_ctx: *mut c_void,
            done: BytesDoneCb,
        ) {
            drop_cb(ctx);
            done(done_ctx, true, std::ptr::null(), 0);
        }

        let hooks = ExactAppleServicesHooks {
            release_host: noop_release,
            begin_task: begin_fn,
            end_task: noop_end,
            make_la_context: noop_make_la,
            cancel_la: noop_cancel,
            pick_files: noop_pick,
            cancel_pick: noop_cancel,
            open_picked: noop_open,
            release_picked: noop_end,
            bg_op: noop_bg,
            platform_main: noop_platform_main,
        };
        let cfg = unsafe {
            config_from_swift(
                std::ptr::null_mut(),
                hooks,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        let drops = Arc::new(AtomicUsize::new(0));
        let fired = Arc::new(AtomicUsize::new(0));
        let guard = DropCounter(drops.clone());
        let fired_c = fired.clone();
        let res = (cfg.life.unwrap().begin_task.unwrap())(
            "test",
            Box::new(move |tid| {
                let _keep = &guard;
                fired_c.store(tid as usize, Ordering::SeqCst);
            }),
        );
        assert!(res.is_err());
        assert_eq!(
            drops.load(Ordering::SeqCst),
            1,
            "expire_ctx must be dropped strictly once"
        );
        assert_eq!(fired.load(Ordering::SeqCst), expect_fired as usize);
    }
}
