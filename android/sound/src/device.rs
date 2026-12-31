//! Runs the sound owner against AAudio calls that record the requested stream.
#![allow(non_snake_case)]
use super::*;
use std::cell::RefCell;
use std::ffi::c_void;

type ErrorCallback = unsafe extern "C" fn(*mut AAudioStream, *mut c_void, i32);

#[derive(Default)]
struct Device {
    modes: Vec<i32>,
    performance: i32,
    timestamp: Option<i64>,
    render: Option<(DataCallback, *mut c_void)>,
    sizes: Vec<i32>,
    xruns: i32,
    disconnect: Option<(ErrorCallback, *mut c_void)>,
    closes: usize,
    starts: usize,
    refused: bool,
}

thread_local!(static DEVICE: RefCell<Device> = RefCell::default());

#[test]
fn exclusive_then_shared_and_a_fresh_buffer_on_disconnect() {
    let mut sounds = Sounds::new(vec![], true);
    assert!(sounds.remote.send(&[0; 56]));
    sounds.start(1).unwrap();
    DEVICE.with_borrow_mut(|d| {
        assert_eq!(d.modes, [0, 1]);
        assert_eq!(d.performance, 12);
        assert_eq!(d.sizes, [384]);
        d.xruns = 3;
    });
    assert!(!sounds.poll_failed());
    assert!(!sounds.poll_failed());
    let (callback, data) = DEVICE.with_borrow(|d| {
        assert_eq!(d.sizes, [384, 576]);
        d.disconnect.unwrap()
    });
    // SAFETY: the stream still owns the registered callback state.
    unsafe { callback(std::ptr::null_mut(), data, -899) };
    assert!(!sounds.poll_failed());
    assert!(sounds.remote.busy());
    DEVICE.with_borrow(|d| {
        assert_eq!(d.starts, 2);
        assert_eq!(d.closes, 1);
        assert_eq!(d.modes, [0, 1, 0]);
        assert_eq!(d.sizes, [384, 576, 384]);
    });
    let (callback, data) = DEVICE.with_borrow_mut(|d| {
        d.refused = true;
        d.disconnect.unwrap()
    });
    // SAFETY: the replacement stream still owns its callback state.
    unsafe { callback(std::ptr::null_mut(), data, -899) };
    assert!(sounds.poll_failed());
    assert!(!sounds.remote.busy());
    DEVICE.with_borrow(|d| assert_eq!(d.modes, [0, 1, 0, 0, 1]));
    DEVICE.with_borrow_mut(|d| d.refused = false);
    sounds.start(1).unwrap();
    sounds.stop();
}

#[test]
fn presentation_delay_uses_the_callback_timestamp_when_low_latency_is_refused() {
    let mut sounds = Sounds::new(vec![], true);
    sounds.start(1).unwrap();
    assert_eq!(sounds.latency(true), 0);
    assert_eq!(sounds.latency(false), -1);
    let (render, data) = DEVICE.with_borrow(|d| d.render.unwrap());
    // The next write is 480 frames (10 ms) ahead of the timestamp at 48 kHz.
    let mut out = [0f32; 16];
    for (baseline, stamp, expected) in [
        (false, Some(22_000_000), 32_000),
        (true, Some(84_000_000), 94_000),
        (true, None, -1),
        (true, Some(-11_000_000), -1),
        (true, Some(1_990_000_000), -1),
        (true, Some(-10_000_000), 1),
        (true, Some(-9_999_500), 1),
    ] {
        DEVICE.with_borrow_mut(|d| {
            d.performance = if baseline { 10 } else { 12 };
            d.timestamp = stamp;
        });
        // SAFETY: the registered stream owns data and out holds eight stereo frames.
        unsafe {
            render(
                sounds.stream.as_ref().unwrap().raw(),
                data,
                out.as_mut_ptr().cast(),
                8,
            )
        };
        assert_eq!(sounds.latency(baseline), expected, "{stamp:?}");
        assert_eq!(sounds.latency(false), -1);
    }
    sounds.stop();
}

type Handle = *mut c_void;

#[no_mangle]
unsafe extern "C" fn AAudio_createStreamBuilder(out: *mut Handle) -> i32 {
    *out = std::ptr::dangling_mut();
    0
}

#[no_mangle]
unsafe extern "C" fn AAudioStreamBuilder_openStream(builder: Handle, out: *mut Handle) -> i32 {
    if DEVICE.with_borrow(|d| d.refused || d.modes == [0]) {
        return -1;
    }
    *out = builder;
    0
}

#[no_mangle]
extern "C" fn AAudioStreamBuilder_setSharingMode(_: Handle, mode: i32) {
    DEVICE.with_borrow_mut(|d| d.modes.push(mode));
}

#[no_mangle]
extern "C" fn AAudioStreamBuilder_setPerformanceMode(_: Handle, mode: i32) {
    DEVICE.with_borrow_mut(|d| d.performance = mode);
}

#[no_mangle]
extern "C" fn AAudioStreamBuilder_setErrorCallback(_: Handle, cb: ErrorCallback, data: Handle) {
    DEVICE.with_borrow_mut(|d| d.disconnect = Some((cb, data)));
}

#[no_mangle]
extern "C" fn AAudioStream_setBufferSizeInFrames(_: Handle, frames: i32) -> i32 {
    DEVICE.with_borrow_mut(|d| d.sizes.push(frames));
    frames
}

#[no_mangle]
extern "C" fn AAudioStream_close(_: Handle) -> i32 {
    DEVICE.with_borrow_mut(|d| d.closes += 1);
    0
}

macro_rules! stub {
    ($name:ident($($arg:ty),*) -> $ret:ty, $value:expr) => {
        #[no_mangle]
        extern "C" fn $name($(_: $arg),*) -> $ret { $value }
    };
}
stub!(AAudioStream_getXRunCount(Handle) -> i32, DEVICE.with_borrow(|d| d.xruns));
stub!(AAudioStream_getBufferSizeInFrames(Handle) -> i32, DEVICE.with_borrow(|d| *d.sizes.last().unwrap()));
stub!(AAudioStream_getFramesPerBurst(Handle) -> i32, 192);
stub!(AAudioStream_getSampleRate(Handle) -> i32, 48000);
stub!(AAudioStream_getFramesWritten(Handle) -> i64, 1480);
#[no_mangle]
unsafe extern "C" fn AAudioStream_getTimestamp(
    _: Handle,
    _: i32,
    frame: *mut i64,
    nanos: *mut i64,
) -> i32 {
    let Some(offset) = DEVICE.with_borrow(|d| d.timestamp) else {
        return -1;
    };
    *frame = 1000;
    *nanos = 3_000_000_000 + offset;
    0
}
#[no_mangle]
extern "C" fn AAudioStream_requestStart(_: Handle) -> i32 {
    DEVICE.with_borrow_mut(|d| d.starts += 1);
    0
}
stub!(AAudioStream_requestStop(Handle) -> i32, 0);
stub!(AAudioStreamBuilder_delete(Handle) -> i32, 0);
stub!(AAudioStreamBuilder_setDirection(Handle,i32) -> (), ());
stub!(AAudioStreamBuilder_setChannelCount(Handle,i32) -> (), ());
stub!(AAudioStreamBuilder_setFormat(Handle,i32) -> (), ());
stub!(AAudioStreamBuilder_setUsage(Handle,i32) -> (), ());
stub!(AAudioStreamBuilder_setContentType(Handle,i32) -> (), ());
type DataCallback = unsafe extern "C" fn(*mut AAudioStream, Handle, Handle, i32) -> i32;
#[no_mangle]
extern "C" fn AAudioStreamBuilder_setDataCallback(_: Handle, cb: DataCallback, data: Handle) {
    DEVICE.with_borrow_mut(|d| d.render = Some((cb, data)));
}

#[no_mangle]
unsafe extern "C" fn sound_test_clock(_: i32, time: *mut Timespec) -> i32 {
    (*time).seconds = 3;
    0
}

stub!(AAudioStream_getPerformanceMode(Handle) -> i32, DEVICE.with_borrow(|d| d.performance));
