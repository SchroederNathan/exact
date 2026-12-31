//! Host integration tests for Android compiled app-code Step 5a services (LLP 1279 step 5).
#![cfg(all(
    exact_app_library,
    any(
        exact_app_timers,
        exact_app_life,
        exact_app_library_secrets,
        exact_app_files,
        exact_app_background
    )
))]

use exact_android::library_services::{
    compose_android_services, run_android_background_task, AndroidBackgroundHooks,
    ANDROID_BEGIN_BG_TASK_REFUSAL,
};
use exact_app::{background, files, life, secrets, Error, Instant};
use exact_library_session::{
    abi,
    background::BackgroundCancel,
    services::{NativeFileBackend, NativeSecretBackend},
    Carrier, Library, LifeEvent, NoNetwork,
};
use exact_plan::Value;
use exact_service_files::{
    AppFolders, DirAssetBackend, FileError, PickRequest, PickedBackend, PickedItem,
};
use exact_service_secrets::memory_keys::MemoryHardwareKeys;
use exact_service_secrets::native::{
    GrantedSecrets, NativeSecretStore, SecretError, SecretOptions,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct AndroidTestSecrets(Mutex<BTreeMap<String, Vec<u8>>>);

impl NativeSecretStore for AndroidTestSecrets {
    fn read(&self, name: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }
    fn write(&self, name: &str, value: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        self.0
            .lock()
            .unwrap()
            .insert(name.to_owned(), value.to_vec());
        Ok(())
    }
    fn delete(&self, name: &str, _: &SecretOptions) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

struct SafTestPicker(Arc<Mutex<Vec<u64>>>);

impl PickedBackend for SafTestPicker {
    fn pick(&self, _: &PickRequest) -> Result<Vec<PickedItem>, FileError> {
        Ok(vec![PickedItem {
            lease_id: 0,
            bookmark: "content://com.android.providers/doc/42".into(),
            name: "doc.txt".into(),
            is_dir: false,
            path: None,
            fd: None,
        }])
    }
    fn open_picked(&self, uri: &str, _: bool) -> Result<PickedItem, FileError> {
        if !uri.starts_with("content://") {
            return Err(FileError::new("E_INVALID", "expected SAF content URI"));
        }
        #[cfg(unix)]
        let fd = {
            use std::os::fd::IntoRawFd;
            Some(std::fs::File::open("/dev/null").unwrap().into_raw_fd())
        };
        #[cfg(not(unix))]
        let fd = None;
        Ok(PickedItem {
            lease_id: 91,
            bookmark: uri.into(),
            name: "doc.txt".into(),
            is_dir: false,
            path: None,
            fd,
        })
    }
    fn release_picked(&self, lease_id: u64) {
        self.0.lock().unwrap().push(lease_id);
    }
}

#[derive(Default)]
struct AndroidServicesApp;

impl exact_app::__private::App for AndroidServicesApp {
    fn call(
        self: std::rc::Rc<Self>,
        source: &str,
        _: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "timers" => {
                    let t0 = Instant::now();
                    exact_app::sleep(Duration::from_millis(10)).await;
                    let r1 = exact_app::random_array::<16>();
                    let r2 = exact_app::random_array::<16>();
                    Ok(exact_app::__private::Value::Text(format!(
                        "{}:{}",
                        t0.elapsed() >= Duration::from_millis(7),
                        r1 != r2
                    ))
                    .into())
                }
                "life_refuses_bg_task" => {
                    let err = life::begin_background_task("sync").await.unwrap_err();
                    Ok(
                        exact_app::__private::Value::Text(format!("{}:{}", err.code, err.message))
                            .into(),
                    )
                }
                "life_stream" => {
                    let mut s = exact_app::life();
                    let a = s.next().await.unwrap();
                    let b = s.next().await.unwrap();
                    Ok(exact_app::__private::Value::Text(format!("{a:?}:{b:?}")).into())
                }
                "secrets" => {
                    let big = vec![0x5Au8; 80 * 1024];
                    secrets::write("token", &big).await?;
                    let read = secrets::read("token").await?.unwrap();
                    let kopts = secrets::keys::KeyOptions::new();
                    let k1 = secrets::keys::make("sign_key", &kopts).await?;
                    let k2 = secrets::keys::make("peer_key", &kopts).await?;
                    let sig = secrets::keys::sign("sign_key", b"android-msg", &kopts).await?;
                    let s1 = secrets::keys::agree("sign_key", &k2.public_key, &kopts).await?;
                    let s2 = secrets::keys::agree("peer_key", &k1.public_key, &kopts).await?;
                    Ok(exact_app::__private::Value::Text(format!(
                        "len={}:sig={}:ecdh={}",
                        read.len(),
                        !sig.is_empty(),
                        s1 == s2 && s1.len() == 32
                    ))
                    .into())
                }
                "files" => {
                    let dirs = files::dirs().await?;
                    let asset = files::asset_string("info.txt").await?;
                    let picked = files::pick(&files::PickOptions::default()).await?;
                    let opened = files::open_picked(&picked[0].token, false).await?;
                    let fd_ok = match opened.fd {
                        #[cfg(unix)]
                        Some(raw) if raw >= 0 => {
                            use std::os::fd::{FromRawFd, OwnedFd};
                            // SAFETY: `SafTestPicker::open_picked` transfers a real detached fd.
                            drop(unsafe { OwnedFd::from_raw_fd(raw) });
                            true
                        }
                        #[cfg(not(unix))]
                        None => true,
                        _ => false,
                    };
                    opened.close();
                    Ok(exact_app::__private::Value::Text(format!(
                        "has_dirs={}:asset={asset}:fd_ok={fd_ok}",
                        dirs.data.exists()
                    ))
                    .into())
                }
                "bg" => {
                    let avail = background::availability().await?;
                    background::register(
                        "sync",
                        &background::TaskSpec::refresh("bg_wake")
                            .earliest(Duration::from_secs(30))
                            .requires_network(true),
                    )
                    .await?;
                    Ok(exact_app::__private::Value::Text(avail.lifetime).into())
                }
                "bg_wake" => Ok(exact_app::__private::Value::Text("workmanager-ran".into()).into()),
                _ => Err(Error::code("E_UNKNOWN", source)),
            }
        })
    }
}

fn lib() -> Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let table = LIB.get_or_init(|| {
        exact_app::__private::library::<AndroidServicesApp>(
            exact_app::__private::exports(&[
                "timers",
                "life_refuses_bg_task",
                "life_stream",
                "secrets",
                "files",
                "bg",
                "bg_wake",
            ]),
            &[],
        )
    });
    // SAFETY: static table from `exact_app`.
    unsafe { Library::new(table) }.unwrap()
}

fn ask(carrier: &Carrier, source: &str) -> String {
    let (tx, rx) = mpsc::channel();
    carrier.ask(
        source,
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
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
fn android_host_services_timers_life_secrets_files_and_workmanager_headless_wake() {
    let tmp = tempfile::tempdir().unwrap();
    let assets_dir = tmp.path().join("assets");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::write(assets_dir.join("info.txt"), "android-asset").unwrap();
    let folders = AppFolders {
        data: tmp.path().join("files"),
        caches: tmp.path().join("cache"),
        temp: tmp.path().join("cache/tmp"),
        shared: None,
        assets: Some(assets_dir.clone()),
    };

    let grants = "secret.keep token\nsecret.keep sign_key\nsecret.keep peer_key\nbackground.sync";
    let granted = Arc::new(
        GrantedSecrets::new(
            grants,
            BTreeSet::new(),
            Arc::new(AndroidTestSecrets::default()),
            Arc::new(MemoryHardwareKeys::new()),
        )
        .unwrap(),
    );
    let released = Arc::new(Mutex::new(Vec::new()));
    let seen_interval = Arc::new(Mutex::new(None));
    let seen_interval_c = seen_interval.clone();
    let bg_hooks = AndroidBackgroundHooks {
        register: Some(Arc::new(
            move |_id, _kind, _src, earliest_ms, _net, _pwr| {
                *seen_interval_c.lock().unwrap() = earliest_ms;
                Ok(())
            },
        )),
        ..AndroidBackgroundHooks::default()
    };

    let carrier = Carrier::start(lib(), |replies| {
        compose_android_services(
            NoNetwork(replies.clone()),
            replies.clone(),
            Some((grants, bg_hooks)),
        )
        .with_secrets(NativeSecretBackend::new(granted))
        .with_files(NativeFileBackend::new(
            folders,
            Arc::new(DirAssetBackend::new(Some(assets_dir))),
            Arc::new(SafTestPicker(released.clone())),
            replies,
        ))
    });

    assert_eq!(ask(&carrier, "timers"), "true:true");
    let refusal = ask(&carrier, "life_refuses_bg_task");
    assert!(refusal.starts_with("E_UNSUPPORTED:"), "{refusal}");
    assert!(refusal.contains("JobScheduler"), "{refusal}");
    assert!(refusal.contains(ANDROID_BEGIN_BG_TASK_REFUSAL), "{refusal}");

    assert_eq!(ask(&carrier, "secrets"), "len=81920:sig=true:ecdh=true");
    assert_eq!(
        ask(&carrier, "files"),
        "has_dirs=true:asset=android-asset:fd_ok=true"
    );
    assert_eq!(ask(&carrier, "bg"), "system-relaunch");
    // Android enforces the 15-minute (900_000 ms) JobScheduler recurring floor.
    assert_eq!(*seen_interval.lock().unwrap(), Some(900_000));
    assert!(released.lock().unwrap().contains(&91));

    let (tx, rx) = mpsc::channel();
    carrier.ask(
        "life_stream",
        Value::list(Vec::new()).to_bytes(),
        Vec::new(),
        move |a| {
            let _ = tx.send(a);
        },
    );
    std::thread::sleep(Duration::from_millis(20));
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::BACKGROUND,
        task_id: 0,
    });
    carrier.push_life(LifeEvent {
        kind: abi::life_kind::MEMORY_WARNING,
        task_id: 0,
    });
    let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(
        Value::from_bytes(bytes.bytes()).unwrap().as_str(),
        Some("Background:MemoryWarning")
    );
    carrier.close();

    let out = run_android_background_task(
        lib(),
        |replies| compose_android_services(NoNetwork(replies.clone()), replies, None),
        None,
        "bg_wake",
        &[],
        Duration::from_secs(3),
        Some(BackgroundCancel::new()),
    )
    .unwrap();
    assert_eq!(
        Value::from_bytes(out.bytes()).unwrap().as_str(),
        Some("workmanager-ran")
    );
}
