//! Times the calls of LLP 1279 D1 for Rust, C, and Kotlin (JNI on JDK 21) side by side:
//! `cargo run --offline --release -p exact-library-kotlin-fixture --example cost_kotlin`.
#[cfg(not(exact_kotlin_jvm))]
fn main() {}

#[cfg(exact_kotlin_jvm)]
fn main() {
    jvm::run();
}

#[cfg(exact_kotlin_jvm)]
mod jvm {
    use exact_js_value::slab::{encode_rows, ColumnKind, SlabLayout, StringOffsetUnit};
    use exact_library_abi as abi;
    use exact_library_carrier::{Carrier, Library, Request, Services, Table, Token};
    use exact_library_fixtures::{
        exact_library_notes_c, exact_library_notes_rust, Best, BestFunction, TYPES,
    };
    use exact_library_kotlin_fixture::{
        ensure_jvm, exact_library_notes_kotlin, kotlin_best_direct, kotlin_best_in_jvm,
        kotlin_best_noop, kotlin_best_primitive, kotlin_best_reused,
    };
    use exact_plan::Value;
    use ibex_compile::{compile_source, CompileOptions};
    use ibex_seam::{BufferOwnership, DetachedBufferScope, SharedBytes};
    use ibex_vm::Vm;
    use std::{hint::black_box, sync::mpsc::channel, time::Instant};

    /// Calls in one sample, because one call is shorter than the clock can tell.
    const CALLS: u32 = 1_000;
    const SCRIPT: &str = "globalThis.run = (view, calls) => {
  let total = 0;
  for (let i = 0; i < calls; i++) total += best(view);
  return total;
};
globalThis.empty = (view, calls) => {
  let total = 0;
  for (let i = 0; i < calls; i++) total += view.length;
  return total;
};";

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

    fn time(samples: usize, mut run: impl FnMut()) -> (f64, f64) {
        (0..samples / 10).for_each(|_| run());
        let mut times: Vec<_> = (0..samples)
            .map(|_| {
                let start = Instant::now();
                run();
                start.elapsed().as_nanos() as f64 / 1_000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        (times[samples / 2], times[samples * 95 / 100])
    }

    fn table(rows: u32) -> Vec<u8> {
        let field = |name: &str, kind| (name.to_owned(), kind, false);
        let fields = vec![
            field("price", ColumnKind::F64),
            field("quantity", ColumnKind::F64),
            field("active", ColumnKind::Bool),
            field("name", ColumnKind::String),
        ];
        let row = |row| {
            let number = |n: u32| Value::Number(f64::from(n));
            let active = Value::Bool(row % 3 != 0);
            Value::record(vec![
                number(row % 97),
                number(row % 13),
                active,
                Value::str("order"),
            ])
        };
        let rows: Vec<_> = (0..rows).map(row).collect();
        let layout = SlabLayout::from_fields(None, fields).expect("a layout");
        encode_rows(&rows, &layout, StringOffsetUnit::Utf8Bytes).expect("a table")
    }

    fn call(best: BestFunction, bytes: &[u8]) -> f64 {
        let view = abi::View {
            handle: 1,
            bytes: abi::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len(),
            },
        };
        let mut found = Best::default();
        assert_eq!(unsafe { best(black_box(&view), &mut found) }, 0);
        found.total
    }

    fn direct(language: &str, best: BestFunction, rows: u32) {
        let bytes = table(rows);
        let shared = SharedBytes::from_vec(bytes);
        let each = f64::from(CALLS);
        let alone = time(200, || {
            for _ in 0..CALLS {
                black_box(call(best, black_box(shared.as_slice())));
            }
        });
        let mut vm = Vm::new(Default::default()).expect("a realm");
        let script = compile_source(SCRIPT, &CompileOptions::default()).expect("a script");
        vm.run_module(script).expect("a module");
        let mut state = best;
        let (through, empty) = vm
            .with_fast_host_ctx(
                &mut state,
                |b| {
                    b.bind_global("best", |best: &mut BestFunction, bytes: &[u8]| {
                        call(*best, bytes)
                    })?;
                    Ok(())
                },
                |vm| {
                    let mut run = |name: &str| {
                        time(200, || {
                            let mut scope = DetachedBufferScope::new(vm);
                            let view = shared
                                .to_js_uint8_array(&mut scope, BufferOwnership::DetachedOnReturn)
                                .expect("a view");
                            let calls = ibex_value::Value::from_f64(each);
                            let total = scope.vm().call_global(name, &[view, calls]);
                            black_box(total.expect("a total"));
                        })
                    };
                    (run("run"), run("empty"))
                },
            )
            .expect("a call");
        println!(
            "{language}: a direct call with {rows} rows takes {:.3} us alone and {:.3} us from TypeScript, whose loop takes {:.3} us",
            alone.0 / each,
            through.0 / each,
            empty.0 / each,
        );
    }

    fn kotlin_direct_breakdown(rows: u32) {
        let bytes = table(rows);
        let view = abi::View {
            handle: 1,
            bytes: abi::Bytes {
                data: bytes.as_ptr(),
                length: bytes.len(),
            },
        };
        let each = f64::from(CALLS);
        // Pure Kotlin in-JVM loop (no per-call JNI crossing).
        let in_jvm = time(200, || {
            black_box(unsafe { kotlin_best_in_jvm(black_box(&view), CALLS as i32) });
        });
        let noop = time(200, || {
            for i in 0..CALLS {
                black_box(unsafe { kotlin_best_noop(black_box(i as u64), black_box(rows as i32)) });
            }
        });
        println!(
            "Kotlin (breakdown, {rows} rows): function alone in JVM takes {:.3} us, empty primitive JNI takes {:.3} us",
            in_jvm.0 / each,
            noop.0 / each,
        );
    }

    fn turns(language: &str, library: Library) {
        let carrier = Carrier::start(library, |_| Offline);
        let args = Value::list(vec![]).to_bytes();
        let ask = |calls: u32| {
            let (tell, told) = channel();
            for _ in 0..calls {
                let tell = tell.clone();
                carrier.ask("count", args.clone(), Vec::new(), move |answer| {
                    tell.send(answer.is_ok()).expect("the caller waits");
                });
            }
            for _ in 0..calls {
                assert!(told.recv().expect("an answer"));
            }
        };
        let one = time(5_000, || ask(1));
        let many = time(200, || ask(CALLS));
        println!(
            "{language}: a source answers in {:.1} us, p95 {:.1} us, and {CALLS} calls at once take {:.2} us each",
            one.0,
            one.1,
            many.0 / f64::from(CALLS),
        );
        let bytes = Table::new(&table(4_096));
        let sum = Value::list(vec![Value::Number(1.0)]).to_bytes();
        let kept = time(500, || {
            let (tell, told) = channel();
            carrier.ask("sum", sum.clone(), vec![bytes.clone()], move |answer| {
                tell.send(answer.is_ok()).expect("the caller waits");
            });
            assert!(told.recv().expect("an answer"));
        });
        println!(
            "{language}: a source that keeps a table and reads it on a new thread answers in {:.1} us, p95 {:.1} us",
            kept.0, kept.1
        );
        carrier.close();
    }

    pub fn run() {
        // Measure JVM startup and the very first turn after the runtime starts.
        let jvm_start = Instant::now();
        ensure_jvm();
        let jvm_ms = jvm_start.elapsed().as_secs_f64() * 1_000.0;

        let kotlin_lib = unsafe {
            Library::new(exact_library_notes_kotlin(
                &exact_library_abi::Platform::NONE,
            ))
        }
        .expect("kotlin");
        let first_turn_carrier = Carrier::start(kotlin_lib.clone(), |_| Offline);
        let args = Value::list(vec![]).to_bytes();
        let first_start = Instant::now();
        let (tx, rx) = channel();
        first_turn_carrier.ask("count", args, Vec::new(), move |ans| {
            tx.send(ans.is_ok()).unwrap();
        });
        assert!(rx.recv().unwrap());
        let first_turn_ms = first_start.elapsed().as_secs_f64() * 1_000.0;
        first_turn_carrier.close();
        println!(
            "Kotlin: JNI_CreateJavaVM took {:.2} ms; first turn after JVM start took {:.2} ms ({:.0} us)",
            jvm_ms,
            first_turn_ms,
            first_turn_ms * 1_000.0,
        );

        let libraries = unsafe {
            [
                (
                    "Rust",
                    Library::new(exact_library_notes_rust(&exact_library_abi::Platform::NONE)),
                ),
                (
                    "C",
                    Library::new(exact_library_notes_c(&exact_library_abi::Platform::NONE)),
                ),
                ("Kotlin", Ok(kotlin_lib)),
            ]
        };
        for (language, library) in libraries {
            let library = library.expect("a library");
            let best = library.function("best", TYPES).expect("a function");
            let best: BestFunction = unsafe { std::mem::transmute(best) };
            direct(language, best, 1);
            direct(language, best, 4_096);
            turns(language, library);
        }

        // Additional Kotlin JNI direct-call variants (Requirement 4).
        for rows in [1u32, 4_096] {
            kotlin_direct_breakdown(rows);
            let direct_fn: BestFunction =
                unsafe { std::mem::transmute(kotlin_best_direct as *const ()) };
            let reused_fn: BestFunction =
                unsafe { std::mem::transmute(kotlin_best_reused as *const ()) };
            let prim_fn: BestFunction =
                unsafe { std::mem::transmute(kotlin_best_primitive as *const ()) };
            direct("Kotlin (bestDirect: NewDirectByteBuffer)", direct_fn, rows);
            direct(
                "Kotlin (bestReused: reused ByteBuffer + copy)",
                reused_fn,
                rows,
            );
            direct(
                "Kotlin (bestPrimitive: primitive args + Unsafe)",
                prim_fn,
                rows,
            );
        }
    }
}
