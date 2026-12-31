//! Timers, wall clock, and monotonic `Instant` following the host or `exact test` clock
//! (LLP 1279 step 5).

use crate::{runtime, Error};
use std::fmt;
use std::future::Future;
use std::ops::{Add, Sub};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Monotonic point in time following Exact's session or test clock (`EXACT_CLOCK`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant(Duration);

impl Instant {
    /// Current monotonic instant of this turn.
    pub fn now() -> Self {
        Self(runtime::current(|rt| rt.mono_duration()))
    }

    /// Time elapsed since this instant (clamped to zero if the clock did not advance).
    pub fn elapsed(self) -> Duration {
        Self::now().saturating_duration_since(self)
    }

    /// Duration between `earlier` and `self`, panicking if `earlier > self`.
    pub fn duration_since(self, earlier: Instant) -> Duration {
        self.checked_duration_since(earlier)
            .expect("earlier instant is later than self")
    }

    pub fn checked_duration_since(self, earlier: Instant) -> Option<Duration> {
        self.0.checked_sub(earlier.0)
    }

    pub fn saturating_duration_since(self, earlier: Instant) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    pub fn checked_add(self, duration: Duration) -> Option<Self> {
        self.0.checked_add(duration).map(Self)
    }

    pub fn checked_sub(self, duration: Duration) -> Option<Self> {
        self.0.checked_sub(duration).map(Self)
    }

    /// Whole milliseconds since the library's monotonic origin.
    pub fn as_millis(self) -> u128 {
        self.0.as_millis()
    }
}

impl Add<Duration> for Instant {
    type Output = Self;
    fn add(self, rhs: Duration) -> Self {
        Self(self.0 + rhs)
    }
}

impl Sub<Duration> for Instant {
    type Output = Self;
    fn sub(self, rhs: Duration) -> Self {
        Self(self.0.saturating_sub(rhs))
    }
}

impl Sub<Instant> for Instant {
    type Output = Duration;
    fn sub(self, rhs: Instant) -> Duration {
        self.saturating_duration_since(rhs)
    }
}

/// Current wall-clock time since `UNIX_EPOCH` following the host or `exact test` clock.
pub fn now_duration() -> Duration {
    runtime::current(|rt| rt.wall_duration())
}

/// Current wall-clock time in whole milliseconds since `UNIX_EPOCH`.
pub fn now_ms() -> u64 {
    now_duration().as_millis() as u64
}

/// Current wall-clock [`SystemTime`] following the host or `exact test` clock.
pub fn now() -> SystemTime {
    UNIX_EPOCH + now_duration()
}

/// Error returned by [`timeout`] when the deadline expires before the future finishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elapsed;

impl fmt::Display for Elapsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("deadline has elapsed")
    }
}

impl std::error::Error for Elapsed {}

impl From<Elapsed> for Error {
    fn from(_: Elapsed) -> Self {
        Error::code("E_TIMEOUT", "deadline has elapsed")
    }
}

/// Future returned by [`sleep`]. Cancels its host timer automatically if dropped before firing.
pub struct Sleep {
    delay: Duration,
    timer_id: Option<u64>,
    slot: Option<runtime::Slot<()>>,
    done: bool,
}

/// Sleeps for `duration` using the host's native timer (or the `exact test` clock).
pub fn sleep(duration: Duration) -> Sleep {
    Sleep {
        delay: duration,
        timer_id: None,
        slot: None,
        done: false,
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.done {
            return Poll::Ready(());
        }
        if self.slot.is_none() {
            let (id, slot) = runtime::current(|rt| rt.set_timer(self.delay));
            self.timer_id = Some(id);
            self.slot = Some(slot);
        }
        let slot = self.slot.as_ref().expect("slot initialized");
        match slot.poll_ready(cx) {
            Poll::Ready(()) => {
                self.done = true;
                self.timer_id = None;
                self.slot = None;
                Poll::Ready(())
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        if !self.done {
            if let Some(id) = self.timer_id.take() {
                runtime::try_current(|rt| rt.clear_timer(id));
            }
        }
    }
}

/// Repeating timer returned by [`interval`].
pub struct Interval {
    period: Duration,
    next_due: Option<Instant>,
}

/// Creates an interval that yields every `period`. Dropping the [`Interval`] stops any pending
/// timer.
pub fn interval(period: Duration) -> Interval {
    Interval {
        period,
        next_due: None,
    }
}

impl Interval {
    /// Waits for the next tick and returns the instant it fired.
    pub async fn tick(&mut self) -> Instant {
        let now = Instant::now();
        let target = match self.next_due {
            Some(prev) => prev + self.period,
            None => now + self.period,
        };
        let wait = target.saturating_duration_since(now);
        sleep(wait).await;
        let fired = Instant::now();
        // If the process slept past several periods, jump forward instead of bursting.
        self.next_due = Some(if fired >= target + self.period {
            fired
        } else {
            target
        });
        fired
    }

    pub fn period(&self) -> Duration {
        self.period
    }
}

/// Awaits `future` up to `duration`, cancelling both the timer and the future appropriately.
pub async fn timeout<F: Future>(duration: Duration, future: F) -> Result<F::Output, Elapsed> {
    struct TimeoutFuture<F> {
        future: F,
        sleep: Sleep,
    }

    impl<F: Future> Future for TimeoutFuture<F> {
        type Output = Result<F::Output, Elapsed>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            // SAFETY: structural pinning for both fields; neither is moved after pinning.
            let (future, sleep) = unsafe {
                let this = self.get_unchecked_mut();
                (
                    Pin::new_unchecked(&mut this.future),
                    Pin::new_unchecked(&mut this.sleep),
                )
            };
            if let Poll::Ready(out) = future.poll(cx) {
                return Poll::Ready(Ok(out));
            }
            if sleep.poll(cx).is_ready() {
                return Poll::Ready(Err(Elapsed));
            }
            Poll::Pending
        }
    }

    TimeoutFuture {
        future,
        sleep: sleep(duration),
    }
    .await
}
