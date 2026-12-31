use exact_app::{now_ms, random_bytes, sleep, timeout, Error, Instant};
use std::time::Duration;

#[derive(Default)]
struct TimersApp;

exact_app::export!(TimersApp: waitFor, raceTimeout, checkClock);

impl TimersApp {
    async fn wait_for(&self, ms: f64) -> Result<String, Error> {
        let want = ms.max(0.0) as u64;
        let t0 = Instant::now();
        sleep(Duration::from_millis(want)).await;
        if t0.elapsed() < Duration::from_millis(want) {
            return Err(Error::code("E_EARLY", "timer fired before its deadline"));
        }
        Ok(format!("slept:{want}"))
    }

    async fn race_timeout(&self) -> Result<String, Error> {
        let res = timeout(Duration::from_millis(50), sleep(Duration::from_secs(5))).await;
        if res.is_err() {
            Ok("timed-out".into())
        } else {
            Ok("finished".into())
        }
    }

    async fn check_clock(&self) -> Result<String, Error> {
        let wall0 = now_ms();
        let t0 = Instant::now();
        let a = random_bytes(16);
        sleep(Duration::from_millis(10)).await;
        let b = random_bytes(16);
        if wall0 > 1_600_000_000_000 && t0.elapsed() >= Duration::from_millis(10) && a != b {
            Ok("clock-ok".into())
        } else {
            Ok("clock-bad".into())
        }
    }
}
