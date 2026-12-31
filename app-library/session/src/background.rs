//! Headless screenless background task runner for compiled app libraries (LLP 1279 step 5,
//! LLP 1266.003).
//!
//! Opens a compiled library without any UI scene or JS engine, invokes one declared source with
//! optional plan-driven table arguments, supports external OS expiration cancellation (such as iOS
//! `BGTask`'s `expirationHandler` or Android `JobService.onStopJob`), and closes the library
//! before returning.

use exact_library_carrier::{Answer, Carrier, Failure, Library, Replies, Services};
use exact_plan::Value;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

enum BgSignal {
    Done(Answer),
    Cancelled,
}

#[derive(Default)]
struct CancelInner {
    cancelled: bool,
    waiters: Vec<mpsc::Sender<BgSignal>>,
}

/// Cancellation handle passed from OS background expiration hooks into [`run_background_task`].
#[derive(Clone, Default)]
pub struct BackgroundCancel(Arc<Mutex<CancelInner>>);

impl BackgroundCancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let waiters = {
            let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
            inner.cancelled = true;
            std::mem::take(&mut inner.waiters)
        };
        for tx in waiters {
            let _ = tx.send(BgSignal::Cancelled);
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).cancelled
    }

    fn subscribe(&self, tx: mpsc::Sender<BgSignal>) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if inner.cancelled {
            return true;
        }
        inner.waiters.push(tx);
        false
    }
}

/// Runs `source` headlessly inside a fresh [`Carrier`] with `services`, optional `plan` for
/// flat-record table argument splitting, and canonical `exact_plan::Value` list `args` (empty slice
/// means zero arguments). Returns when the source answers, `cancel` fires, or `timeout` elapses.
/// Joins the carrier thread when the source finishes normally, and drops the carrier without
/// blocking if `cancel` or `timeout` interrupts a stuck turn.
pub fn run_background_task<S: Services + 'static>(
    library: Library,
    services: impl FnOnce(Replies) -> S,
    plan: Option<&exact_plan::Plan>,
    source: &str,
    args: &[u8],
    timeout: Duration,
    cancel: Option<BackgroundCancel>,
) -> Answer {
    if !library.sources().any(|name| name == source) {
        return Err(Failure::Unavailable(format!(
            "background handler `{source}` is not exported by the compiled library"
        )));
    }
    if cancel.as_ref().is_some_and(BackgroundCancel::is_cancelled) {
        return Err(Failure::Unavailable(
            "background task expired before starting".into(),
        ));
    }
    if timeout.is_zero() {
        return Err(Failure::Unavailable(
            "background task exceeded its time budget".into(),
        ));
    }
    let raw_args = if args.is_empty() {
        Value::list(Vec::new()).to_bytes()
    } else {
        args.to_vec()
    };
    let (call_args, call_tables) = if let Some(plan) = plan {
        let layouts = crate::tables::source_layouts(plan, [source].into_iter());
        if let Some(src_layouts) = layouts.get(source) {
            crate::tables::split_call_args(source, src_layouts, &raw_args)
                .map_err(Failure::Unavailable)?
        } else {
            (raw_args, Vec::new())
        }
    } else {
        (raw_args, Vec::new())
    };

    let carrier = Carrier::start(library, services);
    let (tx, rx) = mpsc::channel();
    if let Some(cancel) = &cancel {
        if cancel.subscribe(tx.clone()) {
            carrier.close();
            return Err(Failure::Unavailable(
                "background task expired before starting".into(),
            ));
        }
    }
    let call_id = carrier.ask(source, call_args, call_tables, move |answer| {
        let _ = tx.send(BgSignal::Done(answer));
    });

    let (outcome, finished) = match rx.recv_timeout(timeout) {
        Ok(BgSignal::Done(answer)) => (answer, true),
        Ok(BgSignal::Cancelled) => {
            carrier.drop_call(call_id);
            (
                Err(Failure::Unavailable(
                    "background task expired before finishing".into(),
                )),
                false,
            )
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            carrier.drop_call(call_id);
            (
                Err(Failure::Unavailable(
                    "background task exceeded its time budget".into(),
                )),
                false,
            )
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => (
            Err(Failure::Unavailable(
                "background library closed without answering".into(),
            )),
            false,
        ),
    };
    if finished {
        carrier.close();
    } else {
        // Drop without joining: if user code is stuck in a turn after expiration or timeout,
        // blocking here would stall the OS expiration handler until watchdog termination.
        drop(carrier);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{abi, NoNetwork};
    use std::ffi::c_void;
    use std::sync::{Condvar, Mutex};

    struct StuckGate {
        state: Mutex<(bool, bool)>,
        cv: Condvar,
    }

    static STUCK_GATE: std::sync::OnceLock<StuckGate> = std::sync::OnceLock::new();

    fn gate() -> &'static StuckGate {
        STUCK_GATE.get_or_init(|| StuckGate {
            state: Mutex::new((false, false)),
            cv: Condvar::new(),
        })
    }

    static STUCK_EXPORTS: &[u8] = &[
        6, 1, 0, 0, 0, // List(1)
        6, 3, 0, 0, 0, // List(3)
        0, 0, 0, 0, 0, 0, 0, 240, 63, // Number(1.0) = source
        2, 5, 0, 0, 0, b's', b't', b'u', b'c', b'k', // Text("stuck")
        2, 0, 0, 0, 0, // Text("")
    ];

    unsafe extern "C" fn stuck_open(_: *const abi::Host) -> *mut c_void {
        1usize as *mut c_void
    }

    unsafe extern "C" fn stuck_turn(
        _: *mut c_void,
        _: *const abi::Batch,
        work: *mut abi::Batch,
    ) -> i32 {
        let g = gate();
        let mut st = g.state.lock().unwrap();
        st.0 = true;
        g.cv.notify_all();
        while !st.1 {
            st = g.cv.wait(st).unwrap();
        }
        drop(st);
        (*work).records = abi::Bytes {
            data: std::ptr::null(),
            length: 0,
        };
        (*work).views = std::ptr::null();
        (*work).view_count = 0;
        0
    }

    unsafe extern "C" fn stuck_noop(_: *mut c_void) {}

    static STUCK_LIB: abi::Library = abi::Library {
        version: abi::VERSION,
        size: std::mem::size_of::<abi::Library>() as u32,
        exports: abi::Bytes {
            data: STUCK_EXPORTS.as_ptr(),
            length: STUCK_EXPORTS.len(),
        },
        functions: std::ptr::null(),
        function_count: 0,
        open: stuck_open,
        turn: stuck_turn,
        release: stuck_noop,
        close: stuck_noop,
        drop_view: None,
    };

    #[test]
    fn cancelled_background_task_returns_promptly_when_turn_is_stuck() {
        let g = gate();
        *g.state.lock().unwrap() = (false, false);
        let lib = unsafe { Library::new(&STUCK_LIB) }.unwrap();
        let cancel = BackgroundCancel::new();
        let cancel_bg = cancel.clone();
        let (done_tx, done_rx) = mpsc::channel();

        let runner = std::thread::spawn(move || {
            let res = run_background_task(
                lib,
                NoNetwork,
                None,
                "stuck",
                &[],
                Duration::from_secs(10),
                Some(cancel_bg),
            );
            let _ = done_tx.send(res);
        });

        // Wait until the library is genuinely stuck inside `turn`.
        let st = g.state.lock().unwrap();
        let (st, _) =
            g.cv.wait_timeout_while(st, Duration::from_secs(2), |s| !s.0)
                .unwrap();
        assert!(st.0, "stuck turn never started");
        drop(st);

        cancel.cancel();
        let outcome = done_rx.recv_timeout(Duration::from_millis(500));

        // Always release the stuck turn so the detached worker thread exits cleanly.
        g.state.lock().unwrap().1 = true;
        g.cv.notify_all();
        let _ = runner.join();

        let answer = outcome.expect("run_background_task must not hang waiting on stuck turn");
        assert!(matches!(answer, Err(Failure::Unavailable(_))));
    }
}
