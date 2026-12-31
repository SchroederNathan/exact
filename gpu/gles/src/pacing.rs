//! Android frame scheduling for the game mount (LLP 1187.001 B4).
use crate::GlesDevice;
use exact_gpu_device::{
    Capabilities, Device, FrameExecutor, NoticeWake, Reply, SubmissionId, SurfaceId, Wait,
};
use exact_gpu_vulkan::{AndroidUpdateSource, UpdateSource, VulkanFrameExecutor, monotonic_ns};
use std::{
    num::NonZeroU32,
    time::{Duration, Instant},
};

const BOUND: Duration = Duration::from_secs(1);

/// The Android display clock starts only when the mount requests updates.
/// Only the clock is shared with Vulkan. No Vulkan device is opened.
pub type GlesFrameExecutor = Executor<AndroidUpdateSource>;

pub struct Executor<S: UpdateSource> {
    clock: VulkanFrameExecutor<S>,
    generation: u32,
    retired: Option<Vec<Reply>>,
}

impl Default for GlesFrameExecutor {
    fn default() -> Self {
        Self {
            clock: VulkanFrameExecutor::android(Capabilities::BASE_INSTANCE, false),
            generation: 0,
            retired: None,
        }
    }
}

impl GlesDevice {
    fn close_by(&mut self, until: Instant) -> Vec<Reply> {
        self.settle(|| Some(until.saturating_duration_since(Instant::now()).as_nanos() as u64));
        std::mem::take(&mut self.replies)
    }
}

impl<S: UpdateSource> FrameExecutor<GlesDevice> for Executor<S> {
    type Binding = ();

    fn wait(
        &mut self,
        wake: &NoticeWake,
        deadline: Option<u64>,
        bound_ns: u64,
    ) -> Result<Wait<()>, String> {
        self.clock.wait(wake, deadline, bound_ns)
    }

    fn updates(&mut self, enabled: bool) -> Result<(), String> {
        self.clock.updates(enabled)
    }

    fn poll_by(&self, d: &GlesDevice) -> Option<u64> {
        if !d.replies.is_empty() || (d.cx.lost.get() && !d.lost) {
            return Some(0);
        }
        if d.flight.is_empty() {
            return None;
        }
        // A wake between polls must not push the next fence check back.
        let at = d
            .poll_deadline
            .get()
            .unwrap_or_else(|| monotonic_ns().saturating_add(1_000_000));
        d.poll_deadline.set(Some(at));
        Some(at)
    }

    fn expires(&self, _: &GlesDevice, _: SubmissionId, began: u64) -> u64 {
        // submit queues the swap outcome synchronously.
        began
    }

    fn visible(&mut self, d: &mut GlesDevice, shown: bool) -> Result<(), String> {
        // A visibility notice can follow the resize that lost the context
        // in the same batch. Leave recovery to the pending DeviceLost reply.
        if d.window.is_none() && d.is_lost() {
            return Ok(());
        }
        d.set_android_visible(shown)
    }

    fn rate(
        &mut self,
        d: &mut GlesDevice,
        surface: SurfaceId,
        hz: NonZeroU32,
    ) -> Result<(), String> {
        d.require_live()?;
        if d.window.as_ref().is_none_or(|w| w.id != surface) {
            return Err(format!(
                "OpenGL ES surface {} is unavailable; fix: attach a live window before requesting a rate",
                surface.0
            ));
        }
        self.clock.set_rate_cap(hz);
        Ok(())
    }

    fn register(&mut self, d: &mut GlesDevice, bundle: &[u8]) -> Result<(), String> {
        d.register_shaders(bundle)
    }

    fn end_generation(&mut self, device: &mut GlesDevice) -> Vec<Reply> {
        self.generation = self.generation.max(device.generation());
        device.close_by(Instant::now() + BOUND)
    }

    fn close_retained_generation(&mut self) -> Vec<Reply> {
        let Some(replies) = self.retired.take() else {
            return Vec::new();
        };
        let _ = self.clock.retire_display_updates(Instant::now() + BOUND);
        replies
    }

    fn recover(&mut self, old: Option<GlesDevice>, generation: u32) -> Result<GlesDevice, String> {
        let until = Instant::now() + BOUND;
        let previous = old.as_ref().map_or(self.generation, Device::generation);
        let refused = |why: &str| {
            format!(
                "OpenGL ES generation {previous} cannot serve generation {generation} ({why}); fix: open the next generation with a fresh context"
            )
        };
        if self.retired.is_some() && old.is_some() {
            return Err(refused(
                "a generation is already closing; retry with no device",
            ));
        }
        if previous < self.generation {
            return Err(refused(
                "the supplied device belongs to an older generation",
            ));
        }
        let mismatch =
            generation == 0 || (previous != 0 && previous.checked_add(1) != Some(generation));
        if mismatch && old.is_none() {
            return Err(refused("generation mismatch"));
        }
        // Recovery takes ownership even on a mismatch. Keep the terminal
        // replies for a retry with no device or for the window's end.
        if let Some(mut old) = old {
            self.generation = previous;
            self.retired = Some(old.close_by(until));
        }
        self.clock
            .retire_display_updates(until)
            .map_err(|why| refused(&why))?;
        if mismatch {
            return Err(refused("generation mismatch"));
        }
        let mut device = GlesDevice::open_at(generation).map_err(|why| refused(&why))?;
        device.replies = self.retired.take().unwrap_or_default();
        self.generation = generation;
        Ok(device)
    }
}

#[test]
fn window_end_retries_a_clock_that_timed_out_during_recovery() {
    use std::cell::Cell;
    struct Source<'a>(&'a Cell<u32>);

    impl UpdateSource for Source<'_> {
        fn now(&self) -> u64 {
            0
        }
        fn start(&mut self, _: exact_gpu_vulkan::UpdateSink) -> Result<(), String> {
            Ok(())
        }
        fn ready(&mut self) -> Result<bool, String> {
            Ok(true)
        }
        fn resume(&mut self) {}
        fn stop(&mut self) {}
        fn end(&mut self, _: Instant) -> Result<bool, String> {
            self.0.set(self.0.get() + 1);
            Ok(self.0.get() > 1)
        }
        fn park(&mut self, _: Option<Duration>) {
            unreachable!()
        }
    }

    let attempts = Cell::new(0);
    let mut executor = Executor {
        clock: VulkanFrameExecutor::with_source(
            Source(&attempts),
            Capabilities::BASE_INSTANCE,
            false,
            None,
        ),
        generation: 0,
        retired: None,
    };
    let mut device = executor.recover(None, 1).unwrap();
    executor.updates(true).unwrap();
    device.submit(SubmissionId(1), &Default::default());
    let reason = executor.recover(Some(device), 2).err().unwrap();
    assert!(reason.contains("retry source shutdown"), "{reason}");
    assert_eq!(attempts.get(), 1);
    let replies = executor.close_retained_generation();
    assert_eq!(attempts.get(), 2);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].body, exact_gpu_device::ReplyBody::Committed);
    assert!(executor.close_retained_generation().is_empty());
}
