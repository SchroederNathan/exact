//! Verifies HotSpot JVM beside Exact's JavaScript engine (Ibex) when the JVM starts first
//! (LLP 1279, step 1, item 8).
//!
//! Runs in its own process because HotSpot allows only one `JavaVM` per process.
#![cfg(exact_kotlin_jvm)]

use exact_library_carrier::{Carrier, Failure, Library, Request, Services, Token};
use exact_library_kotlin_fixture::{
    ensure_jvm, exact_library_careless_kotlin, kotlin_recover_faults,
};
use exact_plan::Value;
use ibex_compile::{compile_source, CompileOptions};
use ibex_vm::Vm;
use std::{sync::mpsc::channel, time::Duration};

const LONG: Duration = Duration::from_secs(10);

const DEEP_RECURSION_TS: &str = "
globalThis.boom = (): string => {
  function dive(n: number): number { return dive(n + 1) + 1; }
  try {
    dive(0);
    return 'no-error';
  } catch (e: unknown) {
    const err = e as Error;
    return err.name + ':' + err.message;
  }
};
globalThis.ok = (x: number): number => x * 2 + 1;
";

struct Offline;

impl Services for Offline {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }
    fn service(&mut self, _: exact_library_carrier::ServiceOp) {}
}

fn sig_handler(sig: libc::c_int) -> usize {
    unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        assert_eq!(libc::sigaction(sig, std::ptr::null(), &mut old), 0);
        old.sa_sigaction
    }
}

fn assert_ibex_recovers(vm: &mut Vm, phase: &str) {
    let caught = vm
        .call_global("boom", &[])
        .unwrap_or_else(|e| panic!("Ibex failed to catch deep recursion ({phase}): {e:?}"));
    let text = vm.format_value(caught);
    assert!(
        text.starts_with("RangeError:"),
        "expected RangeError from Ibex deep recursion ({phase}), got {text}"
    );
    let ok = vm
        .call_global("ok", &[ibex_value::Value::from_f64(20.0)])
        .expect("Ibex works after deep recursion");
    assert_eq!(vm.format_value(ok), "41");
}

#[test]
fn jvm_first_then_ibex_both_recover_from_faults() {
    let segv_initial = sig_handler(libc::SIGSEGV);
    let bus_initial = sig_handler(libc::SIGBUS);

    // 1. Start HotSpot JVM first and recover from NPE (cold + JIT) and StackOverflowError.
    ensure_jvm();
    let segv_after_jvm = sig_handler(libc::SIGSEGV);
    let bus_after_jvm = sig_handler(libc::SIGBUS);
    let rc = unsafe { kotlin_recover_faults(20_000) };
    assert_eq!(
        rc, 0,
        "kotlin_recover_faults (before Ibex) failed at step {rc}"
    );

    // 2. Start Ibex in the same process.
    let mut vm = Vm::new(Default::default()).expect("start Ibex Vm");
    let opts = CompileOptions {
        is_typescript: true,
        ..CompileOptions::default()
    };
    let script = compile_source(DEEP_RECURSION_TS, &opts).expect("compile");
    vm.run_module(script).expect("run module");
    let segv_after_ibex = sig_handler(libc::SIGSEGV);
    let bus_after_ibex = sig_handler(libc::SIGBUS);

    eprintln!(
        "jvm_then_ibex signals: initial=(SEGV={segv_initial:#x}, BUS={bus_initial:#x}) \
         after_jvm=(SEGV={segv_after_jvm:#x}, BUS={bus_after_jvm:#x}) \
         after_ibex=(SEGV={segv_after_ibex:#x}, BUS={bus_after_ibex:#x})"
    );

    // 3. Ibex recovers from deep recursion with HotSpot already active.
    assert_ibex_recovers(&mut vm, "after JVM");

    // 4. Kotlin still recovers from NPE and StackOverflowError after Ibex started and faulted.
    let rc2 = unsafe { kotlin_recover_faults(20_000) };
    assert_eq!(
        rc2, 0,
        "kotlin_recover_faults (after Ibex) failed at step {rc2}"
    );

    // 5. Kotlin carrier turns still survive uncaught NPE and SOE cleanly.
    let library = unsafe {
        Library::new(exact_library_careless_kotlin(
            &exact_library_abi::Platform::NONE,
        ))
    }
    .unwrap();
    let carrier = Carrier::start(library, |_| Offline);
    for source in ["throw npe", "throw soe"] {
        let (tx, rx) = channel();
        carrier.ask(source, Value::list(vec![]).to_bytes(), vec![], move |ans| {
            tx.send(ans).unwrap();
        });
        assert!(matches!(
            rx.recv_timeout(LONG).expect("kotlin turn answered"),
            Err(Failure::Unavailable(_))
        ));
    }
    let (closed_tx, closed_rx) = channel();
    std::thread::spawn(move || {
        carrier.close();
        let _ = closed_tx.send(());
    });
    closed_rx
        .recv_timeout(LONG)
        .expect("carrier closed within limit");

    // 6. Ibex recovers once more after Kotlin carrier faults.
    assert_ibex_recovers(&mut vm, "after Kotlin carrier faults");
}
