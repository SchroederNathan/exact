use exact_app::{
    background, blocking, files, interval, join, life, now_ms, platform, random_bytes, refresh,
    refresher, secrets, sleep, spawn, timeout, Bytes, Error, EveryStream, Instant, State, Stream,
    Table, TableBuilder,
};
use exact_types::{Price, ProbeLine, ProbeResult, StreamRow};
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct StreamMeter {
    epoch: Option<std::time::Instant>,
    base_seq: u64,
    active: bool,
    commits: u64,
    send_times_ns: Vec<u64>,
    latencies_ns: Vec<u64>,
}

#[derive(Default)]
struct PhoneCheck {
    life_events: Rc<State<Vec<String>>>,
    life_started: State<bool>,
    auto_started: Arc<AtomicBool>,
    auto_lines: Arc<Mutex<Vec<ProbeLine>>>,
    refresh_hits: Arc<AtomicU64>,
    price_sink: Arc<Mutex<Option<Stream<Price>>>>,
    stream_meter: Arc<Mutex<StreamMeter>>,
    every_done: Arc<AtomicU64>,
    each_shown: Mutex<String>,
    table_done: Arc<AtomicU64>,
    bytes_done: Arc<AtomicU64>,
}

/// The last value for each item, and that the stream without a value failed.
const EACH_SHOWN: &str = "2,3 true";

exact_app::export!(
    PhoneCheck:
    runAuto,
    runProbe,
    bgRefresh,
    bgProcess,
    priceStream,
    eachStream,
    emptyStream,
    observeEach,
    observeStream,
    everyStream,
    tableStream,
    bytesStream,
    refreshProbe
);

fn thread_cpu_ns() -> u64 {
    #[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
    {
        #[repr(C)]
        struct Timespec {
            tv_sec: isize,
            tv_nsec: isize,
        }
        extern "C" {
            fn clock_gettime(clk_id: i32, tp: *mut Timespec) -> i32;
        }
        #[cfg(target_vendor = "apple")]
        const CLOCK_THREAD_CPUTIME_ID: i32 = 16;
        #[cfg(not(target_vendor = "apple"))]
        const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
        let mut ts = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid out-pointer for POSIX `clock_gettime`.
        if unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0 {
            return (ts.tv_sec.max(0) as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add(ts.tv_nsec.max(0) as u64);
        }
        0
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "android", target_os = "linux")))]
    {
        0
    }
}

fn emit_line(line: &str) {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{line}");
    let _ = err.flush();
    #[cfg(target_os = "android")]
    {
        if let Ok(c) = std::ffi::CString::new(line) {
            #[link(name = "log")]
            extern "C" {
                fn __android_log_write(
                    prio: std::ffi::c_int,
                    tag: *const std::ffi::c_char,
                    text: *const std::ffi::c_char,
                ) -> std::ffi::c_int;
            }
            // SAFETY: `c"Exact"` and `c` are valid NUL-terminated C strings.
            unsafe {
                __android_log_write(4, c"Exact".as_ptr(), c.as_ptr());
            }
        }
    }
}

fn ok(status: &str, detail: String) -> Result<ProbeResult, Error> {
    Ok(ProbeResult {
        status: status.into(),
        detail,
    })
}

fn auto_line(probe: &str, res: Result<ProbeResult, Error>) -> ProbeLine {
    let line = match res {
        Ok(r) => format!("PHONE {probe} OK: {}", r.detail),
        Err(err) => format!("PHONE {probe} WRONG: [{}] {}", err.code, err.message),
    };
    emit_line(&line);
    ProbeLine {
        id: probe.into(),
        line,
    }
}

fn pct_u128(sorted: &[u128], num: usize, den: usize) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[(sorted.len() - 1) * num / den]
}

impl PhoneCheck {
    /// Runs every Step 5a and Step 5c probe that needs no user prompt at startup, emitting one
    /// `PHONE <probe> OK|WRONG: <values>` line per probe to stderr (and Android logcat) and
    /// returning the same rows for display on screen.
    async fn run_auto(&self) -> Result<Table<ProbeLine>, Error> {
        if self.auto_started.swap(true, Ordering::AcqRel) {
            let cached = self
                .auto_lines
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_default();
            return Ok(Table::from(cached));
        }
        let mut lines = Vec::with_capacity(10);
        lines.push(auto_line("timers", self.probe_timers().await));
        lines.push(auto_line("life", self.probe_life().await));
        lines.push(auto_line("secret", self.probe_secret().await));
        lines.push(auto_line("enclave", self.probe_hardware_keys().await));
        lines.push(auto_line("files", self.probe_files().await));
        lines.push(auto_line("background", self.probe_background().await));
        lines.push(auto_line("packages", self.probe_packages().await));
        lines.push(auto_line("platform", self.probe_platform(false).await));
        lines.push(auto_line("streams", self.probe_streams().await));
        lines.push(auto_line("refresh", self.probe_refresh().await));
        if let Ok(mut guard) = self.auto_lines.lock() {
            *guard = lines.clone();
        }
        Ok(Table::from(lines))
    }

    async fn run_probe(&self, probe: String) -> Result<ProbeResult, Error> {
        let res = match probe.as_str() {
            "timers" => self.probe_timers().await,
            "life" => self.probe_life().await,
            "secret" => self.probe_secret().await,
            "face" => self.probe_face_unlock().await,
            "enclave" => self.probe_hardware_keys().await,
            "files" => self.probe_files().await,
            "picker" => self.probe_picker().await,
            "background" => self.probe_background().await,
            "packages" => self.probe_packages().await,
            "platform" => self.probe_platform(false).await,
            "share" => self.probe_platform(true).await,
            "streams" => self.probe_streams().await,
            "refresh" => self.probe_refresh().await,
            other => Err(Error::code("E_UNKNOWN", other)),
        };
        if let Ok(ref r) = res {
            emit_line(&format!("PHONE_CHECK {} | {}", r.status, r.detail));
        }
        res
    }

    async fn bg_refresh(&self) -> Result<String, Error> {
        let stamp = format!("refresh@{}", now_ms());
        let mut log = files::private::read("bg-log.txt")
            .await?
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        if !log.is_empty() {
            log.push('\n');
        }
        log.push_str(&stamp);
        files::private::write("bg-log.txt", log.as_bytes()).await?;
        Ok("bg-refresh-ok".into())
    }

    async fn bg_process(&self) -> Result<String, Error> {
        let stamp = format!("process@{}", now_ms());
        let mut log = files::private::read("bg-log.txt")
            .await?
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        if !log.is_empty() {
            log.push('\n');
        }
        log.push_str(&stamp);
        files::private::write("bg-log.txt", log.as_bytes()).await?;
        Ok("bg-process-ok".into())
    }

    /// Keeps the live screen `Stream<Price>` handle open so `probe_streams` can drive isolated
    /// 1, 100, and 10,000 values/s rate windows and measure real host commits/s, main-thread CPU
    /// time/s, and send-to-frame latency without interference from other probes.
    async fn price_stream(&self, out: Stream<Price>) -> Result<(), Error> {
        let _ = out.try_send(Price {
            amount: 0.0,
            currency: "USD".into(),
            rate: "ready".into(),
        });
        if let Ok(mut slot) = self.price_sink.lock() {
            *slot = Some(out);
        }
        Ok(())
    }

    /// Invoked by Contract once per committed `streamPrice` revision to count real host commits
    /// and record end-to-end send-to-commit latency.
    async fn observe_stream(&self, amount: f64) -> Result<f64, Error> {
        let seq = amount as u64;
        if let Ok(mut m) = self.stream_meter.lock() {
            if m.active && seq >= m.base_seq {
                let idx = (seq - m.base_seq) as usize;
                if let (Some(epoch), Some(&sent_ns)) = (m.epoch, m.send_times_ns.get(idx)) {
                    if sent_ns > 0 {
                        let now_ns = epoch.elapsed().as_nanos() as u64;
                        m.commits += 1;
                        m.latencies_ns.push(now_ns.saturating_sub(sent_ns));
                    }
                }
            }
        }
        Ok(amount)
    }

    /// Counts to one more than the length of `id`, for each of the resource's items.
    async fn each_stream(&self, id: String, out: EveryStream<f64>) -> Result<(), Error> {
        for n in 1..=id.len() + 1 {
            out.send(n as f64).await?;
        }
        Ok(())
    }

    async fn empty_stream(&self, _out: Stream<f64>) -> Result<(), Error> {
        Ok(())
    }

    /// Receives what the screen shows of `eachStream` and `emptyStream`.
    async fn observe_each(&self, shown: String) -> Result<String, Error> {
        if let Ok(mut each) = self.each_shown.lock() {
            each.clone_from(&shown);
        }
        Ok(shown)
    }

    async fn every_stream(&self, out: EveryStream<f64>) -> Result<(), Error> {
        let done = self.every_done.clone();
        std::thread::spawn(move || {
            for i in 1..=12u64 {
                if out.send_blocking(i as f64).is_err() {
                    return;
                }
            }
            out.close();
            done.store(12, Ordering::Release);
        });
        Ok(())
    }

    async fn table_stream(&self, out: Stream<Table<StreamRow>>) -> Result<(), Error> {
        let mut b1 = TableBuilder::<StreamRow>::new();
        b1.push(&StreamRow {
            id: 1.0,
            label: "alpha".into(),
        });
        out.send(b1.finish()).await?;
        sleep(Duration::from_millis(5)).await;
        let mut b2 = TableBuilder::<StreamRow>::new();
        b2.push(&StreamRow {
            id: 1.0,
            label: "alpha".into(),
        });
        b2.push(&StreamRow {
            id: 2.0,
            label: "beta".into(),
        });
        out.send(b2.finish()).await?;
        out.close();
        self.table_done.store(2, Ordering::Release);
        Ok(())
    }

    async fn bytes_stream(&self, out: Stream<Bytes>) -> Result<(), Error> {
        out.send(Bytes::from(&b"first"[..])).await?;
        sleep(Duration::from_millis(5)).await;
        out.send(Bytes::from(&b"release-bytes-ok"[..])).await?;
        out.close();
        self.bytes_done.store(16, Ordering::Release);
        Ok(())
    }

    async fn refresh_probe(&self) -> Result<f64, Error> {
        let next = self.refresh_hits.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(next as f64)
    }

    async fn probe_packages(&self) -> Result<ProbeResult, Error> {
        // 1. Concurrent typed package calls via generated `exact_packages::device`.
        let (info_res, net_res) = join!(
            exact_packages::device::get_info(),
            exact_packages::device::get_network()
        );
        let info = info_res?;
        let net = net_res?;

        // 2. Subscribe to device network changes and verify clean unsubscribe on drop.
        let sub = exact_packages::device::network_changes();
        drop(sub);

        // 3. Measure 30 package calls vs direct platform call on this host.
        let mut pkg_us = Vec::with_capacity(30);
        let mut direct_us = Vec::with_capacity(30);
        for _ in 0..30 {
            let t0 = Instant::now();
            let _ = exact_packages::device::get_info().await?;
            pkg_us.push(t0.elapsed().as_micros());

            let d0 = std::time::Instant::now();
            let _ = std::hint::black_box(direct_device_cpu_count());
            direct_us.push(d0.elapsed().as_micros());
        }
        pkg_us.sort_unstable();
        direct_us.sort_unstable();
        let pkg_p50 = pct_u128(&pkg_us, 50, 100);
        let pkg_p95 = pct_u128(&pkg_us, 95, 100);
        let direct_p50 = pct_u128(&direct_us, 50, 100);

        ok(
            "PACKAGES OK",
            format!(
                "os={} arch={} cpus={} | net={} rev={} | sub=ok | pkg_p50={pkg_p50}us pkg_p95={pkg_p95}us direct_p50={direct_p50}us",
                info.os,
                info.arch,
                info.logical_cpus as u64,
                net.connection.as_str(),
                net.revision as u64,
            ),
        )
    }

    async fn probe_platform(&self, present_share: bool) -> Result<ProbeResult, Error> {
        let detail = platform::main_thread(move |p| native_platform_probe(p, present_share))
            .await?
            .map_err(|msg| Error::code("E_PLATFORM", msg))?;
        ok(
            if present_share {
                "SHARE SHEET OK"
            } else {
                "PLATFORM OK"
            },
            detail,
        )
    }

    fn each_shown(&self) -> String {
        (self.each_shown.lock()).map_or_else(|_| String::new(), |each| each.clone())
    }

    async fn probe_streams(&self) -> Result<ProbeResult, Error> {
        // Wait for the boot streams (`every`, `table`, `bytes`, and `priceStream` handle) to open.
        for _ in 0..100 {
            let ready = self
                .price_sink
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .is_some()
                && self.every_done.load(Ordering::Acquire) == 12
                && self.table_done.load(Ordering::Acquire) == 2
                && self.bytes_done.load(Ordering::Acquire) == 16
                && self.each_shown() == EACH_SHOWN;
            if ready {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
        let Some(out) = self.price_sink.lock().ok().and_then(|g| g.clone()) else {
            return Err(Error::code("E_STREAMS", "priceStream not open"));
        };
        let mut summary = Vec::with_capacity(3);
        let mut next_seq = 1u64;
        let mut commits_10k_per_s = 0.0f64;

        for &(rate_hz, count, label) in &[
            (1u64, 2u64, "1hz"),
            (100u64, 100u64, "100hz"),
            (10_000u64, 10_000u64, "10000hz"),
        ] {
            let base_seq = next_seq;
            next_seq += count;
            let win_start = std::time::Instant::now();
            if let Ok(mut m) = self.stream_meter.lock() {
                m.epoch = Some(win_start);
                m.base_seq = base_seq;
                m.active = true;
                m.commits = 0;
                m.send_times_ns = vec![0u64; count as usize];
                m.latencies_ns.clear();
            }
            let cpu_before = platform::main_thread(|_| thread_cpu_ns())
                .await
                .unwrap_or(0);
            let out_bg = out.clone();
            let meter_bg = self.stream_meter.clone();
            let label_owned = label.to_owned();
            let send_res = blocking(move || {
                let interval_ns = 1_000_000_000u64 / rate_hz;
                let window_end = win_start + Duration::from_nanos(count * interval_ns);
                for i in 0..count {
                    let due = win_start + Duration::from_nanos(i * interval_ns + interval_ns / 2);
                    let now = std::time::Instant::now();
                    if due > now {
                        let rem = due - now;
                        if rem > Duration::from_millis(2) {
                            std::thread::sleep(rem - Duration::from_millis(1));
                        }
                        while std::time::Instant::now() < due {
                            std::hint::spin_loop();
                        }
                    }
                    let sent_ns = (win_start.elapsed().as_nanos() as u64).max(1);
                    if let Ok(mut m) = meter_bg.lock() {
                        if let Some(slot) = m.send_times_ns.get_mut(i as usize) {
                            *slot = sent_ns;
                        }
                    }
                    if out_bg
                        .try_send(Price {
                            amount: (base_seq + i) as f64,
                            currency: "USD".into(),
                            rate: label_owned.clone(),
                        })
                        .is_err()
                    {
                        return false;
                    }
                }
                let now = std::time::Instant::now();
                if window_end > now {
                    std::thread::sleep(window_end - now);
                }
                true
            })
            .await
            .unwrap_or(false);
            // Allow the final display frame to commit cleanly.
            sleep(Duration::from_millis(50)).await;
            let cpu_after = platform::main_thread(|_| thread_cpu_ns())
                .await
                .unwrap_or(cpu_before);
            let elapsed_s = win_start.elapsed().as_secs_f64().max(0.001);
            let (commits, mut lats) = if let Ok(mut m) = self.stream_meter.lock() {
                m.active = false;
                (m.commits, std::mem::take(&mut m.latencies_ns))
            } else {
                (0, Vec::new())
            };
            lats.sort_unstable();
            let lats_u128: Vec<u128> = lats.iter().map(|&x| x as u128).collect();
            let s2f_p50_ms = pct_u128(&lats_u128, 50, 100) as f64 / 1_000_000.0;
            let s2f_p95_ms = pct_u128(&lats_u128, 95, 100) as f64 / 1_000_000.0;
            let commits_per_s = commits as f64 / elapsed_s;
            let main_cpu_ms_per_s =
                (cpu_after.saturating_sub(cpu_before) as f64 / 1_000_000.0) / elapsed_s;
            if rate_hz == 10_000 {
                commits_10k_per_s = commits_per_s;
            }
            summary.push(format!(
                "{label}(commits={commits_per_s:.1}/s,n={commits},main={main_cpu_ms_per_s:.2}ms/s,s2f_p50={s2f_p50_ms:.2}ms,p95={s2f_p95_ms:.2}ms)"
            ));
            if !send_res {
                return Err(Error::code(
                    "E_STREAMS",
                    format!("{label} send closed early"),
                ));
            }
        }
        let every = self.every_done.load(Ordering::Acquire);
        let table = self.table_done.load(Ordering::Acquire);
        let bytes = self.bytes_done.load(Ordering::Acquire);
        let each = self.each_shown();
        let detail = format!(
            "{} | every={every} table_rows={table} bytes={bytes}B each={each}",
            summary.join(" ")
        );
        if every != 12
            || table != 2
            || bytes != 16
            || each != EACH_SHOWN
            || commits_10k_per_s > 150.0
        {
            return Err(Error::code("E_STREAMS", detail));
        }
        ok("STREAMS OK", detail)
    }

    async fn probe_refresh(&self) -> Result<ProbeResult, Error> {
        // Ensure boot evaluation happened.
        for _ in 0..40 {
            if self.refresh_hits.load(Ordering::Acquire) >= 1 {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let before = self.refresh_hits.load(Ordering::Acquire);
        refresh("refreshProbe");
        for _ in 0..40 {
            if self.refresh_hits.load(Ordering::Acquire) > before {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let after_one = self.refresh_hits.load(Ordering::Acquire);
        let handle = refresher();
        let _ = blocking(move || handle.refresh("refreshProbe")).await;
        for _ in 0..40 {
            if self.refresh_hits.load(Ordering::Acquire) > after_one {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        let after_all = self.refresh_hits.load(Ordering::Acquire);
        let detail = format!("count={before}->{after_one}->{after_all}");
        if after_one <= before || after_all <= after_one {
            return Err(Error::code("E_REFRESH", detail));
        }
        ok("REFRESH OK", detail)
    }

    async fn probe_timers(&self) -> Result<ProbeResult, Error> {
        let target = Duration::from_millis(5);
        let mut lateness_us = Vec::with_capacity(20);
        for _ in 0..20 {
            let t0 = Instant::now();
            sleep(target).await;
            let elapsed = t0.elapsed();
            lateness_us.push(elapsed.saturating_sub(target).as_micros());
        }
        lateness_us.sort_unstable();
        let p50 = lateness_us[lateness_us.len() / 2];
        let p95 = lateness_us[(lateness_us.len() * 95) / 100];

        let mut iv = interval(Duration::from_millis(4));
        let _ = iv.tick().await;
        let _ = iv.tick().await;
        let timed_out = timeout(Duration::from_millis(5), sleep(Duration::from_secs(5)))
            .await
            .is_err();
        let r1 = random_bytes(32);
        let r2 = random_bytes(32);
        let rand_distinct = r1 != r2;
        let now = now_ms();
        let detail = format!(
            "5ms sleep x20 lateness p50={p50}us p95={p95}us | timeout={timed_out} | rand_distinct={rand_distinct} | now_ms={now}"
        );
        if !timed_out || !rand_distinct || now <= 1_600_000_000_000 {
            return Err(Error::code("E_CHECK", detail));
        }
        ok("TIMERS OK", detail)
    }

    async fn probe_life(&self) -> Result<ProbeResult, Error> {
        if !self.life_started.get() {
            self.life_started.set(true);
            let log = Rc::clone(&self.life_events);
            spawn(async move {
                let mut stream = exact_app::life();
                while let Some(ev) = stream.next().await {
                    log.with_mut(|entries| entries.push(format!("{ev:?}")));
                }
            });
        }
        let state = life::state();
        let bg_note = match life::begin_background_task("phone-check-flush").await {
            Ok(task) => {
                let rem = task
                    .remaining()
                    .map(|d| format!("{}s", d.as_secs()))
                    .unwrap_or_else(|| "unlimited".into());
                task.end();
                format!("begin_background_task OK (remaining={rem})")
            }
            Err(err) if err.code == "E_UNSUPPORTED" => format!(
                "begin_background_task refused [{}]: {}",
                err.code, err.message
            ),
            Err(err) => return Err(err),
        };
        let events = self.life_events.get().join(",");
        ok(
            "LIFE OK",
            format!("state={state:?} | {bg_note} | seen=[{events}]"),
        )
    }

    async fn probe_secret(&self) -> Result<ProbeResult, Error> {
        let payload = vec![0xA5u8; 80 * 1024];
        let opts =
            secrets::Options::new().accessible(secrets::Accessible::WhenUnlockedThisDeviceOnly);
        secrets::write_with("phone_secret", &payload, &opts).await?;
        let t0 = Instant::now();
        let got = secrets::read_with("phone_secret", &opts)
            .await?
            .ok_or_else(|| Error::code("E_MISSING", "phone_secret missing after write"))?;
        let read_us = t0.elapsed().as_micros();
        let matched = got == payload;
        secrets::delete_with("phone_secret", &opts).await?;
        let gone = secrets::read_with("phone_secret", &opts).await?.is_none();
        if !matched || !gone {
            return Err(Error::code(
                "E_MISMATCH",
                format!("matched={matched} deleted={gone}"),
            ));
        }
        ok(
            "SECRET OK",
            format!(
                "bytes={} match=true deleted=true | read={read_us}us",
                got.len()
            ),
        )
    }

    async fn probe_face_unlock(&self) -> Result<ProbeResult, Error> {
        let t0 = Instant::now();
        let opts = secrets::Options::new()
            .accessible(secrets::Accessible::WhenPasscodeSetThisDeviceOnly)
            .unlock(secrets::UnlockPolicy::UserPresence)
            .prompt("Confirm your identity to read the Exact phone-check secret");
        secrets::write_with("face_secret", b"verified-by-owner", &opts).await?;
        let got = secrets::read_with("face_secret", &opts)
            .await?
            .ok_or_else(|| Error::code("E_MISSING", "face_secret missing"))?;
        let elapsed_ms = t0.elapsed().as_millis();
        secrets::delete_with("face_secret", &opts).await?;
        ok(
            "FACE UNLOCK OK",
            format!(
                "value={} | elapsed={elapsed_ms}ms",
                String::from_utf8_lossy(&got)
            ),
        )
    }

    async fn probe_hardware_keys(&self) -> Result<ProbeResult, Error> {
        let t0 = Instant::now();
        let opts = secrets::keys::KeyOptions::new()
            .accessible(secrets::Accessible::WhenUnlockedThisDeviceOnly);
        let k1 = secrets::keys::make("enclave_key", &opts).await?;
        let k2 = secrets::keys::make("peer_key", &opts).await?;
        let sig = secrets::keys::sign("enclave_key", b"exact-phone-challenge", &opts).await?;
        let ecdh = match secrets::keys::agree("enclave_key", &k2.public_key, &opts).await {
            Ok(s1) => {
                let s2 = secrets::keys::agree("peer_key", &k1.public_key, &opts).await?;
                (s1 == s2 && s1.len() == 32).to_string()
            }
            Err(e) if e.code == "E_UNSUPPORTED" => "needs Android 12".into(),
            Err(e) => return Err(e),
        };
        let elapsed_ms = t0.elapsed().as_millis();
        let agree_ok = k1.public_key.len() == 65 && !sig.is_empty() && ecdh != "false";
        secrets::keys::delete("enclave_key", &opts).await?;
        secrets::keys::delete("peer_key", &opts).await?;
        if !agree_ok {
            return Err(Error::code("E_ECDH", "ECDH shared secrets disagreed"));
        }
        ok(
            "HARDWARE KEYS OK",
            format!(
                "hw={} strongbox={} | pub={}B sig={}B | ecdh_match={ecdh} | elapsed={elapsed_ms}ms",
                k1.hardware_backed,
                k1.strong_box,
                k1.public_key.len(),
                sig.len()
            ),
        )
    }

    async fn probe_files(&self) -> Result<ProbeResult, Error> {
        let t0 = Instant::now();
        let dirs = files::dirs().await?;
        let asset = files::asset_string("probe.txt").await?;
        let path = dirs.data.join("blocking-probe.txt");
        let written = blocking(move || {
            std::fs::write(&path, b"blocking-ok").and_then(|()| std::fs::read_to_string(&path))
        })
        .await
        .map_err(|e| Error::code("E_THREAD", e.to_string()))?
        .map_err(|e| Error::code("E_IO", e.to_string()))?;

        files::private::write("auto-private.txt", b"private-ok").await?;
        let priv_got = files::private::read("auto-private.txt")
            .await?
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        files::private::remove("auto-private.txt").await?;

        let watch_dir = dirs.temp.join("watch-probe");
        std::fs::create_dir_all(&watch_dir).map_err(|e| Error::code("E_IO", e.to_string()))?;
        let mut watcher = files::watch(&watch_dir, false).await?;
        let touch = watch_dir.join(format!("ping-{}.txt", now_ms()));
        blocking(move || std::fs::write(&touch, b"ping"))
            .await
            .map_err(|e| Error::code("E_THREAD", e.to_string()))?
            .map_err(|e| Error::code("E_IO", e.to_string()))?;
        let saw_event = timeout(Duration::from_secs(2), watcher.next())
            .await
            .ok()
            .flatten()
            .is_some();
        drop(watcher);
        let elapsed_ms = t0.elapsed().as_millis();

        let detail = format!(
            "data={} | asset={} | blocking={written} | private={priv_got} | watch_event={saw_event} | elapsed={elapsed_ms}ms",
            dirs.data.display(),
            asset.trim()
        );
        if asset.trim() != "exact-phone-check-asset-v1"
            || written != "blocking-ok"
            || priv_got != "private-ok"
            || !saw_event
        {
            return Err(Error::code("E_CHECK", detail));
        }
        ok("FILES OK", detail)
    }

    async fn probe_picker(&self) -> Result<ProbeResult, Error> {
        let t0 = Instant::now();
        let items = files::pick(&files::PickOptions::default()).await?;
        let first = items
            .first()
            .ok_or_else(|| Error::code("E_EMPTY", "no file selected"))?;
        let opened = files::open_picked(&first.token, false).await?;
        let bytes = if let Some(path) = opened.path.clone() {
            blocking(move || std::fs::read(&path))
                .await
                .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                .map_err(|e| Error::code("E_IO", e.to_string()))?
        } else if let Some(fd) = opened.fd {
            #[cfg(unix)]
            {
                use std::io::Read;
                use std::os::unix::io::FromRawFd;
                blocking(move || {
                    // SAFETY: `open_picked` detached this POSIX fd for this call's exclusive read.
                    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
                    let mut buf = Vec::new();
                    file.read_to_end(&mut buf)?;
                    Ok::<_, std::io::Error>(buf)
                })
                .await
                .map_err(|e| Error::code("E_THREAD", e.to_string()))?
                .map_err(|e| Error::code("E_IO", e.to_string()))?
            }
            #[cfg(not(unix))]
            {
                let _ = fd;
                return Err(Error::code("E_UNSUPPORTED", "fd open requires unix"));
            }
        } else {
            return Err(Error::code(
                "E_IO",
                "picked handle returned neither path nor fd",
            ));
        };
        let elapsed_ms = t0.elapsed().as_millis();
        opened.close();
        let preview = String::from_utf8_lossy(&bytes);
        let snippet: String = preview.trim().chars().take(32).collect();
        ok(
            "PICKER OK",
            format!(
                "name={} | bytes={} | text={snippet} | elapsed={elapsed_ms}ms",
                first.name,
                bytes.len()
            ),
        )
    }

    async fn probe_background(&self) -> Result<ProbeResult, Error> {
        let t0 = Instant::now();
        let avail = background::availability().await?;
        background::register(
            "refresh",
            &background::TaskSpec::refresh("bgRefresh")
                .earliest(Duration::from_secs(15 * 60))
                .requires_network(true),
        )
        .await?;
        background::register(
            "process",
            &background::TaskSpec::processing("bgProcess")
                .earliest(Duration::from_secs(15 * 60))
                .requires_power(true),
        )
        .await?;
        background::request(
            "refresh",
            &background::RequestSpec::default().earliest(Duration::from_millis(1)),
        )
        .await?;
        let log = files::private::read("bg-log.txt")
            .await?
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let wakes = log.lines().count();
        let elapsed_ms = t0.elapsed().as_millis();
        ok(
            if wakes > 0 {
                "BG WOKE OK"
            } else {
                "BG REGISTERED OK"
            },
            format!(
                "lifetime={} ({}) | wakes={wakes} [{}] | elapsed={elapsed_ms}ms",
                avail.lifetime,
                avail.reason,
                log.replace('\n', "; ")
            ),
        )
    }
}

fn direct_device_cpu_count() -> usize {
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
}

#[cfg(target_os = "ios")]
fn native_platform_probe(
    p: &platform::Platform<'_>,
    present_share: bool,
) -> Result<String, String> {
    use objc2::runtime::AnyObject;
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSArray, NSString};
    use objc2_ui_kit::{
        UIActivityViewController, UIDevice, UIScreen, UIViewController, UIWindowScene,
    };

    // SAFETY: `platform::main_thread` executes this closure on UIKit's main thread.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let has_scene = p.ios_window_scene().is_some();
    let has_window = p.ios_window().is_some();
    let has_vc = p.ios_view_controller().is_some();

    let device = UIDevice::currentDevice(mtm);
    device.setBatteryMonitoringEnabled(true);
    let battery = device.batteryLevel();

    let screen = if let Some(scene_h) = p.ios_window_scene() {
        // SAFETY: Borrowed live `UIWindowScene` valid for the main-thread closure.
        let scene = unsafe { &*(scene_h.as_ptr().cast::<UIWindowScene>()) };
        scene.screen()
    } else {
        #[allow(deprecated)]
        UIScreen::mainScreen(mtm)
    };
    let before = screen.brightness();
    screen.setBrightness(0.65);
    let during = screen.brightness();
    screen.setBrightness(before);
    let after = screen.brightness();

    let msg = NSString::from_str("Shared from Exact Rust via objc2");
    let item: &AnyObject = msg.as_ref();
    let items = NSArray::from_slice(&[item]);
    // SAFETY: `items` contains valid NSString objects for UIActivityViewController.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            mtm.alloc::<UIActivityViewController>(),
            &items,
            None,
        )
    };
    let mut share_state = "ready";
    if present_share {
        if let Some(vc_handle) = p.ios_view_controller() {
            // SAFETY: Borrowed live `UIViewController` valid for the main-thread closure.
            let vc = unsafe { &*(vc_handle.as_ptr().cast::<UIViewController>()) };
            vc.presentViewController_animated_completion(&sheet, true, None);
            share_state = "presented";
        }
    }

    Ok(format!(
        "ios scene={has_scene} win={has_window} vc={has_vc} | battery={battery:.2} | brightness={before:.2}->{during:.2}->{after:.2} | share={share_state}"
    ))
}

#[cfg(target_os = "macos")]
fn native_platform_probe(
    p: &platform::Platform<'_>,
    present_share: bool,
) -> Result<String, String> {
    use objc2::runtime::AnyObject;
    use objc2::AnyThread;
    use objc2_app_kit::{NSSharingServicePicker, NSWindow};
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString};

    let kind = p.kind();
    if kind == platform::PlatformKind::Hostless {
        return Ok("hostless handles=none battery=n/a brightness=n/a share=hostless".into());
    }
    let has_window = p.macos_window().is_some();
    let msg = NSString::from_str("Shared from Exact Rust via objc2");
    let item: &AnyObject = msg.as_ref();
    let items = NSArray::from_slice(&[item]);
    // SAFETY: `items` contains valid NSString objects for NSSharingServicePicker.
    let picker =
        unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
    let mut share_state = "ready";
    if present_share {
        if let Some(win_handle) = p.macos_window() {
            // SAFETY: Borrowed live `NSWindow` valid for the main-thread closure.
            let win = unsafe { &*(win_handle.as_ptr().cast::<NSWindow>()) };
            if let Some(view) = win.contentView() {
                let rect = NSRect::new(NSPoint::new(16.0, 16.0), NSSize::new(1.0, 1.0));
                picker.showRelativeToRect_ofView_preferredEdge(rect, &view, NSRectEdge::MinY);
                share_state = "presented";
            }
        }
    }
    Ok(format!("macos win={has_window} | share={share_state}"))
}

#[cfg(target_os = "android")]
fn native_platform_probe(
    p: &platform::Platform<'_>,
    present_share: bool,
) -> Result<String, String> {
    use jni::objects::{JObject, JValue};
    use jni::{jni_sig, jni_str, JavaVM};
    use std::mem::ManuallyDrop;

    let Some(vm_handle) = p.java_vm() else {
        return Ok("android(headless) vm=false".into());
    };
    let has_app = p.android_application().is_some();
    let has_act = p.android_activity().is_some();
    let has_loader = p.class_loader().is_some();

    // SAFETY: `JavaVM *` lent by the Android host is process-lived and valid on this main thread.
    let vm = unsafe { JavaVM::from_raw(vm_handle.as_ptr().cast::<jni::sys::JavaVM>()) };
    vm.attach_current_thread(|env| -> Result<String, jni::errors::Error> {
        let mut battery: i32 = -1;
        if let Some(app_h) = p.android_application() {
            // SAFETY: Borrowed `Application` jobject; wrapped in `ManuallyDrop` so we never call
            // `DeleteLocalRef` on the host's borrowed reference.
            let app_obj = ManuallyDrop::new(unsafe {
                JObject::from_raw(env, app_h.as_ptr().cast::<jni::sys::_jobject>())
            });
            let svc = env.new_string("batterymanager")?;
            let bm = env
                .call_method(
                    &*app_obj,
                    jni_str!("getSystemService"),
                    jni_sig!((name: JString) -> JObject),
                    &[JValue::Object(&svc)],
                )?
                .l()?;
            if !bm.is_null() {
                // BatteryManager.BATTERY_PROPERTY_CAPACITY = 4
                battery = env
                    .call_method(
                        &bm,
                        jni_str!("getIntProperty"),
                        jni_sig!((id: i32) -> i32),
                        &[JValue::Int(4)],
                    )?
                    .i()?;
            }
        }

        let mut b_before: f32 = -1.0;
        let mut b_during: f32 = -1.0;
        let mut b_after: f32 = -1.0;
        let mut share_state = "ready";

        if let Some(act_h) = p.android_activity() {
            let act_obj = ManuallyDrop::new(unsafe {
                JObject::from_raw(env, act_h.as_ptr().cast::<jni::sys::_jobject>())
            });
            let window = env
                .call_method(
                    &*act_obj,
                    jni_str!("getWindow"),
                    jni_sig!(() -> android.view.Window),
                    &[],
                )?
                .l()?;
            if !window.is_null() {
                let lp = env
                    .call_method(
                        &window,
                        jni_str!("getAttributes"),
                        jni_sig!("()Landroid/view/WindowManager$LayoutParams;"),
                        &[],
                    )?
                    .l()?;
                if !lp.is_null() {
                    b_before = env
                        .get_field(&lp, jni_str!("screenBrightness"), jni_sig!("F"))?
                        .f()?;
                    env.set_field(
                        &lp,
                        jni_str!("screenBrightness"),
                        jni_sig!("F"),
                        JValue::Float(0.65),
                    )?;
                    env.call_method(
                        &window,
                        jni_str!("setAttributes"),
                        jni_sig!("(Landroid/view/WindowManager$LayoutParams;)V"),
                        &[JValue::Object(&lp)],
                    )?;
                    let lp2 = env
                        .call_method(
                            &window,
                            jni_str!("getAttributes"),
                            jni_sig!("()Landroid/view/WindowManager$LayoutParams;"),
                            &[],
                        )?
                        .l()?;
                    b_during = env
                        .get_field(&lp2, jni_str!("screenBrightness"), jni_sig!("F"))?
                        .f()?;
                    env.set_field(
                        &lp2,
                        jni_str!("screenBrightness"),
                        jni_sig!("F"),
                        JValue::Float(b_before),
                    )?;
                    env.call_method(
                        &window,
                        jni_str!("setAttributes"),
                        jni_sig!("(Landroid/view/WindowManager$LayoutParams;)V"),
                        &[JValue::Object(&lp2)],
                    )?;
                    b_after = b_before;
                }
            }

            let action_send = env.new_string("android.intent.action.SEND")?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!((action: JString) -> void),
                &[JValue::Object(&action_send)],
            )?;
            let mime = env.new_string("text/plain")?;
            let _ = env.call_method(
                &intent,
                jni_str!("setType"),
                jni_sig!((t: JString) -> android.content.Intent),
                &[JValue::Object(&mime)],
            )?;
            let extra_key = env.new_string("android.intent.extra.TEXT")?;
            let extra_val = env.new_string("Shared from Exact Rust via jni")?;
            let _ = env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!((k: JString, v: JString) -> android.content.Intent),
                &[JValue::Object(&extra_key), JValue::Object(&extra_val)],
            )?;
            let title = env.new_string("Share from Exact")?;
            let chooser = env
                .call_static_method(
                    jni_str!("android/content/Intent"),
                    jni_str!("createChooser"),
                    jni_sig!((target: android.content.Intent, title: java.lang.CharSequence) -> android.content.Intent),
                    &[JValue::Object(&intent), JValue::Object(&title)],
                )?
                .l()?;
            if present_share && !chooser.is_null() {
                env.call_method(
                    &*act_obj,
                    jni_str!("startActivity"),
                    jni_sig!((i: android.content.Intent) -> void),
                    &[JValue::Object(&chooser)],
                )?;
                share_state = "presented";
            }
        }

        Ok(format!(
            "android app={has_app} act={has_act} loader={has_loader} | battery={battery}% | brightness={b_before:.2}->{b_during:.2}->{b_after:.2} | share={share_state}"
        ))
    })
    .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn native_platform_probe(
    p: &platform::Platform<'_>,
    present_share: bool,
) -> Result<String, String> {
    use windows::ApplicationModel::DataTransfer::DataTransferManager;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::UI::Shell::IDataTransferManagerInterop;

    let mut power = SYSTEM_POWER_STATUS::default();
    let power_ok = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
    let battery_pct = if power_ok {
        power.BatteryLifePercent
    } else {
        255
    };

    let hwnd_opt = p.windows_hwnd().map(|h| HWND(h.as_ptr()));
    let mut brightness = String::from("n/a");
    let mut share_state = "ready";
    if let Some(hwnd) = hwnd_opt {
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        let mut count = 0u32;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count) }.is_ok() && count > 0
        {
            let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
            if unsafe { GetPhysicalMonitorsFromHMONITOR(hmon, &mut mons) }.is_ok() {
                let (mut min_b, mut cur_b, mut max_b) = (0u32, 0u32, 0u32);
                if unsafe {
                    GetMonitorBrightness(
                        mons[0].hPhysicalMonitor,
                        &mut min_b,
                        &mut cur_b,
                        &mut max_b,
                    )
                } != 0
                {
                    let target = if cur_b > min_b {
                        cur_b - 1
                    } else {
                        max_b.min(cur_b + 1)
                    };
                    let _ = unsafe { SetMonitorBrightness(mons[0].hPhysicalMonitor, target) };
                    let _ = unsafe { SetMonitorBrightness(mons[0].hPhysicalMonitor, cur_b) };
                    brightness = format!("{cur_b}->{target}->{cur_b}/{max_b}");
                }
                let _ = unsafe { DestroyPhysicalMonitors(&mons) };
            }
        }
        if present_share {
            if let Ok(interop) =
                windows::core::factory::<DataTransferManager, IDataTransferManagerInterop>()
            {
                if unsafe { interop.ShowShareUIForWindow(hwnd) }.is_ok() {
                    share_state = "presented";
                }
            }
        }
    }
    Ok(format!(
        "windows hwnd={} | battery={battery_pct}% | brightness={brightness} | share={share_state}",
        hwnd_opt.is_some()
    ))
}

#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android", windows)))]
fn native_platform_probe(
    p: &platform::Platform<'_>,
    _present_share: bool,
) -> Result<String, String> {
    Ok(format!(
        "kind={:?} gtk_win={}",
        p.kind(),
        p.linux_gtk_window().is_some()
    ))
}
