use exact_app::{secrets, Error};
use exact_library_session::{
    abi,
    services::{NativeSecretBackend, OsTimerBackend, ServiceBundle},
    Carrier, Library, NoNetwork,
};
use exact_plan::Value;
use exact_service_secrets::native::{
    GrantedSecrets, NativeSecretStore, SecretError, SecretOptions, UnsupportedHardwareKeys,
};
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::ptr::null;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(Default)]
struct BenchApp;

impl exact_app::__private::App for BenchApp {
    fn call(
        self: std::rc::Rc<Self>,
        source: &str,
        _: Vec<exact_app::__private::Value>,
        _: Vec<exact_app::__private::RawTable>,
    ) -> exact_app::__private::Answering {
        let source = source.to_owned();
        Box::pin(async move {
            match source.as_str() {
                "sleep5" => {
                    exact_app::sleep(Duration::from_millis(5)).await;
                    Ok(exact_app::__private::Value::Unit.into())
                }
                "read_secret" => {
                    let bytes = secrets::read("bench_key").await?.unwrap_or_default();
                    Ok(exact_app::__private::Value::Number(bytes.len() as f64).into())
                }
                other => Err(Error::code("E_UNKNOWN", other)),
            }
        })
    }
}

fn bench_lib() -> Library {
    static LIB: std::sync::OnceLock<abi::Library> = std::sync::OnceLock::new();
    let table = LIB.get_or_init(|| {
        exact_app::__private::library::<BenchApp>(
            exact_app::__private::exports(&["sleep5", "read_secret"]),
            &[],
        )
    });
    // SAFETY: static ABI table generated for `BenchApp`.
    unsafe { Library::new(table) }.unwrap()
}

fn pct(sorted: &[u128], num: usize, den: usize) -> u128 {
    let idx = (sorted.len().saturating_sub(1) * num) / den;
    sorted[idx]
}

pub(super) fn bench_timer_lateness_vs_direct_kqueue() {
    let target = Duration::from_millis(5);
    let target_ns = target.as_nanos() as isize;

    let kq = unsafe { libc::kqueue() };
    assert!(kq >= 0, "kqueue failed");

    let run_direct = || -> u128 {
        let start = Instant::now();
        let ev = libc::kevent {
            ident: 1,
            filter: libc::EVFILT_TIMER,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_NSECONDS | libc::NOTE_CRITICAL,
            data: target_ns,
            udata: std::ptr::null_mut(),
        };
        let mut out = libc::kevent {
            ident: 0,
            filter: 0,
            flags: 0,
            fflags: 0,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        let n = unsafe { libc::kevent(kq, &ev, 1, &mut out, 1, std::ptr::null()) };
        assert_eq!(n, 1, "direct kevent timer failed");
        start.elapsed().as_micros()
    };

    let carrier = Carrier::start(bench_lib(), |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies.clone())
            .with_timers(OsTimerBackend::new(replies))
    });
    let run_exact = || -> u128 {
        let start = Instant::now();
        let (tx, rx) = mpsc::channel();
        carrier.ask(
            "sleep5",
            Value::list(vec![]).to_bytes(),
            vec![],
            move |ans| {
                let _ = tx.send(ans);
            },
        );
        rx.recv().unwrap().unwrap();
        start.elapsed().as_micros()
    };

    for _ in 0..10 {
        let _ = run_direct();
        let _ = run_exact();
    }

    let n = 150usize;
    let mut direct_total = Vec::with_capacity(n);
    let mut exact_total = Vec::with_capacity(n);
    for _ in 0..n {
        direct_total.push(run_direct());
        exact_total.push(run_exact());
    }

    carrier.close();
    unsafe { libc::close(kq) };

    direct_total.sort_unstable();
    exact_total.sort_unstable();
    let direct_late: Vec<u128> = direct_total
        .iter()
        .map(|&t| t.saturating_sub(5_000))
        .collect();
    let exact_late: Vec<u128> = exact_total
        .iter()
        .map(|&t| t.saturating_sub(5_000))
        .collect();

    let d50 = pct(&direct_total, 50, 100);
    let e50 = pct(&exact_total, 50, 100);
    let delta_pct = ((e50 as f64 - d50 as f64) / d50 as f64) * 100.0;
    println!(
        "TIMER_BENCH n={n} target=5000us | direct total p50={d50}us p95={}us p99={}us (lateness p50={}us p95={}us) | exact total p50={e50}us p95={}us p99={}us (lateness p50={}us p95={}us) | p50_delta={:+}us ({:+.2}%)",
        pct(&direct_total, 95, 100),
        pct(&direct_total, 99, 100),
        pct(&direct_late, 50, 100),
        pct(&direct_late, 95, 100),
        pct(&exact_total, 95, 100),
        pct(&exact_total, 99, 100),
        pct(&exact_late, 50, 100),
        pct(&exact_late, 95, 100),
        e50 as i128 - d50 as i128,
        delta_pct,
    );
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    static kCFBooleanTrue: *const c_void;
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFDataCreate(alloc: *const c_void, bytes: *const u8, len: isize) -> *const c_void;
    fn CFDataGetLength(data: *const c_void) -> isize;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(value: *const c_void);
}

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecClass: *const c_void;
    static kSecClassGenericPassword: *const c_void;
    static kSecAttrService: *const c_void;
    static kSecAttrAccount: *const c_void;
    static kSecValueData: *const c_void;
    static kSecReturnData: *const c_void;
    static kSecMatchLimit: *const c_void;
    static kSecMatchLimitOne: *const c_void;
    fn SecItemCopyMatching(query: *const c_void, result: *mut *const c_void) -> i32;
    fn SecItemAdd(attributes: *const c_void, result: *mut *const c_void) -> i32;
    fn SecItemDelete(query: *const c_void) -> i32;
}

struct LegacyMacKeychain {
    service: String,
}

impl LegacyMacKeychain {
    fn cf_str(s: &str) -> *const c_void {
        unsafe { CFStringCreateWithBytes(null(), s.as_ptr(), s.len() as isize, 0x0800_0100, 0) }
    }
    fn cf_dict(pairs: &[(*const c_void, *const c_void)]) -> *const c_void {
        let (k, v): (Vec<_>, Vec<_>) = pairs.iter().copied().unzip();
        unsafe {
            CFDictionaryCreate(
                null(),
                k.as_ptr(),
                v.as_ptr(),
                pairs.len() as isize,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            )
        }
    }
    fn raw_read(&self, acct: &str) -> Result<Option<Vec<u8>>, i32> {
        let svc = Self::cf_str(&self.service);
        let acc = Self::cf_str(acct);
        let query = unsafe {
            Self::cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc),
                (kSecAttrAccount, acc),
                (kSecReturnData, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
            ])
        };
        let mut found: *const c_void = null();
        let status = unsafe { SecItemCopyMatching(query, &mut found) };
        unsafe {
            CFRelease(query);
            CFRelease(acc);
            CFRelease(svc);
        }
        if status == -25300 {
            return Ok(None);
        }
        if status != 0 {
            return Err(status);
        }
        let bytes = unsafe {
            let len = CFDataGetLength(found) as usize;
            let ptr = CFDataGetBytePtr(found);
            let out = if len == 0 || ptr.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(ptr, len).to_vec()
            };
            CFRelease(found);
            out
        };
        Ok(Some(bytes))
    }
    fn raw_write(&self, acct: &str, data: &[u8]) -> Result<(), i32> {
        let _ = self.raw_delete(acct);
        let svc = Self::cf_str(&self.service);
        let acc = Self::cf_str(acct);
        let val = unsafe { CFDataCreate(null(), data.as_ptr(), data.len() as isize) };
        let attrs = unsafe {
            Self::cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc),
                (kSecAttrAccount, acc),
                (kSecValueData, val),
            ])
        };
        let status = unsafe { SecItemAdd(attrs, std::ptr::null_mut()) };
        unsafe {
            CFRelease(attrs);
            CFRelease(val);
            CFRelease(acc);
            CFRelease(svc);
        }
        if status == 0 {
            Ok(())
        } else {
            Err(status)
        }
    }
    fn raw_delete(&self, acct: &str) -> Result<(), i32> {
        let svc = Self::cf_str(&self.service);
        let acc = Self::cf_str(acct);
        let query = unsafe {
            Self::cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, svc),
                (kSecAttrAccount, acc),
            ])
        };
        let status = unsafe { SecItemDelete(query) };
        unsafe {
            CFRelease(query);
            CFRelease(acc);
            CFRelease(svc);
        }
        if status == 0 || status == -25300 {
            Ok(())
        } else {
            Err(status)
        }
    }
}

impl NativeSecretStore for LegacyMacKeychain {
    fn read(&self, name: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        self.raw_read(name)
            .map_err(|s| SecretError::new("E_KEYCHAIN", format!("OSStatus {s}")))
    }
    fn write(&self, name: &str, value: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        self.raw_write(name, value)
            .map_err(|s| SecretError::new("E_KEYCHAIN", format!("OSStatus {s}")))
    }
    fn delete(&self, name: &str, _: &SecretOptions) -> Result<(), SecretError> {
        self.raw_delete(name)
            .map_err(|s| SecretError::new("E_KEYCHAIN", format!("OSStatus {s}")))
    }
}

struct InMemStore(Vec<u8>);
impl NativeSecretStore for InMemStore {
    fn read(&self, _: &str, _: &SecretOptions) -> Result<Option<Vec<u8>>, SecretError> {
        Ok(Some(self.0.clone()))
    }
    fn write(&self, _: &str, _: &[u8], _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }
    fn delete(&self, _: &str, _: &SecretOptions) -> Result<(), SecretError> {
        Ok(())
    }
}

pub(super) fn bench_secret_read_vs_direct_sec_item() {
    let payload = vec![0x42u8; 1024];

    // 1. Measure pure Carrier + NativeSecretBackend + GrantedSecrets dispatch overhead.
    let mem_store = Arc::new(InMemStore(payload.clone()));
    let granted_mem = Arc::new(
        GrantedSecrets::new(
            "secret.keep bench_key",
            BTreeSet::new(),
            mem_store,
            Arc::new(UnsupportedHardwareKeys::new("none")),
        )
        .unwrap(),
    );
    let mem_carrier = Carrier::start(bench_lib(), move |replies| {
        ServiceBundle::new(NoNetwork(replies.clone()), replies)
            .with_secrets(NativeSecretBackend::new(granted_mem))
    });
    for _ in 0..50 {
        let (tx, rx) = mpsc::channel();
        mem_carrier.ask(
            "read_secret",
            Value::list(vec![]).to_bytes(),
            vec![],
            move |ans| {
                let _ = tx.send(ans);
            },
        );
        rx.recv().unwrap().unwrap();
    }
    let mut dispatch_ns = Vec::with_capacity(500);
    for _ in 0..500 {
        let t0 = Instant::now();
        let (tx, rx) = mpsc::channel();
        mem_carrier.ask(
            "read_secret",
            Value::list(vec![]).to_bytes(),
            vec![],
            move |ans| {
                let _ = tx.send(ans);
            },
        );
        rx.recv().unwrap().unwrap();
        dispatch_ns.push(t0.elapsed().as_nanos());
    }
    mem_carrier.close();
    dispatch_ns.sort_unstable();
    println!(
        "SECRET_DISPATCH_OVERHEAD n=500 size=1024B | p50={:.2}us p95={:.2}us p99={:.2}us",
        pct(&dispatch_ns, 50, 100) as f64 / 1_000.0,
        pct(&dispatch_ns, 95, 100) as f64 / 1_000.0,
        pct(&dispatch_ns, 99, 100) as f64 / 1_000.0,
    );

    // 2. Measure live macOS Keychain SecItemCopyMatching directly vs through Exact Carrier.
    let service = format!("dev.exact.bench.secrets.{}", std::process::id());
    let kc = Arc::new(LegacyMacKeychain { service });
    match kc.raw_write("bench_key", &payload) {
        Ok(()) => {
            let granted_kc = Arc::new(
                GrantedSecrets::new(
                    "secret.keep bench_key",
                    BTreeSet::new(),
                    kc.clone(),
                    Arc::new(UnsupportedHardwareKeys::new("none")),
                )
                .unwrap(),
            );
            let kc_carrier = Carrier::start(bench_lib(), move |replies| {
                ServiceBundle::new(NoNetwork(replies.clone()), replies)
                    .with_secrets(NativeSecretBackend::new(granted_kc))
            });
            for _ in 0..10 {
                assert_eq!(kc.raw_read("bench_key").unwrap().unwrap().len(), 1024);
                let (tx, rx) = mpsc::channel();
                kc_carrier.ask(
                    "read_secret",
                    Value::list(vec![]).to_bytes(),
                    vec![],
                    move |ans| {
                        let _ = tx.send(ans);
                    },
                );
                rx.recv().unwrap().unwrap();
            }
            let n = 150usize;
            let mut direct_us = Vec::with_capacity(n);
            let mut exact_us = Vec::with_capacity(n);
            for _ in 0..n {
                let t0 = Instant::now();
                let got = kc.raw_read("bench_key").unwrap().unwrap();
                assert_eq!(got.len(), 1024);
                direct_us.push(t0.elapsed().as_micros());

                let t1 = Instant::now();
                let (tx, rx) = mpsc::channel();
                kc_carrier.ask(
                    "read_secret",
                    Value::list(vec![]).to_bytes(),
                    vec![],
                    move |ans| {
                        let _ = tx.send(ans);
                    },
                );
                rx.recv().unwrap().unwrap();
                exact_us.push(t1.elapsed().as_micros());
            }
            kc_carrier.close();
            let _ = kc.raw_delete("bench_key");
            direct_us.sort_unstable();
            exact_us.sort_unstable();
            let d50 = pct(&direct_us, 50, 100);
            let e50 = pct(&exact_us, 50, 100);
            let pct_over = ((e50 as f64 - d50 as f64) / d50.max(1) as f64) * 100.0;
            println!(
                "SECRET_KEYCHAIN_BENCH n={n} size=1024B | direct SecItemCopyMatching p50={d50}us p95={}us p99={}us | exact_app::secrets::read p50={e50}us p95={}us p99={}us | overhead={:+}us ({:+.2}%)",
                pct(&direct_us, 95, 100),
                pct(&direct_us, 99, 100),
                pct(&exact_us, 95, 100),
                pct(&exact_us, 99, 100),
                e50 as i128 - d50 as i128,
                pct_over,
            );
        }
        Err(status) => {
            println!(
                "SECRET_KEYCHAIN_BENCH skipped live login keychain write (OSStatus {status}); dispatch overhead measured above."
            );
        }
    }
}
