//! The native methods of `exact.android.SoundOutput`. One thread calls them.
use crate::mixer::{mixer, Mixer, Remote};
use crate::speaker::Speaker;
use crate::stream::{AAudioStream, Output, Stream};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;

const CLOCK_MONOTONIC: i32 = 1;

#[repr(C)]
struct Timespec {
    seconds: i64,
    nanos: i64,
}

extern "C" {
    #[cfg_attr(all(test, not(target_os = "android")), link_name = "sound_test_clock")]
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    fn AAudioStream_getPerformanceMode(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getFramesPerBurst(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getXRunCount(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_setBufferSizeInFrames(stream: *mut AAudioStream, frames: i32) -> i32;
    fn AAudioStream_getFramesWritten(stream: *mut AAudioStream) -> i64;
    fn AAudioStream_getBufferSizeInFrames(stream: *mut AAudioStream) -> i32;
    fn AAudioStream_getTimestamp(
        stream: *mut AAudioStream,
        clock: i32,
        frame: *mut i64,
        nanos: *mut i64,
    ) -> i32;
}

struct Player {
    mixer: Mixer,
    speaker: Speaker,
    latency: Option<Arc<AtomicI32>>,
}

impl Output for Player {
    const PREFER_EXCLUSIVE: bool = true;

    fn render(&mut self, out: &mut [f32], sample_rate: u32, stream: *mut AAudioStream) -> bool {
        let mut time = Timespec {
            seconds: 0,
            nanos: 0,
        };
        let (mut frame, mut nanos) = (0, 0);
        // SAFETY: the stream is live in its callback, and each pointer is to a local.
        let (first, buffered, stamped) = unsafe {
            clock_gettime(CLOCK_MONOTONIC, &mut time);
            (
                AAudioStream_getFramesWritten(stream),
                AAudioStream_getBufferSizeInFrames(stream),
                AAudioStream_getTimestamp(stream, CLOCK_MONOTONIC, &mut frame, &mut nanos) == 0,
            )
        };
        let now = time.seconds as f64 * 1e3 + time.nanos as f64 / 1e6;
        let stamp = stamped.then(|| (frame, nanos as f64 / 1e6));
        let heard = self
            .speaker
            .time_of(first, sample_rate, now, buffered, stamp);
        // Only the callback reads AAudio timestamps. Never count a buffer estimate as a sample.
        if let Some(latency) = &self.latency {
            let delay = stamp
                .map(|(at, ms)| ms - now + (first - at) as f64 * 1000. / f64::from(sample_rate));
            let micros = delay
                .filter(|ms| (0.0..2000.).contains(ms))
                // Zero identifies a stream that already has low latency.
                .map_or(-1, |ms| ((ms * 1000.) as i32).max(1));
            latency.store(micros, Ordering::Relaxed);
        }
        self.mixer.render(out, sample_rate, heard, now);
        true
    }
}

struct Sounds {
    remote: Remote,
    latency: Option<Arc<AtomicI32>>,
    /// Here while no stream has it.
    player: Option<Player>,
    stream: Option<Stream<Player>>,
    usage: i32,
    xruns: i32,
}

impl Sounds {
    fn new(clips: Vec<crate::wav::Clip>, measure: bool) -> Self {
        let (remote, mixer) = mixer(clips);
        let latency = measure.then(|| Arc::new(AtomicI32::new(-1)));
        let player = Player {
            latency: latency.clone(),
            mixer,
            speaker: Speaker::default(),
        };
        Self {
            remote,
            latency,
            player: Some(player),
            stream: None,
            usage: 0,
            xruns: 0,
        }
    }

    fn start(&mut self, usage: i32) -> Result<(), String> {
        let Some(player) = self.player.take() else {
            return Ok(());
        };
        if let Some(latency) = &self.latency {
            latency.store(-1, Ordering::Relaxed);
        }
        match Stream::open(player, usage, Box::new(|| {})) {
            Ok(mut stream) => {
                self.usage = usage;
                self.xruns = 0;
                // SAFETY: the owner holds the open stream throughout setup.
                unsafe {
                    let burst = AAudioStream_getFramesPerBurst(stream.raw());
                    if burst > 0 {
                        AAudioStream_setBufferSizeInFrames(stream.raw(), burst.saturating_mul(2));
                    }
                }
                let started = stream.start();
                self.stream = Some(stream);
                if started.is_err() {
                    self.stop();
                }
                started
            }
            Err((player, why)) => {
                self.player = Some(player);
                Err(why)
            }
        }
    }

    fn latency(&self, baseline: bool) -> i32 {
        let Some(stream) = &self.stream else {
            return -1;
        };
        // SAFETY: the sound thread owns this live stream. 12 is LOW_LATENCY.
        if baseline && unsafe { AAudioStream_getPerformanceMode(stream.raw()) } == 12 {
            return 0;
        }
        self.latency
            .as_ref()
            .map_or(-1, |sample| sample.swap(-1, Ordering::Relaxed))
    }

    fn reopen(&mut self) -> bool {
        self.detach();
        self.start(self.usage).is_ok()
    }

    /// The sound thread polls every 250 ms. Keep device calls off the audio callback.
    fn poll_failed(&mut self) -> bool {
        let Some(stream) = &self.stream else {
            return false;
        };
        if stream.failed() {
            if !self.reopen() {
                self.stop();
                return true;
            }
            return false;
        }
        // SAFETY: only this thread can close the stream. Android clamps the size to capacity.
        unsafe {
            let count = AAudioStream_getXRunCount(stream.raw());
            if count > self.xruns {
                self.xruns = count;
                let size = AAudioStream_getBufferSizeInFrames(stream.raw());
                let burst = AAudioStream_getFramesPerBurst(stream.raw());
                if size > 0 && burst > 0 {
                    AAudioStream_setBufferSizeInFrames(stream.raw(), size.saturating_add(burst));
                }
            }
        }
        false
    }

    fn stop(&mut self) {
        self.detach();
        if let Some(player) = &mut self.player {
            player.mixer.clear();
        }
    }

    fn detach(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            // Before Android 12 a callback can still run just after a stop.
            // https://github.com/google/oboe/blob/main/src/aaudio/AudioStreamAAudio.cpp
            let _ = stream.stop();
            std::thread::sleep(Duration::from_millis(10));
            let mut player = stream.close();
            player.speaker = Speaker::default();
            self.player = Some(player);
        }
    }
}

#[cfg(target_os = "android")]
#[path = "bindings.rs"]
mod bindings;

#[cfg(all(test, not(target_os = "android")))]
#[path = "device.rs"]
mod device;
