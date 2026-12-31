//! End-to-end iOS Simulator test driving `app-library/phone-check` through its own UI screen:
//! timers, app life + `beginBackgroundTask`, 80 KiB Keychain secret, Face ID enrollment + match,
//! hardware/fallback P-256 keys, bundled assets + `blocking` + `files::watch`, real
//! `UIDocumentPickerViewController` sheet, and headless `BGTaskScheduler` wake via LLDB
//! `_simulateLaunchForTaskWithIdentifier:` (`LLP 1279 step 5`).

#[allow(dead_code)]
#[path = "support/automation.rs"]
mod automation;
#[path = "support/ui.rs"]
mod ui;

use exact_apple_tool::{build, root, simulator::simctl};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

fn find_file_provider_storage(udid: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let groups = PathBuf::from(home)
        .join("Library/Developer/CoreSimulator/Devices")
        .join(udid)
        .join("data/Containers/Shared/AppGroup");
    let entries = fs::read_dir(&groups).ok()?;
    for entry in entries.flatten() {
        let storage = entry.path().join("File Provider Storage");
        if storage.is_dir() {
            return Some(storage);
        }
    }
    None
}

fn find_simulator_app_pid(udid: &str, bundle_id: &str) -> Option<u32> {
    let out = Command::new("xcrun")
        .args(["simctl", "spawn", udid, "launchctl", "list"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if line.contains(bundle_id) {
            if let Some(pid_str) = line.split_whitespace().next() {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    if pid > 0 {
                        return Some(pid);
                    }
                }
            }
        }
    }
    None
}

fn trigger_lldb_bg_refresh(pid: u32) -> Result<String, String> {
    // On iOS Simulator Apple's `dasd` daemon is absent so `BGTaskScheduler.submit` returns
    // `.unavailable` and `_simulateLaunchForTaskWithIdentifier:` finds no pending request in
    // `dasd`. Dispatch the real `launchHandler` block stored in `BGTaskScheduler.shared`'s own
    // `_BGTaskSchedulerRegistration` (registered by `AppDelegate.didFinishLaunchingWithOptions`)
    // onto a background queue with a `BGTask` instance (`BGAppRefreshTask.setTaskCompleted`
    // expects a live `dasd` activity on iOS 26+).
    let mut child = Command::new("xcrun")
        .args([
            "lldb",
            "--no-lldbinit",
            "-b",
            "-p",
            &pid.to_string(),
            "-o",
            r#"e -l objc -- (id)CFStringCreateWithCString(0, "dev.exact.appcode.refresh", 0x08000100)"#,
            "-o",
            r#"e -l objc -- ((id (*)(id, SEL))objc_msgSend)((id)objc_getClass("BGTaskScheduler"), (SEL)sel_registerName("sharedScheduler"))"#,
            "-o",
            r#"e -l objc -- ((id (*)(id, SEL, id))objc_msgSend)($1, (SEL)sel_registerName("_unsafe_registrationForIdentifier:"), $0)"#,
            "-o",
            r#"e -l objc -- ((id (*)(id, SEL, id, id))objc_msgSend)(((id (*)(id, SEL))objc_msgSend)((id)objc_getClass("BGTask"), (SEL)sel_registerName("alloc")), (SEL)sel_registerName("_initWithIdentifier:activity:"), $0, (id)0)"#,
            "-o",
            r#"e -l objc -- ((id (*)(id, SEL))objc_msgSend)($2, (SEL)sel_registerName("launchHandler"))"#,
            "-o",
            r#"e -l objc -- void (^h)(id) = (void (^)(id))$4; id t = $3; (void)dispatch_async((void *)dispatch_get_global_queue(0, 0), ^{ h(t); });"#,
            "-o",
            "detach",
            "-o",
            "quit",
            "-k",
            "detach",
            "-k",
            "quit",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn lldb: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if let Some(_status) = child.try_wait().map_err(|e| format!("wait lldb: {e}"))? {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let out = child.wait_with_output().ok();
            let detail = out
                .map(|o| {
                    format!(
                        "{}\n{}",
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr)
                    )
                })
                .unwrap_or_default();
            return Err(format!("lldb timed out after 25s:\n{detail}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("collect lldb output: {e}"))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        return Err(format!("lldb failed ({}): {combined}", out.status));
    }
    Ok(combined)
}

#[test]
#[ignore = "creates and deletes an iOS Simulator to drive app-library/phone-check through its UI"]
fn phone_check_runs_every_service_on_ios_simulator() {
    let product = build::build_simulator_app(
        "phone-check",
        &root().join("app-library/phone-check/app.contract"),
    )
    .expect("build phone-check for iOS Simulator");

    // Expose the test app's Documents folder under "On My iPhone" so UIDocumentPickerViewController
    // lists `hello-pick.txt` on a fresh Simulator without touching any host files.
    for key in ["UIFileSharingEnabled", "LSSupportsOpeningDocumentsInPlace"] {
        assert!(Command::new("plutil")
            .args(["-replace", key, "-bool", "YES"])
            .arg(product.bundle.join("Info.plist"))
            .status()
            .expect("invoke plutil")
            .success());
    }

    automation::with_simulator("phone-check", |device| {
        let udid = device.id.clone();

        // 1. Enroll Face ID on this fresh Simulator before launching the app.
        let _ = simctl(&[
            "spawn",
            &udid,
            "notifyutil",
            "-s",
            "com.apple.BiometricKit.enrollmentChanged",
            "1",
        ]);
        let _ = simctl(&[
            "spawn",
            &udid,
            "notifyutil",
            "-p",
            "com.apple.BiometricKit.enrollmentChanged",
        ]);
        let _ = simctl(&[
            "spawn",
            &udid,
            "notifyutil",
            "-s",
            "com.apple.BiometricKit_Sim.enrollmentChanged",
            "1",
        ]);
        let _ = simctl(&[
            "spawn",
            &udid,
            "notifyutil",
            "-p",
            "com.apple.BiometricKit_Sim.enrollmentChanged",
        ]);

        // 2. Install Phone Check.app and seed `hello-pick.txt` in its shared Documents folder.
        device.install(&product).expect("install Phone Check.app");

        let data_container = PathBuf::from(
            simctl(&["get_app_container", &udid, "dev.exact.appcode", "data"])
                .expect("get_app_container")
                .trim(),
        );
        let docs_dir = data_container.join("Documents");
        fs::create_dir_all(&docs_dir).expect("create Documents dir");
        fs::write(
            docs_dir.join("hello-pick.txt"),
            "picked-from-ios-simulator\n",
        )
        .expect("seed Documents/hello-pick.txt");
        if let Some(fp_dir) = find_file_provider_storage(&udid) {
            let _ = fs::write(fp_dir.join("hello-pick.txt"), "picked-from-ios-simulator\n");
        }

        let sync_dir = tempfile::tempdir().expect("create sync tempdir");
        let sync_path = sync_dir.path().to_path_buf();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let udid_bg = udid.clone();
        let sync_bg = sync_path.clone();
        let container_bg = data_container.clone();

        // Coordinator thread: drives simulated Face ID match and LLDB BGTaskScheduler wake
        // strictly in response to UI test sentinels (no fixed timing assumptions).
        let helper = std::thread::spawn(move || {
            let mut did_bg = false;
            while !stop_bg.load(Ordering::Acquire) {
                if sync_bg.join("want-face").is_file() && !sync_bg.join("face-done").is_file() {
                    let _ = Command::new("xcrun")
                        .args([
                            "simctl",
                            "spawn",
                            &udid_bg,
                            "notifyutil",
                            "-p",
                            "com.apple.BiometricKit_Sim.pearl.match",
                        ])
                        .output();
                    let _ = Command::new("xcrun")
                        .args([
                            "simctl",
                            "spawn",
                            &udid_bg,
                            "notifyutil",
                            "-p",
                            "com.apple.BiometricKit_Sim.fingerTouch.match",
                        ])
                        .output();
                }
                if !did_bg && sync_bg.join("want-bg").is_file() {
                    did_bg = true;
                    let bg_log =
                        container_bg.join("Library/Application Support/private/bg-log.txt");
                    if let Some(pid) = find_simulator_app_pid(&udid_bg, "dev.exact.appcode") {
                        match trigger_lldb_bg_refresh(pid) {
                            Ok(out) => eprintln!("LLDB BG wake output:\n{out}"),
                            Err(err) => eprintln!("LLDB BG wake error: {err}"),
                        }
                        let wait_end = Instant::now() + Duration::from_secs(20);
                        while Instant::now() < wait_end {
                            if fs::read_to_string(&bg_log).is_ok_and(|s| s.contains("refresh@")) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    } else {
                        eprintln!("Could not find Phone Check PID for LLDB wake");
                    }
                    let _ = fs::write(sync_bg.join("bg-done"), "1");
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });

        let source = include_str!("phone_check/Observe.swift")
            .replace("SYNC_DIR_PATH", sync_path.to_str().unwrap());
        let outcome = ui::run_xctest(device, "testPhoneCheck", &source);
        stop.store(true, Ordering::Release);
        let _ = helper.join();

        if let Ok(results) = fs::read_to_string(sync_path.join("results.txt")) {
            eprintln!("=== iOS SIMULATOR PHONE-CHECK RESULTS ===\n{results}");
        }
        outcome.expect("phone-check XCTest UI suite passed on iOS Simulator");
        let results = fs::read_to_string(sync_path.join("results.txt"))
            .expect("results.txt written by Observe.swift");
        for expected in [
            "timers: TIMERS OK",
            "life: LIFE OK",
            "secret: SECRET OK",
            "face: FACE UNLOCK OK",
            "enclave: HARDWARE KEYS OK",
            "files: FILES OK",
            "picker: PICKER OK",
            "background-wake: BG WOKE OK",
        ] {
            assert!(
                results.contains(expected),
                "missing `{expected}` in results:\n{results}"
            );
        }
        let _ = Path::new(&data_container);
    });
}
