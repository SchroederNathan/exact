//! The platform functions that a system below API 33 may lack, and what the pacing uses
//! without them (LLP 1187.001 B4). Every choice takes the lookup as an argument.
use std::{
    ffi::{CStr, c_void},
    mem::transmute,
    ptr::NonNull,
};

pub(super) type Found = Result<NonNull<c_void>, String>;

pub(super) type Callback = unsafe extern "C" fn(*const c_void, *mut c_void);
pub(super) type FrameCallback = unsafe extern "C" fn(i64, *mut c_void);
type Post = unsafe extern "C" fn(*mut c_void, Callback, *mut c_void);
type PostFrame = unsafe extern "C" fn(*mut c_void, FrameCallback, *mut c_void);
type Index = unsafe extern "C" fn(*const c_void) -> usize;
type Time = unsafe extern "C" fn(*const c_void, usize) -> i64;
type SetRate = unsafe extern "C" fn(*mut c_void, f32, i8) -> i32;

pub(super) struct Timeline {
    pub post: Post,
    pub length: Index,
    pub preferred: Index,
    pub deadline: Time,
    pub target: Time,
}

impl Timeline {
    fn find(symbol: &impl Fn(&CStr, u32) -> Found) -> Result<Self, String> {
        let find = |name| symbol(name, 33);
        let post = find(c"AChoreographer_postVsyncCallback")?;
        let length = find(c"AChoreographerFrameCallbackData_getFrameTimelinesLength")?;
        let preferred = find(c"AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex")?;
        let deadline = find(c"AChoreographerFrameCallbackData_getFrameTimelineDeadlineNanos")?;
        let target =
            find(c"AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos")?;
        // SAFETY: The names have these signatures in the API 33 NDK.
        Ok(unsafe {
            Self {
                post: transmute::<NonNull<c_void>, Post>(post),
                length: transmute::<NonNull<c_void>, Index>(length),
                preferred: transmute::<NonNull<c_void>, Index>(preferred),
                deadline: transmute::<NonNull<c_void>, Time>(deadline),
                target: transmute::<NonNull<c_void>, Time>(target),
            }
        })
    }
}

pub(super) enum Choreographer {
    /// API 33 and later: each callback carries the frame timelines.
    Timeline(Timeline),
    /// API 29 to 32: each callback carries the frame's start alone.
    Frame(PostFrame),
}

impl Choreographer {
    /// The timeline functions are used together or not at all.
    pub fn load(symbol: impl Fn(&CStr, u32) -> Found) -> Result<Self, String> {
        if let Ok(timeline) = Timeline::find(&symbol) {
            return Ok(Self::Timeline(timeline));
        }
        let post = symbol(c"AChoreographer_postFrameCallback64", 29)?;
        // SAFETY: The name has this signature in the API 29 NDK.
        Ok(Self::Frame(unsafe {
            transmute::<NonNull<c_void>, PostFrame>(post)
        }))
    }
}

/// Tells the display the rate that a window asks for. The rate is a hint: below API 30 the
/// display is not told and the sink still keeps the cap.
///
/// # Safety
/// `window` is a live ANativeWindow, and `symbol` finds the NDK's functions.
pub(super) unsafe fn set_rate(
    window: *mut c_void,
    hz: u32,
    symbol: impl Fn(&CStr, u32) -> Found,
) -> Result<(), String> {
    let Ok(set) = symbol(c"ANativeWindow_setFrameRate", 30) else {
        return Ok(());
    };
    // SAFETY: The name has this signature in the API 30 NDK, and the caller keeps the window.
    let result = unsafe { transmute::<NonNull<c_void>, SetRate>(set)(window, hz as f32, 0) };
    if result == 0 {
        Ok(())
    } else {
        Err(format!(
            "ANativeWindow_setFrameRate({hz}) returned {result}; fix: use a live Android window"
        ))
    }
}

#[cfg(test)]
#[path = "../../tests/support/platform.rs"]
mod tests;
