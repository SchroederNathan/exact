# Phone Check (LLP 1279 Steps 5a & 5c)

Small release app (`dev.exact.appcode`) with a sibling `Cargo.toml` (`objc2`, `jni`, `windows`) exercising compiled app-code host services, device packages, platform handles, streams, and resource waking on iPhone and Android.

On startup, it runs every non-interactive probe (`timers`, `life`, `secret`, `enclave`, `files`, `background`, `packages`, `platform`, `streams`, `refresh`), prints one line per probe (`PHONE <probe> OK: <values>` or `PHONE <probe> WRONG: <values>`), and shows the same lines on screen. Buttons below also run each probe individually, including the interactive biometric unlock, document picker, and native system share sheet probes:

1. **Timers & Random** — measures 20× 5 ms `exact_app::sleep` lateness (p50/p95 in µs), `interval`, `timeout`, `now_ms`, and `random_bytes`.
2. **App Life & Finish Task** — subscribes to `exact_app::life()` and calls `life::begin_background_task` (~30 s remaining on iOS; Android 12+ JobScheduler refusal on Android).
3. **Keychain / Keystore (80 KiB)** — writes, times reading, verifies, and deletes an 80 KiB secret under `WhenUnlockedThisDeviceOnly`.
4. **Face / Biometric Unlock Prompt** — writes and reads a `UserPresence` secret displaying custom prompt words in Face ID / Touch ID / BiometricPrompt.
5. **Secure Enclave / StrongBox Keys** — creates two hardware-backed P-256 keys, reports `hardware_backed` and `strong_box`, signs a challenge, performs ECDH `agree`, and deletes them.
6. **Files, Assets, Blocking & Watch** — inspects `files::dirs()`, reads bundled `assets/probe.txt`, performs native `std::fs` I/O on `exact_app::blocking(...)`, checks `files::private`, and verifies `files::watch(...)` delivers an OS change event.
7. **Background Tasks** — reports `background::availability()`, registers refresh (`bgRefresh`) and processing (`bgProcess`) tasks, schedules a refresh request, and prints recorded headless wake timestamps.
8. **Document Picker** — opens the system document picker (`UIDocumentPickerViewController` on iOS, Storage Access Framework `ACTION_OPEN_DOCUMENT` on Android), activates the returned bookmark/URI lease via `files::open_picked`, reads its contents, and releases the lease.
9. **Device Packages (`@exact/device`)** — runs concurrent `exact_packages::device::get_info()` and `get_network()`, opens and unsubscribes `network_changes()`, and benchmarks 30 package calls against a direct platform call.
10. **Platform Handles (`objc2` / `jni` / `windows`)** — calls `exact_app::platform::main_thread(|p| ..)` to read battery level, set and restore screen brightness, and prepare or present the native system share sheet (`UIActivityViewController` on iOS, `Intent.createChooser` on Android, `IDataTransferManagerInterop::ShowShareUIForWindow` on Windows).
11. **Streams to a Screen** — drives live `Stream<Price>` at 1, 100, and 10,000 values/s from a worker thread alongside `EveryStream<f64>`, zero-copy `Stream<Table<StreamRow>>`, and zero-copy `Stream<Bytes>`.
12. **Resource Refresh** — verifies `exact_app::refresh("refreshProbe")` on the turn thread and `Refresher::refresh` from a worker thread.

## Run the daily checks locally

Run these commands from the repository root on an Apple silicon Mac. Each test
creates its own device and deletes it after the run. The iOS test uses Xcode
and an installed iOS simulator runtime.

```sh
cargo test -p exact-apple-tool --test phone_check_simulator -- --ignored --nocapture
```

For Android, install the Android Emulator and an arm64 system image for
Android 36.1 with Google Play or Android 36 with Google APIs. The test builds
a release APK with the local CLI.

```sh
cargo test -p exact-android --test phone_check_emulator -- --ignored --nocapture
```

The separate macOS benchmark measures timer lateness and secret reads.
Running it writes to the login keychain. To compile it without running it, use
`cargo build -p exact-library-session --example bench_services --features timers,secrets`.

## Build and install

From `app-library/phone-check/`:

```sh
# iOS Simulator release
exact build ios --sdk simulator --release --out ../../target/phone-check/ios

# Android release APK (signed with the local test key)
exact build android --release --out ../../target/phone-check/android
```
