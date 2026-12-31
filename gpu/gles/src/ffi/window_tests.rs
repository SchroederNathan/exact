//! AImageReader owns an Android window and gives the test the buffer EGL queued to it.
use super::{Egl, Rc};
use crate::GlesDevice;
use exact_gpu_device::*;
use std::{ffi::c_void, ptr::null_mut};

type Ptr = *mut c_void;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AImageReader_new(w: i32, h: i32, format: i32, count: i32, out: *mut Ptr) -> i32;
    fn AImageReader_getWindow(reader: Ptr, out: *mut Ptr) -> i32;
    fn AImageReader_acquireNextImage(reader: Ptr, out: *mut Ptr) -> i32;
    fn AImageReader_delete(reader: Ptr);
    fn AImage_getPlaneRowStride(image: Ptr, plane: i32, out: *mut i32) -> i32;
    fn AImage_getPlaneData(image: Ptr, plane: i32, out: *mut *mut u8, len: *mut i32) -> i32;
    fn AImage_delete(image: Ptr);
}

fn picture(surface: SurfaceId) -> Frame {
    picture_at(surface, 1)
}

fn picture_at(surface: SurfaceId, generation: u32) -> Frame {
    let texture = Handle::new(1, generation);
    let mut frame = Frame::default();
    frame.bytes.extend([255, 0, 0, 255, 0, 0, 255, 255]);
    frame.commands.push(Command::CreateTexture(
        texture,
        TextureDesc {
            size: Size {
                width: 1,
                height: 2,
            },
            format: Format::Rgba8Unorm,
            usage: TextureUsage::RENDER_ATTACHMENT
                | TextureUsage::COPY_DST
                | TextureUsage::TEXTURE_BINDING,
            samples: SampleCount::One,
            layers: 0,
        },
    ));
    frame.commands.push(Command::WriteTexture(
        texture,
        Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 2,
        },
        ByteRange {
            offset: 0,
            length: 8,
        },
        4,
        0,
    ));
    let present = Command::Present {
        target: PresentTarget::Surface { surface, texture },
    };
    frame.commands.push(present);
    frame
}

#[test]
fn a_replacement_window_shows_the_same_texture_upright_at_full_size() {
    let mut device = GlesDevice::open().unwrap();
    println!("{}", device.adapter());
    let surface = SurfaceId(7);
    let mut frame = picture(surface);
    let present = frame.commands.last().unwrap().clone();
    for side in [16, 32] {
        let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
        // SAFETY: the reader owns the window until detach and the image owns its plane.
        // Every out parameter points to a local of the NDK type.
        unsafe {
            assert_eq!(AImageReader_new(side, side, 1, 2, &mut reader), 0);
            assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
            device.attach_android_surface(surface, window).unwrap();
            assert!(device.detach_android_surface(SurfaceId(8)).is_err());
            // Leave the state of a last pass with a zero color write mask.
            device.cx.glColorMask(0, 0, 0, 0);
            // Another device can take this thread between attach and submit.
            let _other = GlesDevice::open().unwrap();
            device.submit(SubmissionId(side as u64), &frame);
            device.finish();
            for reply in device.poll() {
                assert!(
                    matches!(
                        reply.body,
                        ReplyBody::Committed | ReplyBody::Presentation(Presentation::NotReported)
                    ),
                    "{:?}",
                    reply.body
                );
            }
            assert_eq!(AImageReader_acquireNextImage(reader, &mut image), 0);
            let (mut data, mut len, mut stride) = (null_mut(), 0, 0);
            assert_eq!(AImage_getPlaneRowStride(image, 0, &mut stride), 0);
            assert_eq!(AImage_getPlaneData(image, 0, &mut data, &mut len), 0);
            let bytes = std::slice::from_raw_parts(data, len as usize);
            assert_eq!(&bytes[..4], &[255, 0, 0, 255]);
            let end = ((side - 1) * stride + side * 4) as usize;
            assert_eq!(&bytes[end - 4..end], &[0, 0, 255, 255]);
            AImage_delete(image);
            let mut mask = [0; 4];
            (device.cx.calls.glGetIntegerv)(0x0C23, mask.as_mut_ptr());
            assert_eq!(mask, [1; 4]);
            device.detach_android_surface(surface).unwrap();
            AImageReader_delete(reader);
        }
        frame.commands = vec![present.clone()];
        device.submit(SubmissionId(side as u64 + 1), &frame);
        assert!(device.poll().iter().any(
            |r| matches!(&r.body, ReplyBody::Refused(e) if e.reason.contains("not attached"))
        ));
    }
}

#[test]
fn a_failed_pbuffer_bind_still_releases_the_window() {
    unsafe extern "C" fn fail_bind(
        d: super::Ptr,
        draw: super::Ptr,
        read: super::Ptr,
        context: super::Ptr,
    ) -> u32 {
        let egl = Egl::open().unwrap();
        // SAFETY: forward the initial bind and unbind, but fail the switch back.
        unsafe {
            if !context.is_null() && !(egl.eglGetCurrentContext)().is_null() {
                return 0;
            }
            (egl.eglMakeCurrent)(d, draw, read, context)
        }
    }
    let mut device = GlesDevice::open().unwrap();
    let (mut reader, mut window) = (null_mut(), null_mut());
    let id = SurfaceId(1);
    // SAFETY: the reader owns the window through both device lifetimes.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        Rc::get_mut(&mut device.cx).unwrap().egl.eglMakeCurrent = fail_bind;
        let cx = &device.cx;
        assert_ne!(
            (cx.egl.eglMakeCurrent)(cx.display, super::null(), super::null(), super::null()),
            0
        );
        device.attach_android_surface(id, window).unwrap();
        assert!(device.detach_android_surface(id).is_err());
        assert!(device.window.is_none());
        assert!((device.cx.egl.eglGetCurrentContext)().is_null());
        device.submit(SubmissionId(1), &picture(id));
        assert!(device.poll().iter().any(
            |r| matches!(&r.body, ReplyBody::Refused(e) if e.reason.contains("not attached"))
        ));
        let mut next = GlesDevice::open().unwrap();
        next.attach_android_surface(id, window).unwrap();
        let held = next.cx.clone();
        drop(next);
        assert!((held.egl.eglGetCurrentContext)().is_null());
        AImageReader_delete(reader);
    }
}

#[test]
fn a_window_without_a_size_skips_the_swap_and_preserves_frame_errors() {
    unsafe extern "C" fn zero(_: super::Ptr, _: super::Ptr, _: i32, value: *mut i32) -> u32 {
        // SAFETY: eglQuerySurface receives one writable integer.
        unsafe { *value = 0 };
        1
    }
    let mut device = GlesDevice::open().unwrap();
    Rc::get_mut(&mut device.cx).unwrap().egl.eglQuerySurface = zero;
    let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
    let id = SurfaceId(1);
    // SAFETY: the reader owns the window until detach.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        device.attach_android_surface(id, window).unwrap();
        let mut frame = picture(id);
        device.submit(SubmissionId(1), &frame);
        assert!(device.poll().iter().any(|r| matches!(
            r.body,
            ReplyBody::Presentation(Presentation::PresentSkipped)
        )));

        frame
            .commands
            .retain(|c| matches!(c, Command::Present { .. }));
        frame.commands.push(Command::Present {
            target: PresentTarget::SharedTexture(Handle::new(1, 1)),
        });
        device.submit(SubmissionId(2), &frame);
        let shared = device.poll();
        frame.commands.pop();
        device.cx.glEnable(0);
        device.submit(SubmissionId(3), &frame);
        let failed = device.poll();
        assert!(
            failed.iter().any(|r| matches!(
                r.body,
                ReplyBody::Presentation(Presentation::PresentSkipped)
            )),
            "{failed:?}"
        );
        assert!(
            shared
                .iter()
                .any(|r| matches!(r.body, ReplyBody::Presentation(Presentation::NotReported))),
            "{shared:?}"
        );
        let expected = "OpenGL ES frame before presentation: GL_INVALID_ENUM";
        assert!(
            failed
                .iter()
                .any(|r| matches!(&r.body, ReplyBody::Fault { reason, .. } if reason == expected))
        );
        assert_ne!(AImageReader_acquireNextImage(reader, &mut image), 0);
        device.detach_android_surface(id).unwrap();
        AImageReader_delete(reader);
    }
}

#[test]
fn window_config_requires_exact_rgba8_without_multisampling() {
    let wide = [16, 16, 16, 16, 0];
    let msaa = [8, 8, 8, 8, 1];
    let exact = [8, 8, 8, 8, 0];
    let missing = super::window_config([wide, msaa]).unwrap_err();
    assert!(
        missing.contains("single-sample RGBA8") && missing.contains("; fix:"),
        "{missing}"
    );
    assert_eq!(super::window_config([wide, msaa, exact]), Ok(2));
}

#[test]
fn a_window_refuses_srgb_a_second_attachment_and_a_lost_device() {
    let mut device = GlesDevice::open().unwrap();
    let mut readers = [null_mut(); 2];
    let mut windows = [null_mut(); 2];
    // SAFETY: each reader owns its window through detach.
    unsafe {
        for i in 0..2 {
            assert_eq!(AImageReader_new(16, 16, 1, 2, &mut readers[i]), 0);
            assert_eq!(AImageReader_getWindow(readers[i], &mut windows[i]), 0);
        }
        device
            .attach_android_surface(SurfaceId(1), windows[0])
            .unwrap();
        assert!(
            device
                .attach_android_surface(SurfaceId(2), windows[1])
                .unwrap_err()
                .contains("already has a window")
        );
        let mut srgb = picture(SurfaceId(1));
        let Command::CreateTexture(_, desc) = &mut srgb.commands[0] else {
            unreachable!()
        };
        desc.format = Format::Rgba8UnormSrgb;
        device.submit(SubmissionId(1), &srgb);
        let replies = device.poll();
        assert!(
            replies.iter().any(|r| matches!(
                &r.body,
                ReplyBody::Refused(e) if e.reason.contains("Android window needs Rgba8Unorm")
            )),
            "{replies:?}"
        );
        device.detach_android_surface(SurfaceId(1)).unwrap();
        device.cx.lost.set(true);
        assert!(
            device
                .attach_android_surface(SurfaceId(2), windows[1])
                .unwrap_err()
                .contains("device lost")
        );
        device.poll();
        assert!(device.lost);
        assert!(
            device
                .attach_android_surface(SurfaceId(2), windows[1])
                .unwrap_err()
                .contains("device lost")
        );
        for reader in readers {
            AImageReader_delete(reader);
        }
    }
}

#[test]
fn a_hidden_window_keeps_the_picture_for_the_next_visible_update() {
    let mut device = GlesDevice::open_at(4).unwrap();
    let surface = SurfaceId(7);
    let mut frame = picture_at(surface, device.generation());
    let (mut reader, mut window, mut image) = (null_mut(), null_mut(), null_mut());
    // SAFETY: the reader owns the window until detach and the acquired image owns its plane.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        device.attach_android_surface(surface, window).unwrap();
        device.submit(SubmissionId(0), &picture(surface));
        assert!(device.poll().iter().any(|r| matches!(&r.body,
            ReplyBody::Refused(e) if e.reason.contains("stale generation"))));
        for (id, shown, expected) in [
            (1, false, Presentation::PresentSkipped),
            (2, true, Presentation::NotReported),
        ] {
            device.set_android_visible(shown).unwrap();
            device.submit(SubmissionId(id), &frame);
            device.finish();
            let replies = device.poll();
            assert!(replies.iter().all(|r| r.generation == 4));
            assert!(
                replies
                    .iter()
                    .any(|r| matches!(&r.body, ReplyBody::Presentation(p) if *p == expected)),
                "{replies:?}"
            );
            assert_eq!(
                AImageReader_acquireNextImage(reader, &mut image) == 0,
                shown
            );
            frame
                .commands
                .retain(|c| matches!(c, Command::Present { .. }));
        }
        let (mut data, mut len) = (null_mut(), 0);
        assert_eq!(AImage_getPlaneData(image, 0, &mut data, &mut len), 0);
        assert!(len >= 4);
        assert_eq!(std::slice::from_raw_parts(data, 4), &[255, 0, 0, 255]);
        AImage_delete(image);
        device.detach_android_surface(surface).unwrap();
        assert!(device.set_android_visible(true).is_err());
        AImageReader_delete(reader);
    }
}

#[cfg(feature = "frame-pacing")]
#[test]
fn game_clock_draws_on_a_display_update_and_reopens_after_loss() {
    use std::num::NonZeroU32;
    let mut clock = crate::GlesFrameExecutor::default();
    let wake = NoticeWake::default();
    wake.bind();
    let surface = SurfaceId(7);
    let mut device = clock.recover(None, 1).unwrap();
    let (mut reader, mut window) = (null_mut(), null_mut());
    // SAFETY: the reader owns the borrowed window through both generations.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
    }
    unsafe extern "C" fn failed_swap(_: super::Ptr, _: super::Ptr) -> u32 {
        0
    }
    let egl = &mut Rc::get_mut(&mut device.cx).unwrap().egl;
    egl.eglSwapBuffers = failed_swap;
    egl.eglGetError = context_lost;
    clock.updates(true).unwrap();
    for generation in 1..=2 {
        assert_eq!(device.generation(), generation);
        // SAFETY: the reader still owns the window.
        let owned = unsafe { retain(window) };
        device.attach_window(surface, owned).unwrap();
        assert!(!device.is_lost());
        assert!(device.resize_window(SurfaceId(8)).is_err());
        device.resize_window(surface).unwrap();
        let hz = NonZeroU32::new(30).unwrap();
        assert!(
            clock
                .rate(&mut device, SurfaceId(8), hz)
                .unwrap_err()
                .contains("; fix:")
        );
        clock.rate(&mut device, surface, hz).unwrap();
        let deadline = exact_gpu_vulkan::monotonic_ns() + 3_000_000_000;
        let update = clock.wait(&wake, Some(deadline), 2_000_000_000).unwrap();
        assert!(matches!(update, Wait::Update { .. }), "{update:?}");
        clock.visible(&mut device, true).unwrap();
        let mut frame = picture_at(surface, generation);
        if generation == 1 {
            // Lose the swap while the texture upload still has a fence.
            let present = frame.commands.pop().unwrap();
            device.submit(SubmissionId(1), &frame);
            frame.commands = vec![present];
        }
        device.submit(SubmissionId(2), &frame);
        assert_eq!(clock.poll_by(&device), Some(0));
        if generation == 1 {
            device.submit(SubmissionId(3), &Frame::default());
            let replies = device.poll();
            let fault = |id| {
                replies.iter().any(|r| {
                    r.submission == SubmissionId(id) && matches!(r.body, ReplyBody::Fault { .. })
                })
            };
            assert!(device.is_lost());
            assert!(fault(1) && fault(2), "{replies:?}");
            assert!(
                replies
                    .iter()
                    .any(|r| r.body == ReplyBody::DeviceLost { generation: 1 })
            );
            assert!(replies.iter().any(|r| {
                r.submission == SubmissionId(3)
                    && matches!(&r.body, ReplyBody::Refused(e) if e.reason.contains("device lost"))
            }), "{replies:?}");
            assert_eq!(clock.poll_by(&device), None);
            clock.updates(false).unwrap();
            device = clock.recover(Some(device), 2).unwrap();
            assert!(device.poll().is_empty());
            clock.updates(true).unwrap();
            continue;
        }
        assert!(
            device
                .poll()
                .iter()
                .any(|r| matches!(r.body, ReplyBody::Presentation(Presentation::NotReported)))
        );
        let mut image = null_mut();
        // SAFETY: the reader and its acquired image are live.
        unsafe {
            assert_eq!(AImageReader_acquireNextImage(reader, &mut image), 0);
            AImage_delete(image);
        }
    }
    clock.updates(false).unwrap();
    device.finish();
    device.detach_android_surface(surface).unwrap();
    assert!(clock.end_generation(&mut device).is_empty());
    assert_eq!(clock.poll_by(&device), None);
    // SAFETY: EGL has detached and both images have been released.
    unsafe { AImageReader_delete(reader) };
}

#[cfg(feature = "frame-pacing")]
unsafe extern "C" fn context_lost() -> i32 {
    0x300E
}

#[cfg(feature = "frame-pacing")]
#[test]
fn losing_the_context_during_cleanup_schedules_a_poll_without_a_submission() {
    unsafe extern "C" fn lose_on_switch(
        d: super::Ptr,
        draw: super::Ptr,
        read: super::Ptr,
        context: super::Ptr,
    ) -> u32 {
        let egl = Egl::open().unwrap();
        // SAFETY: forward the window bind but fail the return from the other context.
        unsafe {
            if (egl.eglGetCurrentContext)() != context {
                return 0;
            }
            (egl.eglMakeCurrent)(d, draw, read, context)
        }
    }
    let mut clock = crate::GlesFrameExecutor::default();
    let mut device = GlesDevice::open().unwrap();
    let egl = &mut Rc::get_mut(&mut device.cx).unwrap().egl;
    egl.eglMakeCurrent = lose_on_switch;
    egl.eglGetError = context_lost;
    let (mut reader, mut window) = (null_mut(), null_mut());
    let id = SurfaceId(7);
    // SAFETY: the reader owns the window until the device drops.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        device.attach_android_surface(id, window).unwrap();
    }
    let texture = super::Name::new(&device.cx, super::Kind::Texture);
    let _other = GlesDevice::open().unwrap();
    drop(texture);
    assert_eq!(clock.poll_by(&device), Some(0));
    let visible = clock.visible(&mut device, false);
    let rate = clock.rate(&mut device, id, 30.try_into().unwrap());
    assert!(visible.is_err() && rate.is_err(), "{visible:?} {rate:?}");
    assert!(matches!(
        device.poll().as_slice(),
        [Reply {
            body: ReplyBody::DeviceLost { generation: 1 },
            ..
        }]
    ));
    assert_eq!(clock.poll_by(&device), None);
    drop(device);
    // SAFETY: EGL has released the reader's window.
    unsafe { AImageReader_delete(reader) };
}

#[cfg(feature = "frame-pacing")]
#[test]
fn a_closing_generation_waits_for_the_painters_pending_readback() {
    #[link(name = "GLESv3")]
    unsafe extern "C" {
        fn glClientWaitSync(sync: super::Ptr, flags: u32, timeout: u64) -> u32;
    }
    unsafe extern "C" fn pending(sync: super::Ptr, flags: u32, timeout: u64) -> u32 {
        if !(1..=1_000_000_000).contains(&timeout) {
            return 0x911B; // GL_TIMEOUT_EXPIRED
        }
        // SAFETY: forward the driver's own fence when the caller waits within the bound.
        unsafe { glClientWaitSync(sync, flags, timeout) }
    }
    let mut clock = crate::GlesFrameExecutor::default();
    let mut device = clock.recover(None, 1).unwrap();
    Rc::get_mut(&mut device.cx).unwrap().calls.glClientWaitSync = pending;
    device.submit(
        SubmissionId(7),
        &crate::copy_tests::copy_rows(Format::R8Unorm),
    );
    assert!(matches!(
        device.poll().as_slice(),
        [Reply {
            body: ReplyBody::Committed,
            ..
        }]
    ));
    let before = exact_gpu_vulkan::monotonic_ns();
    let deadline = clock.poll_by(&device).unwrap();
    assert!(
        (before + 1_000_000..=exact_gpu_vulkan::monotonic_ns() + 1_000_000).contains(&deadline)
    );
    assert_eq!(clock.poll_by(&device), Some(deadline));
    let replies = clock.end_generation(&mut device);
    assert!(
        matches!(replies.as_slice(), [Reply { submission: SubmissionId(7), body: ReplyBody::Readback { bytes, .. }, .. }] if bytes == &[24, 13]),
        "{replies:?}"
    );
    assert_eq!(clock.poll_by(&device), None);
}

#[cfg(feature = "frame-pacing")]
#[test]
fn a_stale_device_cannot_enter_the_next_generation() {
    let mut clock = crate::GlesFrameExecutor::default();
    let current = clock.recover(None, 2).unwrap();
    let stale = GlesDevice::open().unwrap();
    assert!(clock.recover(Some(stale), 3).is_err());
    assert_eq!(clock.recover(Some(current), 3).unwrap().generation(), 3);
}

#[cfg(feature = "frame-pacing")]
#[test]
fn a_refused_recovery_retains_only_the_original_devices_replies() {
    let mut clock = crate::GlesFrameExecutor::default();
    unsafe extern "C" fn timeout(_: super::Ptr, _: u32, _: u64) -> u32 {
        0x911B // GL_TIMEOUT_EXPIRED
    }
    let mut first = clock.recover(None, 1).unwrap();
    Rc::get_mut(&mut first.cx).unwrap().calls.glClientWaitSync = timeout;
    first.submit(
        SubmissionId(1),
        &crate::copy_tests::copy_rows(Format::R8Unorm),
    );
    let mismatch = clock.recover(Some(first), 3).err().unwrap();
    let mut second = GlesDevice::open().unwrap();
    second.submit(SubmissionId(2), &Frame::default());
    assert!(clock.recover(Some(second), 2).is_err());
    assert!(
        mismatch.contains("generation 1 cannot serve generation 3") && mismatch.contains("; fix:"),
        "{mismatch}"
    );
    let mut next = clock.recover(None, 2).unwrap();
    let replies = next.poll();
    assert!(replies.iter().all(|r| r.generation == 1));
    assert_eq!(replies.len(), 3, "{replies:?}");
    assert_eq!(replies[0].body, ReplyBody::Committed);
    assert_eq!(replies[1].submission, SubmissionId(1));
    assert!(
        matches!(&replies[1].body, ReplyBody::Fault { reason, .. } if reason.contains("timed out"))
    );
    assert_eq!(replies[2].body, ReplyBody::DeviceLost { generation: 1 });
    assert!(clock.close_retained_generation().is_empty());
}

#[test]
fn a_lost_context_while_mapping_a_readback_ends_the_generation() {
    #[link(name = "GLESv3")]
    unsafe extern "C" {
        fn glEnable(cap: u32);
        fn glGetError() -> u32;
    }
    unsafe extern "C" fn fail_map(_: u32, _: isize, _: isize, _: u32) -> super::Ptr {
        // SAFETY: set GL_INVALID_ENUM on the current context to mark the failed map.
        unsafe { glEnable(0) };
        super::null()
    }
    unsafe extern "C" fn lost_on_map() -> u32 {
        // SAFETY: read the current context's error and translate only the marker.
        match unsafe { glGetError() } {
            0x0500 => 0x0507,
            other => other,
        }
    }
    let mut device = GlesDevice::open().unwrap();
    let calls = &mut Rc::get_mut(&mut device.cx).unwrap().calls;
    calls.glMapBufferRange = fail_map;
    calls.glGetError = lost_on_map;
    device.submit(
        SubmissionId(7),
        &crate::copy_tests::copy_rows(Format::R8Unorm),
    );
    device.finish();
    let replies = device.poll();
    assert_eq!(replies.len(), 3, "{replies:?}");
    assert_eq!(replies[0].body, ReplyBody::Committed);
    assert_eq!(replies[1].submission, SubmissionId(7));
    assert!(matches!(&replies[1].body, ReplyBody::Fault { reason, .. }
        if reason.contains("GL_CONTEXT_LOST")));
    assert_eq!(replies[2].body, ReplyBody::DeviceLost { generation: 1 });
    assert!(device.poll().is_empty());
}

#[cfg(feature = "frame-pacing")]
unsafe fn retain(window: Ptr) -> exact_gpu_vulkan::AndroidWindow {
    #[link(name = "android")]
    unsafe extern "C" {
        fn ANativeWindow_acquire(window: Ptr);
    }
    // SAFETY: the caller holds a live window. Transfer one more reference.
    unsafe {
        ANativeWindow_acquire(window);
        exact_gpu_vulkan::AndroidWindow::from_owned_raw(std::ptr::NonNull::new(window).unwrap())
    }
}

#[cfg(feature = "frame-pacing")]
#[test]
fn losing_the_context_while_reconnecting_a_window_wakes_recovery() {
    unsafe extern "C" fn create_once(
        display: super::Ptr,
        config: super::Ptr,
        window: super::Ptr,
        attrs: *const i32,
    ) -> super::Ptr {
        let egl = Egl::open().unwrap();
        // SAFETY: forward the first create. The reconnect runs with the pbuffer current.
        unsafe {
            if (egl.eglGetCurrentContext)().is_null() {
                (egl.eglCreateWindowSurface)(display, config, window, attrs)
            } else {
                null_mut()
            }
        }
    }
    let mut clock = crate::GlesFrameExecutor::default();
    let mut device = clock.recover(None, 1).unwrap();
    let (mut reader, mut window) = (null_mut(), null_mut());
    let id = SurfaceId(1);
    let egl = &mut Rc::get_mut(&mut device.cx).unwrap().egl;
    egl.eglCreateWindowSurface = create_once;
    egl.eglGetError = context_lost;
    // SAFETY: the reader owns the window until the replacement detaches.
    unsafe {
        assert_eq!(AImageReader_new(16, 16, 1, 2, &mut reader), 0);
        assert_eq!(AImageReader_getWindow(reader, &mut window), 0);
        let cx = &device.cx;
        assert_ne!(
            (cx.egl.eglMakeCurrent)(cx.display, super::null(), super::null(), super::null()),
            0
        );
        device.attach_window(id, retain(window)).unwrap();
    }
    assert!(
        device
            .resize_window(id)
            .unwrap_err()
            .contains("eglCreateWindowSurface")
    );
    assert!(device.window.is_none());
    assert_eq!(clock.poll_by(&device), Some(0));
    clock.visible(&mut device, false).unwrap();
    assert!(
        device
            .poll()
            .iter()
            .any(|r| r.body == ReplyBody::DeviceLost { generation: 1 })
    );
    let mut next = clock.recover(Some(device), 2).unwrap();
    // SAFETY: the reader still owns the same live window.
    next.attach_window(id, unsafe { retain(window) }).unwrap();
    next.submit(SubmissionId(1), &picture_at(id, 2));
    assert!(
        next.poll()
            .iter()
            .any(|r| matches!(r.body, ReplyBody::Presentation(Presentation::NotReported)))
    );
    next.detach_android_surface(id).unwrap();
    // SAFETY: no surface remains attached.
    unsafe { AImageReader_delete(reader) };
}
