//! Engine-free clock, timer queue, high-resolution OS timer scheduler, and system randomness
//! shared by `app.ts` (`dataActor`) and compiled app code (LLP 1279.000 D4, LLP 1279 step 5).
//!
//! Zero dependency on `ibex-*` or `exact-js-*` and zero process-wide mutable state (P12).

mod os;

pub use os::OsTimerScheduler;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Snapshot of wall time, monotonic session time, clock mode, and fresh entropy delivered with
/// a compiled library turn (`EXACT_CLOCK`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockSnapshot {
    /// Whole seconds since Unix epoch (may be negative before 1970).
    pub wall_secs: i64,
    /// Sub-second nanoseconds (`0..1_000_000_000`).
    pub wall_nanos: u32,
    /// Whole monotonic seconds since the session's clock origin.
    pub mono_secs: u64,
    /// Sub-second monotonic nanoseconds (`0..1_000_000_000`).
    pub mono_nanos: u32,
    /// `true` under a deterministic test clock (`exact test`), `false` on real hosts.
    pub is_test_clock: bool,
    /// Fresh 32-byte system CSPRNG entropy (or deterministic test seed under `exact test`).
    pub random: Option<[u8; 32]>,
}

/// Fills `dest` from the operating system's cryptographically secure random generator.
pub fn fill_random_bytes(dest: &mut [u8]) -> Result<(), String> {
    getrandom::fill(dest).map_err(|e| format!("system random source failed: {e}"))
}

/// Returns 32 fresh bytes from the operating system's CSPRNG.
pub fn random_seed() -> Result<[u8; 32], String> {
    let mut seed = [0u8; 32];
    fill_random_bytes(&mut seed)?;
    Ok(seed)
}

/// Real-host clock bound to one session (P12: no process-wide mutable state).
#[derive(Debug)]
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }

    pub fn snapshot(&self, include_random: bool) -> ClockSnapshot {
        let wall = SystemTime::now();
        let (wall_secs, wall_nanos) = match wall.duration_since(UNIX_EPOCH) {
            Ok(d) => (d.as_secs() as i64, d.subsec_nanos()),
            Err(err) => {
                let d = err.duration();
                if d.subsec_nanos() == 0 {
                    (-(d.as_secs() as i64), 0)
                } else {
                    (-(d.as_secs() as i64) - 1, 1_000_000_000 - d.subsec_nanos())
                }
            }
        };
        let mono = self.origin.elapsed();
        let random = include_random.then(|| random_seed().expect("the system's random source answers"));
        ClockSnapshot {
            wall_secs,
            wall_nanos,
            mono_secs: mono.as_secs(),
            mono_nanos: mono.subsec_nanos(),
            is_test_clock: false,
            random,
        }
    }
}

/// Deterministic clock and PRNG for `exact test` (P12: per test session).
#[derive(Debug)]
pub struct DrivenClock {
    /// Epoch milliseconds at monotonic `0.0`.
    wall_epoch_ms: f64,
    /// Current monotonic elapsed time in nanoseconds.
    mono_ns: u128,
    /// SplitMix64 state for deterministic test entropy.
    rng_state: u64,
}

impl DrivenClock {
    pub fn new(wall_epoch_ms: f64, seed: u64) -> Self {
        Self {
            wall_epoch_ms,
            mono_ns: 0,
            rng_state: seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
        }
    }

    /// Sets the current test-clock elapsed milliseconds (monotonic).
    pub fn set_now_ms(&mut self, now_ms: f64) {
        let clamped = if now_ms.is_finite() && now_ms >= 0.0 {
            now_ms
        } else {
            0.0
        };
        self.mono_ns = (clamped * 1_000_000.0).round() as u128;
    }

    /// Sets the wall-clock epoch milliseconds at monotonic `0.0`.
    pub fn set_wall_epoch_ms(&mut self, epoch_ms: f64) {
        if epoch_ms.is_finite() {
            self.wall_epoch_ms = epoch_ms;
        }
    }

    pub fn mono_ns(&self) -> u128 {
        self.mono_ns
    }

    pub fn mono_ms(&self) -> f64 {
        (self.mono_ns as f64) / 1_000_000.0
    }

    fn next_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn next_seed(&mut self) -> [u8; 32] {
        let mut out = [0u8; 32];
        for chunk in out.chunks_exact_mut(8) {
            chunk.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        out
    }

    pub fn snapshot(&mut self, include_random: bool) -> ClockSnapshot {
        let wall_total_ns =
            (self.wall_epoch_ms * 1_000_000.0).round() as i128 + self.mono_ns as i128;
        let wall_secs = wall_total_ns.div_euclid(1_000_000_000) as i64;
        let wall_nanos = wall_total_ns.rem_euclid(1_000_000_000) as u32;
        let mono_secs = (self.mono_ns / 1_000_000_000) as u64;
        let mono_nanos = (self.mono_ns % 1_000_000_000) as u32;
        let random = include_random.then(|| self.next_seed());
        ClockSnapshot {
            wall_secs,
            wall_nanos,
            mono_secs,
            mono_nanos,
            is_test_clock: true,
            random,
        }
    }
}

/// Configuration for [`TimerQueue`]. `dataActor` sets `limit = Some(256)` and HTML's 4 ms
/// repeat clamp (`4_000_000` ns); compiled native code sets `limit = None` and `0` ns clamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerQueueConfig {
    pub limit: Option<usize>,
    pub min_repeated_ns: u128,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    due_ns: u128,
    every_ns: Option<u128>,
}

/// O(log N) nanosecond-precision timer queue shared by `dataActor` and hostless compiled tests.
#[derive(Debug, Default)]
pub struct TimerQueue {
    config: TimerQueueConfig,
    by_id: BTreeMap<u64, Entry>,
    by_due: BTreeSet<(u128, u64)>,
    last_id: u64,
}

impl TimerQueue {
    pub fn new(config: TimerQueueConfig) -> Self {
        Self {
            config,
            by_id: BTreeMap::new(),
            by_due: BTreeSet::new(),
            last_id: 0,
        }
    }

    /// Inserts a timer with an auto-allocated id, enforcing `config.limit` when configured.
    pub fn add_auto(
        &mut self,
        now_ns: u128,
        delay_ns: u128,
        repeats: bool,
        nested: bool,
    ) -> Result<u64, String> {
        if let Some(limit) = self.config.limit {
            if self.by_id.len() >= limit {
                return Err(format!(
                    "timer limit of {limit} reached. Clear one before setting another"
                ));
            }
        }
        Ok(self.add_auto_unchecked(now_ns, delay_ns, repeats, nested))
    }

    /// Inserts a timer with an auto-allocated id without checking `config.limit` (used for
    /// internal failure turns in `dataActor`).
    pub fn add_auto_unchecked(
        &mut self,
        now_ns: u128,
        delay_ns: u128,
        repeats: bool,
        nested: bool,
    ) -> u64 {
        let least = if repeats || nested {
            self.config.min_repeated_ns
        } else {
            0
        };
        let delay = delay_ns.max(least);
        self.last_id += 1;
        let id = self.last_id;
        let due_ns = now_ns.saturating_add(delay);
        self.insert_raw(id, due_ns, repeats.then_some(delay));
        id
    }

    /// Inserts or replaces a timer with caller-chosen `id` (compiled app libraries).
    pub fn set_id(&mut self, id: u64, now_ns: u128, delay: Duration) {
        self.clear(id);
        let due_ns = now_ns.saturating_add(delay.as_nanos());
        self.insert_raw(id, due_ns, None);
    }

    fn insert_raw(&mut self, id: u64, due_ns: u128, every_ns: Option<u128>) {
        self.by_id.insert(id, Entry { due_ns, every_ns });
        self.by_due.insert((due_ns, id));
    }

    pub fn clear(&mut self, id: u64) -> bool {
        let Some(entry) = self.by_id.remove(&id) else {
            return false;
        };
        self.by_due.remove(&(entry.due_ns, id));
        true
    }

    pub fn clear_all(&mut self) {
        self.by_id.clear();
        self.by_due.clear();
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub fn next_due_ns(&self) -> Option<u128> {
        self.by_due.first().map(|(due, _)| *due)
    }

    /// Pops the earliest timer due at or before `now_ns`. A repeating timer reschedules from
    /// `now_ns`, so ticks missed while suspended run once.
    pub fn take_one_due(&mut self, now_ns: u128) -> Option<u64> {
        let &(due_ns, id) = self.by_due.first()?;
        if due_ns > now_ns {
            return None;
        }
        self.by_due.remove(&(due_ns, id));
        let entry = self.by_id.get_mut(&id).expect("indexed timer");
        match entry.every_ns {
            Some(every) => {
                let next = now_ns.saturating_add(every);
                entry.due_ns = next;
                self.by_due.insert((next, id));
            }
            None => {
                self.by_id.remove(&id);
            }
        }
        Some(id)
    }

    /// Pops all one-shot timers due at or before `now_ns`, in deadline then id order.
    pub fn take_all_due(&mut self, now_ns: u128) -> Vec<u64> {
        let mut fired = Vec::new();
        while let Some(id) = self.take_one_due(now_ns) {
            fired.push(id);
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn queue_orders_by_nanosecond_deadline_and_cancels_cleanly() {
        let mut q = TimerQueue::new(TimerQueueConfig::default());
        q.set_id(1, 100, Duration::from_nanos(50));
        q.set_id(2, 100, Duration::from_nanos(10));
        q.set_id(3, 100, Duration::from_nanos(50));
        assert_eq!(q.next_due_ns(), Some(110));
        assert_eq!(q.take_all_due(109), Vec::<u64>::new());
        assert_eq!(q.take_all_due(110), vec![2]);
        assert!(q.clear(1));
        assert!(!q.clear(1));
        assert_eq!(q.take_all_due(150), vec![3]);
        assert!(q.is_empty());
    }

    #[test]
    fn driven_clock_is_deterministic_and_tracks_wall_and_monotonic_time() {
        let mut clock = DrivenClock::new(1_700_000_000_000.0, 42);
        clock.set_now_ms(125.5);
        let s1 = clock.snapshot(true);
        assert_eq!(s1.wall_secs, 1_700_000_000);
        assert_eq!(s1.wall_nanos, 125_500_000);
        assert_eq!(s1.mono_secs, 0);
        assert_eq!(s1.mono_nanos, 125_500_000);
        assert!(s1.is_test_clock);
        assert!(s1.random.is_some());

        let mut clock2 = DrivenClock::new(1_700_000_000_000.0, 42);
        clock2.set_now_ms(125.5);
        assert_eq!(clock2.snapshot(true).random, s1.random);
    }

    #[test]
    fn os_scheduler_fires_many_concurrent_timers_and_honors_cancellation() {
        let fired = Arc::new(Mutex::new(Vec::<u64>::new()));
        let sink = fired.clone();
        let scheduler = OsTimerScheduler::new(move |id| {
            sink.lock().unwrap().push(id);
        });
        let total = 500u64;
        for i in 1..=total {
            scheduler.set(i, Duration::from_micros(500 + (i % 20) * 100));
        }
        // Cancel every even timer before it can fire (or at least some of the later ones).
        scheduler.set(9999, Duration::from_secs(60));
        assert!(scheduler.clear(9999));

        let deadline = Instant::now() + Duration::from_secs(5);
        while fired.lock().unwrap().len() < total as usize {
            assert!(
                Instant::now() < deadline,
                "only {} of {total} timers fired",
                fired.lock().unwrap().len()
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let got = fired.lock().unwrap();
        assert_eq!(got.len(), total as usize);
        assert!(!got.contains(&9999));
        drop(got);
        drop(scheduler);
    }

    #[test]
    fn seeded_timer_queue_refuses_overflow_and_early_firing() {
        let mut q = TimerQueue::new(TimerQueueConfig {
            limit: Some(1),
            min_repeated_ns: 0,
        });
        assert!(q.add_auto(0, 10_000, false, false).is_ok());
        assert!(q.add_auto(0, 20_000, false, false).is_err());
        assert!(q.take_all_due(9_999).is_empty());
        assert_eq!(q.take_all_due(10_000).len(), 1);
    }

    #[test]
    fn os_scheduler_rearm_to_zero_clears_previous_deadline() {
        let fired = Arc::new(Mutex::new(Vec::<u64>::new()));
        let sink = fired.clone();
        let scheduler = OsTimerScheduler::new(move |id| {
            sink.lock().unwrap().push(id);
        });
        scheduler.set(7, Duration::from_millis(30));
        scheduler.set(7, Duration::ZERO);
        std::thread::sleep(Duration::from_millis(80));
        let got = fired.lock().unwrap().clone();
        drop(scheduler);
        assert_eq!(got, vec![7], "re-arming id 7 to zero must fire only once");
    }
}
