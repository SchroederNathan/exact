//! Concurrency stress tests for tables handed over without a copy (`drop_view`), passed through
//! (`EXACT_ANSWER_HANDLE`), and kept across threads while a library closes (LLP 1279, step 3).
//!
//! Designed to run cleanly under AddressSanitizer (`-Zsanitizer=address`) as well as normal runs:
//! verifies zero double-frees, zero reads after end, and zero leaked views or kept holds.
use exact_app::__private::{exports, library, Answer, Answering, App, RawTable, Value as AppValue};
use exact_app::{abi, slab, thread, Error, Table as AppTable, TableBuilder};
use exact_library_carrier::{
    Answer as CarrierAnswer, AnswerValue, Carrier, Library, Request, Services, Table, Token,
};
use exact_library_fixtures::exact_library_notes_c;
use exact_plan::Value;
use std::{
    rc::Rc,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{channel, Receiver},
        Arc, Barrier,
    },
    time::Duration,
};

const LONG: Duration = Duration::from_secs(20);

struct NoopServices;
impl Services for NoopServices {
    fn send(&mut self, _: Token, _: Request) {}
    fn stop(&mut self, _: Token) {}
    fn close_opening(&mut self, _: u64) {}
    fn clock(&mut self) -> Option<exact_library_carrier::ClockSample> {
        None
    }
    fn service(&mut self, _: exact_library_carrier::ServiceOp) {}
}

#[derive(Clone, Debug, PartialEq)]
struct Msg {
    id: f64,
    active: bool,
    body: String,
}

#[derive(Clone, Copy)]
struct MsgRef<'a> {
    row: &'a [u8],
    pool: &'a [u8],
}

impl<'a> MsgRef<'a> {
    fn id(&self) -> f64 {
        slab::read_f64(self.row, 0)
    }
    fn active(&self) -> bool {
        slab::read_bool(self.row, 8)
    }
    fn body(&self) -> &'a str {
        // SAFETY: validated IBSL v1 UTF-8 string range.
        unsafe { slab::read_str(self.row, self.pool, 12) }
    }
}

const MSG_SCHEMA_ID: u64 = 0x7109_2211_4455_6677;

unsafe impl slab::Row for Msg {
    const NAME: &'static str = "Msg";
    const SCHEMA_ID: u64 = MSG_SCHEMA_ID;
    const ROW_STRIDE: usize = 24;
    const HAS_NULL_MASK: bool = false;
    type Ref<'a> = MsgRef<'a>;

    unsafe fn row<'a>(row: &'a [u8], pool: &'a [u8]) -> Self::Ref<'a> {
        MsgRef { row, pool }
    }

    fn to_owned(r: Self::Ref<'_>) -> Self {
        Self {
            id: r.id(),
            active: r.active(),
            body: r.body().to_owned(),
        }
    }

    fn str_bytes(&self) -> usize {
        self.body.len()
    }

    fn write_row<S: slab::RowSink>(&self, sink: &mut S) -> Result<(), &'static str> {
        sink.write_f64(0, self.id)?;
        sink.write_bool(8, self.active);
        sink.write_str(12, &self.body)
    }
}

fn build_msg_table(count: usize, tag: &str) -> AppTable<Msg> {
    let mut builder = TableBuilder::<Msg>::with_capacity(count);
    for i in 0..count {
        builder
            .push(Msg {
                id: i as f64,
                active: i % 2 == 0,
                body: format!("{tag}-msg-{i}"),
            })
            .unwrap();
    }
    builder.finish()
}

fn verify_carrier_msg_table(table: &Table, expected_len: usize, expected_tag: &str) -> bool {
    let Ok(rows) = (unsafe { slab::Rows::<Msg>::open(table.bytes()) }) else {
        return false;
    };
    if rows.len() != expected_len {
        return false;
    }
    for i in [0, expected_len / 2, expected_len.saturating_sub(1)] {
        if i >= rows.len() {
            continue;
        }
        let Some(row) = rows.get(i) else {
            return false;
        };
        if row.id() != i as f64
            || row.active() != (i % 2 == 0)
            || row.body() != format!("{expected_tag}-msg-{i}")
        {
            return false;
        }
    }
    true
}

static LIVE_DROPS: AtomicUsize = AtomicUsize::new(0);
static CLOSING_READERS_ACTIVE: AtomicUsize = AtomicUsize::new(0);

struct StressApp {
    closing: Arc<AtomicBool>,
}

impl Default for StressApp {
    fn default() -> Self {
        Self {
            closing: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Drop for StressApp {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::Release);
    }
}

impl App for StressApp {
    fn call(self: Rc<Self>, source: &str, args: Vec<AppValue>, tables: Vec<RawTable>) -> Answering {
        let source = source.to_owned();
        let closing = self.closing.clone();
        // Acquire typed Table<Msg> synchronously during the turn before returning the Future.
        let incoming: Option<Result<AppTable<Msg>, Error>> =
            tables.first().map(|raw| AppTable::<Msg>::from_raw(*raw));
        Box::pin(async move {
            match (source.as_str(), &args[..]) {
                ("readLoop", [AppValue::Text(tag)]) => {
                    let table = incoming.expect("table")?;
                    let tag = tag.clone();
                    let out = thread(move || {
                        CLOSING_READERS_ACTIVE.fetch_add(1, Ordering::AcqRel);
                        let mut reads = 0usize;
                        loop {
                            let clone = table.clone();
                            let len = clone.len();
                            assert!(len > 0);
                            let first = clone.get(0).unwrap();
                            let last = clone.get(len - 1).unwrap();
                            assert_eq!(first.id(), 0.0);
                            assert_eq!(first.body(), format!("{tag}-msg-0"));
                            assert_eq!(last.id(), (len - 1) as f64);
                            assert_eq!(last.body(), format!("{tag}-msg-{}", len - 1));
                            reads += 1;
                            if closing.load(Ordering::Acquire) {
                                break;
                            }
                        }
                        // Also exercise CoW edit on a background thread during close.
                        let mut edited = table.edit();
                        if let Some(mut r0) = edited.get(0).map(<Msg as slab::Row>::to_owned) {
                            r0.active = !r0.active;
                            let _ = edited.set(0, &r0);
                        }
                        let _rebuilt = edited.finish();
                        CLOSING_READERS_ACTIVE.fetch_sub(1, Ordering::AcqRel);
                        reads
                    })
                    .await?;
                    Ok(Answer::Value(AppValue::Number(out as f64)))
                }
                ("makeOnThread", [AppValue::Number(count), AppValue::Text(tag)]) => {
                    let count = *count as usize;
                    let tag = tag.clone();
                    let table = thread(move || build_msg_table(count, &tag)).await?;
                    Ok(Answer::Table(table.into_answer()))
                }
                ("echo", []) => {
                    let table = incoming.expect("table")?;
                    Ok(Answer::Table(table.into_answer()))
                }
                ("ping", []) => Ok(Answer::Value(AppValue::Bool(true))),
                _ => Err(Error::code("E_ARGUMENTS", source)),
            }
        })
    }
}

static STRESS_BASE: abi::Library = library::<StressApp>(&[6, 0, 0, 0, 0], &[]);

unsafe extern "C" fn counting_drop_view(handle: u64) {
    LIVE_DROPS.fetch_add(1, Ordering::AcqRel);
    if let Some(real) = STRESS_BASE.drop_view {
        unsafe { real(handle) };
    }
}

fn stress_library() -> Library {
    let lib = Box::leak(Box::new(abi::Library {
        exports: {
            let b = exports(&["readLoop", "makeOnThread", "echo", "ping"]);
            abi::Bytes {
                data: b.as_ptr(),
                length: b.len(),
            }
        },
        drop_view: Some(counting_drop_view),
        ..STRESS_BASE
    }));
    unsafe { Library::new(lib) }.unwrap()
}

fn ask_carrier(
    carrier: &Carrier,
    source: &str,
    args: Vec<Value>,
    tables: Vec<Table>,
) -> Receiver<CarrierAnswer> {
    let (tx, rx) = channel();
    carrier.ask(source, Value::list(args).to_bytes(), tables, move |ans| {
        let _ = tx.send(ans);
    });
    rx
}

#[test]
fn rust_close_races_kept_readers_and_table_handoffs() {
    let lib = stress_library();
    let seed = build_msg_table(256, "kept");
    let seed_view = seed.into_direct_view();
    let seed_bytes = unsafe {
        core::slice::from_raw_parts(seed_view.bytes.data, seed_view.bytes.length).to_vec()
    };
    if let Some(real) = STRESS_BASE.drop_view {
        unsafe { real(seed_view.handle) };
    }

    LIVE_DROPS.store(0, Ordering::SeqCst);
    CLOSING_READERS_ACTIVE.store(0, Ordering::SeqCst);
    let mut expected_borrowed_tables = 0usize;
    let mut post_close_holders = Vec::new();

    for round in 0..25usize {
        let carrier = Carrier::start(lib.clone(), |_| NoopServices);
        // Fresh host-owned table per round so Exact frees it immediately on release/close.
        let kept_input = Table::new(&seed_bytes);

        // Start 4 concurrent reader threads spinning on kept tables.
        let mut readers = Vec::new();
        for _ in 0..4 {
            readers.push(ask_carrier(
                &carrier,
                "readLoop",
                vec![Value::str("kept")],
                vec![kept_input.clone()],
            ));
        }

        // Wait until at least one reader thread is actively reading its kept table.
        while CLOSING_READERS_ACTIVE.load(Ordering::Acquire) == 0 {
            let _ = ask_carrier(&carrier, "ping", vec![], vec![]).recv_timeout(LONG);
        }

        // Hand over fresh tables from background threads AND pass incoming tables through!
        let mut made_rxs = Vec::new();
        for j in 0..4 {
            made_rxs.push((
                format!("r{round}-{j}"),
                ask_carrier(
                    &carrier,
                    "makeOnThread",
                    vec![Value::Number(128.0), Value::str(&format!("r{round}-{j}"))],
                    vec![],
                ),
            ));
        }
        let echo_rx = ask_carrier(&carrier, "echo", vec![], vec![kept_input.clone()]);

        // Collect the first two handed-over tables and keep them PAST `carrier.close()`.
        let mut kept_after_close = Vec::new();
        for (tag, rx) in made_rxs.drain(..2) {
            if let Ok(Ok(AnswerValue::Table(tbl))) = rx.recv_timeout(LONG) {
                expected_borrowed_tables += 1;
                kept_after_close.push((tag, tbl));
            }
        }
        if let Ok(Ok(AnswerValue::Table(echoed))) = echo_rx.recv_timeout(LONG) {
            assert_eq!(echoed.bytes().as_ptr(), kept_input.bytes().as_ptr());
        }

        // Close the library WHILE the remaining readers and table builders are still racing!
        carrier.close();

        // Any remaining `makeOnThread` calls that completed right before close also handed over
        // borrowed tables; collect them cleanly (and verify every returned table is intact).
        for (tag, rx) in made_rxs {
            if let Ok(Ok(AnswerValue::Table(tbl))) = rx.recv_timeout(LONG) {
                expected_borrowed_tables += 1;
                assert!(verify_carrier_msg_table(&tbl, 128, &tag));
                kept_after_close.push((tag, tbl));
            }
        }
        for rx in readers {
            let _ = rx.recv_timeout(LONG);
        }

        // Move tables handed over before close onto other host threads to read and drop AFTER close.
        for (tag, tbl) in kept_after_close {
            post_close_holders.push(std::thread::spawn(move || {
                assert!(verify_carrier_msg_table(&tbl, 128, &tag));
                let cloned = tbl.clone();
                assert!(verify_carrier_msg_table(&cloned, 128, &tag));
                drop(tbl);
                assert!(verify_carrier_msg_table(&cloned, 128, &tag));
                drop(cloned);
            }));
        }
    }

    for h in post_close_holders {
        h.join().unwrap();
    }
    assert_eq!(CLOSING_READERS_ACTIVE.load(Ordering::SeqCst), 0);
    // Every borrowed table handed over by StressApp must have triggered drop_view at least once
    // (any completed-but-undelivered view on close is also dropped by the carrier before return).
    assert!(
        LIVE_DROPS.load(Ordering::SeqCst) >= expected_borrowed_tables,
        "dropped {} < expected {}",
        LIVE_DROPS.load(Ordering::SeqCst),
        expected_borrowed_tables
    );
}

#[test]
fn c_close_races_kept_readers_and_table_handoffs() {
    let lib = unsafe { Library::new(exact_library_notes_c(&abi::Platform::NONE)) }.unwrap();
    let table_bytes = {
        let mut words = vec![0u64; 256];
        // Minimal valid header for `best_of` in notes.c: count=16, stride=32, rows=64+16*24=448.
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 8)
        };
        bytes[24..28].copy_from_slice(&16u32.to_le_bytes());
        bytes[28..32].copy_from_slice(&32u32.to_le_bytes());
        bytes[40..44].copy_from_slice(&448u32.to_le_bytes());
        bytes.to_vec()
    };

    let mut post_close = Vec::new();
    for _ in 0..25 {
        let carrier = Carrier::start(lib.clone(), |_| NoopServices);
        let input = Table::new(&table_bytes);
        let sum_rx = ask_carrier(
            &carrier,
            "sum",
            vec![Value::Number(0.0)],
            vec![input.clone()],
        );
        while ask_carrier(&carrier, "reading", vec![], vec![])
            .recv_timeout(LONG)
            .ok()
            .and_then(|r| r.ok())
            .and_then(|v| match v {
                AnswerValue::Bytes(b) => Value::from_bytes(&b).ok(),
                _ => None,
            })
            != Some(Value::Bool(true))
        {}

        let m1 = ask_carrier(&carrier, "makeTable", vec![Value::Number(8192.0)], vec![]);
        let m2 = ask_carrier(&carrier, "makeTable", vec![Value::Number(16384.0)], vec![]);
        let e1 = ask_carrier(
            &carrier,
            "echoTable",
            vec![Value::Number(0.0)],
            vec![input.clone()],
        );

        let got1 = m1.recv_timeout(LONG).ok().and_then(|r| r.ok());
        let got_echo = e1.recv_timeout(LONG).ok().and_then(|r| r.ok());

        carrier.close();

        let _ = sum_rx.recv_timeout(LONG);
        let got2 = m2.recv_timeout(LONG).ok().and_then(|r| r.ok());

        if let Some(AnswerValue::Table(t)) = got_echo {
            assert_eq!(t.bytes().as_ptr(), input.bytes().as_ptr());
        }
        for (expected_len, item) in [(8192usize, got1), (16384usize, got2)] {
            if let Some(AnswerValue::Table(t)) = item {
                post_close.push(std::thread::spawn(move || {
                    let b = t.bytes();
                    assert_eq!(b.len(), expected_len);
                    assert_eq!(b[0], 0);
                    assert_eq!(b[expected_len - 1], ((expected_len - 1) % 251) as u8);
                    drop(t);
                }));
            }
        }
    }
    for h in post_close {
        h.join().unwrap();
    }
}

#[test]
fn table_edit_clone_and_direct_handoff_across_eight_threads() {
    let base = build_msg_table(1_024, "shared");
    let barrier = Arc::new(Barrier::new(8));
    let drops = Arc::new(AtomicUsize::new(0));
    static THREAD_DROPS: AtomicUsize = AtomicUsize::new(0);
    THREAD_DROPS.store(0, Ordering::SeqCst);

    unsafe extern "C" fn track_drop(handle: u64) {
        THREAD_DROPS.fetch_add(1, Ordering::AcqRel);
        if let Some(real) = STRESS_BASE.drop_view {
            unsafe { real(handle) };
        }
    }

    let mut joins = Vec::new();
    for tid in 0..8usize {
        let base = base.clone();
        let barrier = barrier.clone();
        let drops = drops.clone();
        joins.push(std::thread::spawn(move || {
            barrier.wait();
            // 1. Shared table edit triggers copy-on-write without touching other threads' views.
            let mut ed = base.clone().edit();
            ed.set(
                0,
                &Msg {
                    id: tid as f64,
                    active: true,
                    body: format!("t{tid}"),
                },
            )
            .unwrap();
            let owned = ed.finish();
            assert_eq!(owned.get(0).unwrap().body(), format!("t{tid}"));
            assert_eq!(base.get(0).unwrap().body(), "shared-msg-0");

            // 2. Sole-owner edit mutates in place (zero copy).
            let mut ed2 = owned.edit();
            ed2.set(
                1,
                &Msg {
                    id: 999.0,
                    active: false,
                    body: "shared-msg-1".into(),
                },
            )
            .unwrap();
            let owned2 = ed2.finish();
            assert_eq!(owned2.get(1).unwrap().id(), 999.0);

            // 3. Hand off into CarrierTable::borrowed and clone across drop_view.
            let view = owned2.into_direct_view();
            let borrowed = unsafe {
                Table::borrowed(view.bytes.data, view.bytes.length, view.handle, track_drop)
            };
            let b_clone = borrowed.clone();
            assert_eq!(borrowed.bytes().as_ptr(), b_clone.bytes().as_ptr());
            drop(borrowed);
            assert_eq!(b_clone.bytes().len(), view.bytes.length);
            drop(b_clone);
            drops.fetch_add(1, Ordering::AcqRel);
        }));
    }
    for j in joins {
        j.join().unwrap();
    }
    assert_eq!(drops.load(Ordering::SeqCst), 8);
    assert_eq!(THREAD_DROPS.load(Ordering::SeqCst), 8);
}
