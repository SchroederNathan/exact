//! Build-time native evaluation of compiled app code (`app.rs`, `app.c`, `app.swift`) with
//! deterministic purity checks (LLP 1279, LLP 1279.000).
//!
//! Each call runs on a fresh opening of the native library with a build-time [`Services`] that
//! refuses HTTP (`EXACT_SEND`), and is replayed on a retained opening (plus a final replay of the
//! first call in [`Evaluator::finish`]) to reject state kept between calls or non-determinism.
//! Source files under the app directory are also scanned for direct native clock calls so
//! coarse-grained wall-clock reads cannot be fixed silently.

use crate::tables::{source_layouts, split_call_args};
use crate::DynamicEntry;
use exact_library_carrier::{
    abi, refuse_unsupported_service, Answer, AnswerValue, Carrier, ClockSample, Failure, Library,
    Replies, Request, ServiceOp, Services, Table, Token,
};
use exact_plan::{Plan, Value};
use exact_slab::{decode_table, RowLayout};
use std::{
    collections::BTreeMap,
    fmt, fs,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
};

/// Why a compiled app source cannot be fixed at build time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BakeError {
    /// The source attempted to send an HTTP request (`EXACT_SEND`), even if it caught the error.
    SendRequest { source: String, request: String },
    /// An app source file directly reads the build machine's wall or monotonic clock.
    ClockRead { file: PathBuf, symbol: String },
    /// Fresh and retained openings returned different answers (state kept between calls or
    /// non-determinism).
    Stateful { source: String },
    /// The library failed, panicked, or returned an invalid value.
    Failed {
        source: String,
        code: Option<String>,
        message: String,
    },
    /// The library could not be opened or inspected.
    Load(String),
}

impl BakeError {
    /// The app source name associated with this failure, if known.
    pub fn source(&self) -> Option<&str> {
        match self {
            Self::SendRequest { source, .. }
            | Self::Stateful { source }
            | Self::Failed { source, .. } => Some(source),
            Self::ClockRead { .. } | Self::Load(_) => None,
        }
    }

    /// True when the refusal is due to runtime impurity (HTTP, clock, or state) rather than a
    /// malformed or crashing library.
    pub fn is_impure(&self) -> bool {
        matches!(
            self,
            Self::SendRequest { .. } | Self::ClockRead { .. } | Self::Stateful { .. }
        )
    }
}

impl fmt::Display for BakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SendRequest { source, request } => write!(
                f,
                "`{source}` sent an HTTP request ({request}) and cannot be fixed at build time"
            ),
            Self::ClockRead { file, symbol } => write!(
                f,
                "{} reads the system clock (`{symbol}`), which cannot be fixed at build time",
                file.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_else(|| file.to_str().unwrap_or("app code"))
            ),
            Self::Stateful { source } => write!(
                f,
                "`{source}` keeps state between calls or returned a different answer on replay, so it cannot be fixed at build time"
            ),
            Self::Failed {
                source,
                code: Some(code),
                message,
            } => write!(f, "`{source}` failed at build time ({code}): {message}"),
            Self::Failed {
                source,
                code: None,
                message,
            } => write!(f, "`{source}` failed at build time: {message}"),
            Self::Load(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for BakeError {}

/// Services installed on every build-time opening: records any `EXACT_SEND` attempt and fails it
/// immediately so no network I/O occurs and caught HTTP errors are still refused.
struct BakeServices {
    replies: Replies,
    sent: Arc<Mutex<Option<String>>>,
}

impl Services for BakeServices {
    fn send(&mut self, token: Token, request: Request) {
        {
            let mut slot = self.sent.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(format!("{} {}", request.method, request.url));
            }
        }
        self.replies.give(
            token,
            Err("build-time evaluation cannot send HTTP requests".into()),
        );
    }

    fn stop(&mut self, _token: Token) {}

    fn close_opening(&mut self, _opening: u64) {}

    fn clock(&mut self) -> Option<ClockSample> {
        None
    }

    fn service(&mut self, op: ServiceOp) {
        let what: Option<String> = match &op {
            ServiceOp::TimerSet { .. } => Some("timer".into()),
            ServiceOp::LifeBeginTask { .. } => Some("app life".into()),
            ServiceOp::Secret { .. } => Some("secrets".into()),
            ServiceOp::File { .. } => Some("files".into()),
            ServiceOp::Bg { .. } => Some("background work".into()),
            ServiceOp::HttpOpen { req, .. } => Some(format!("{} {}", req.method, req.url)),
            ServiceOp::Transfer { .. } => Some("HTTP".into()),
            ServiceOp::WsConnect { req, .. } => Some(format!("WebSocket {}", req.url)),
            ServiceOp::WsSend { .. } => Some("WebSocket".into()),
            ServiceOp::PackageCall { .. } | ServiceOp::PackageSubscribe { .. } => {
                Some("device package".into())
            }
            ServiceOp::PlatformMain { .. } => Some("platform main thread".into()),
            ServiceOp::TimerClear { .. }
            | ServiceOp::LifeEndTask { .. }
            | ServiceOp::HttpRead { .. }
            | ServiceOp::HttpBodyChunk { .. }
            | ServiceOp::HttpCancel { .. }
            | ServiceOp::WsRead { .. }
            | ServiceOp::WsClose { .. }
            | ServiceOp::PackageUnsubscribe { .. } => None,
        };
        if let Some(what) = what {
            let mut slot = self.sent.lock().unwrap_or_else(|e| e.into_inner());
            if slot.is_none() {
                *slot = Some(what);
            }
        }
        if let ServiceOp::TimerSet {
            opening, timer_id, ..
        } = op
        {
            self.replies.fire_timer(opening, timer_id);
        } else {
            refuse_unsupported_service(
                &self.replies,
                op,
                "build-time evaluation cannot access host services",
            );
        }
    }
}

struct LiveOpening {
    carrier: Carrier,
    sent: Arc<Mutex<Option<String>>>,
}

impl LiveOpening {
    fn open(library: Library) -> Self {
        let sent = Arc::new(Mutex::new(None));
        let sent_for_services = sent.clone();
        let carrier = Carrier::start(library, move |replies| BakeServices {
            replies,
            sent: sent_for_services,
        });
        Self { carrier, sent }
    }

    fn call(
        &self,
        source: &str,
        args_bytes: Vec<u8>,
        tables: Vec<Table>,
    ) -> Result<AnswerValue, BakeError> {
        *self.sent.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let slot: Arc<(Mutex<Option<Answer>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let done = slot.clone();
        self.carrier.ask(source, args_bytes, tables, move |answer| {
            let (lock, cvar) = &*done;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(answer);
            cvar.notify_one();
        });
        let (lock, cvar) = &*slot;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let answer = loop {
            if let Some(answer) = guard.take() {
                break answer;
            }
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        };
        if let Some(request) = self.sent.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return Err(BakeError::SendRequest {
                source: source.to_owned(),
                request,
            });
        }
        match answer {
            Ok(answer) => Ok(answer),
            Err(Failure::App { code, message }) => Err(BakeError::Failed {
                source: source.to_owned(),
                code: Some(code),
                message,
            }),
            Err(Failure::Unavailable(message)) => Err(BakeError::Failed {
                source: source.to_owned(),
                code: None,
                message,
            }),
            Err(Failure::Unknown(message)) => Err(BakeError::Failed {
                source: source.to_owned(),
                code: Some("E_UNKNOWN".into()),
                message,
            }),
        }
    }
}

struct RecordedCall {
    source: String,
    args: Vec<Value>,
    answer: AnswerValue,
}

/// Evaluates compiled app sources natively on the build machine while refusing HTTP requests and
/// cross-call statefulness.
pub struct Evaluator {
    plan: Plan,
    libraries: Vec<Library>,
    layouts: BTreeMap<String, Vec<Option<RowLayout>>>,
    last: Vec<Option<LiveOpening>>,
    first: Vec<Option<RecordedCall>>,
}

impl Evaluator {
    /// Opens the library table exported by `entry` and precomputes flat-record list layouts for
    /// `plan`.
    pub fn new(entry: DynamicEntry, plan: &Plan) -> Result<Self, BakeError> {
        Self::new_all(&[entry], plan)
    }

    /// Opens one or more library tables exported by `entries` and precomputes flat-record list
    /// layouts for `plan`.
    pub fn new_all(entries: &[DynamicEntry], plan: &Plan) -> Result<Self, BakeError> {
        let mut libraries = Vec::with_capacity(entries.len());
        let mut layouts = BTreeMap::new();
        for &entry in entries {
            // SAFETY: `entry` was returned by `load_dynamic_entry_named` and `Platform::NONE` is
            // valid on build hosts.
            let library = unsafe { Library::new((entry.0)(&abi::Platform::NONE)) }
                .map_err(BakeError::Load)?;
            layouts.extend(source_layouts(plan, library.sources()));
            libraries.push(library);
        }
        let count = libraries.len();
        Ok(Self {
            plan: plan.clone(),
            libraries,
            layouts,
            last: (0..count).map(|_| None).collect(),
            first: (0..count).map(|_| None).collect(),
        })
    }

    #[cfg(test)]
    fn from_library(library: Library, plan: &Plan) -> Self {
        let layouts = source_layouts(plan, library.sources());
        Self {
            plan: plan.clone(),
            libraries: vec![library],
            layouts,
            last: vec![None],
            first: vec![None],
        }
    }

    fn owner_of(&self, source: &str) -> Option<usize> {
        self.libraries
            .iter()
            .position(|lib| lib.sources().any(|name| name == source))
    }

    /// True when any loaded library exports `source`.
    pub fn offers(&self, source: &str) -> bool {
        self.owner_of(source).is_some()
    }

    /// Evaluates `source(args)` on a fresh opening, replays on the same opening to catch
    /// per-source statefulness, and replays against the previous retained opening to catch
    /// cross-source state kept between calls.
    pub fn evaluate(&mut self, source: &str, args: &[Value]) -> Result<Value, BakeError> {
        let idx = self.owner_of(source).ok_or_else(|| BakeError::Failed {
            source: source.to_owned(),
            code: Some("E_UNKNOWN".into()),
            message: source.to_owned(),
        })?;
        let encoded_args = Value::list(args.to_vec()).to_bytes();
        let (scalar, tables) = self.encode_args(source, &encoded_args)?;
        let fresh = LiveOpening::open(self.libraries[idx].clone());
        let answer = fresh.call(source, scalar, tables)?;
        let value = self.value(source, &answer)?;
        self.replay(&fresh, source, &encoded_args, answer.bytes())?;
        if let Some(previous) = self.last[idx].take() {
            self.replay(&previous, source, &encoded_args, answer.bytes())?;
            if let Some(first) = self.first[idx].as_ref() {
                let first_encoded = Value::list(first.args.clone()).to_bytes();
                self.replay(
                    &previous,
                    &first.source,
                    &first_encoded,
                    first.answer.bytes(),
                )?;
            }
        } else {
            self.first[idx] = Some(RecordedCall {
                source: source.to_owned(),
                args: args.to_vec(),
                answer,
            });
        }
        self.last[idx] = Some(fresh);
        Ok(value)
    }

    /// Replays the first call on each retained opening so even a single-call stateful source is
    /// caught before the build accepts its answer.
    pub fn finish(mut self) -> Result<(), BakeError> {
        for idx in 0..self.libraries.len() {
            if let (Some(first), Some(last)) = (self.first[idx].take(), self.last[idx].take()) {
                let encoded = Value::list(first.args).to_bytes();
                self.replay(&last, &first.source, &encoded, first.answer.bytes())?;
            }
        }
        Ok(())
    }

    fn value(&self, source: &str, answer: &AnswerValue) -> Result<Value, BakeError> {
        let read = match answer {
            AnswerValue::Bytes(bytes) => {
                Value::from_bytes(bytes).map_err(|why| format!("invalid answer encoding: {why:?}"))
            }
            AnswerValue::Table(table) => {
                let plan = &self.plan;
                let mut sources = plan.sources.iter();
                match sources.find(|row| plan.str(row.name) == source) {
                    Some(row) => decode_table(plan, row.ty, table.bytes(), None)
                        .map(|value| value.expect("a value without a budget")),
                    None => Err("the plan has no such source".into()),
                }
            }
        };
        read.map_err(|message| BakeError::Failed {
            source: source.to_owned(),
            code: None,
            message,
        })
    }

    fn encode_args(&self, source: &str, args: &[u8]) -> Result<(Vec<u8>, Vec<Table>), BakeError> {
        match self.layouts.get(source) {
            Some(layouts) => {
                split_call_args(source, layouts, args).map_err(|message| BakeError::Failed {
                    source: source.to_owned(),
                    code: None,
                    message,
                })
            }
            None => Ok((args.to_vec(), Vec::new())),
        }
    }

    fn replay(
        &self,
        opening: &LiveOpening,
        source: &str,
        encoded_args: &[u8],
        expected: &[u8],
    ) -> Result<(), BakeError> {
        let (scalar, tables) = self.encode_args(source, encoded_args)?;
        let actual = opening.call(source, scalar, tables)?;
        if actual.bytes() != expected {
            return Err(BakeError::Stateful {
                source: source.to_owned(),
            });
        }
        Ok(())
    }
}

/// Scans app-local source files (ignoring comments and string literals) for direct calls to the
/// build machine's wall or monotonic clock, which could otherwise return identical coarse values
/// across back-to-back replay calls.
pub fn check_clock_reads(
    lang_id: &str,
    app_dir: &Path,
    files: &[PathBuf],
) -> Result<(), BakeError> {
    let app_canon = app_dir
        .canonicalize()
        .unwrap_or_else(|_| app_dir.to_path_buf());
    for file in files {
        let canon = file.canonicalize().unwrap_or_else(|_| file.clone());
        if !canon.starts_with(&app_canon) || !canon.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&canon) else {
            continue;
        };
        if let Some(symbol) = find_clock_symbol(lang_id, &text) {
            return Err(BakeError::ClockRead {
                file: file.clone(),
                symbol: symbol.to_owned(),
            });
        }
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
enum Tok {
    Ident(String),
    ColonColon,
    Dot,
    LParen,
    LBrace,
    RBrace,
    Other,
}

fn in_time_use_group(tokens: &[Tok], idx: usize) -> bool {
    let mut depth = 0usize;
    let mut j = idx;
    while j > 0 {
        j -= 1;
        match &tokens[j] {
            Tok::RBrace => depth += 1,
            Tok::LBrace if depth > 0 => depth -= 1,
            Tok::LBrace => {
                return j >= 2
                    && matches!(
                        (&tokens[j - 2], &tokens[j - 1]),
                        (Tok::Ident(m), Tok::ColonColon) if m == "time"
                    );
            }
            _ => {}
        }
    }
    false
}

fn find_clock_symbol(lang_id: &str, src: &str) -> Option<&'static str> {
    let tokens = tokenize(src, lang_id == "rust");
    match lang_id {
        "rust" => {
            for i in 0..tokens.len() {
                if let Tok::Ident(id) = &tokens[i] {
                    match id.as_str() {
                        "SystemTime" => {
                            if matches!(
                                (tokens.get(i + 1), tokens.get(i + 2)),
                                (Some(Tok::ColonColon), Some(Tok::Ident(n))) if n == "now"
                            ) {
                                return Some("SystemTime::now");
                            }
                            if i >= 3
                                && matches!(
                                    (&tokens[i - 3], &tokens[i - 2], &tokens[i - 1]),
                                    (Tok::Ident(t), Tok::ColonColon, Tok::Ident(m))
                                        if (t == "std" || t == "time") && m == "time"
                                )
                            {
                                return Some("std::time::SystemTime");
                            }
                            if i >= 2
                                && matches!(
                                    (&tokens[i - 2], &tokens[i - 1]),
                                    (Tok::Ident(m), Tok::ColonColon) if m == "time"
                                )
                            {
                                return Some("std::time::SystemTime");
                            }
                            if in_time_use_group(&tokens, i) {
                                return Some("std::time::SystemTime");
                            }
                        }
                        "Instant" => {
                            if matches!(
                                (tokens.get(i + 1), tokens.get(i + 2)),
                                (Some(Tok::ColonColon), Some(Tok::Ident(n))) if n == "now"
                            ) {
                                return Some("Instant::now");
                            }
                            if i >= 2
                                && matches!(
                                    (&tokens[i - 2], &tokens[i - 1]),
                                    (Tok::Ident(m), Tok::ColonColon) if m == "time"
                                )
                            {
                                return Some("std::time::Instant");
                            }
                            if in_time_use_group(&tokens, i) {
                                return Some("std::time::Instant");
                            }
                        }
                        "clock_gettime" => return Some("clock_gettime"),
                        "gettimeofday" => return Some("gettimeofday"),
                        _ => {}
                    }
                }
            }
            None
        }
        "c" | "cpp" => {
            for i in 0..tokens.len() {
                if let Tok::Ident(id) = &tokens[i] {
                    let is_call = matches!(tokens.get(i + 1), Some(Tok::LParen));
                    match id.as_str() {
                        "clock_gettime" if is_call => return Some("clock_gettime"),
                        "gettimeofday" if is_call => return Some("gettimeofday"),
                        "timespec_get" if is_call => return Some("timespec_get"),
                        "time" if is_call => return Some("time"),
                        "system_clock" | "steady_clock" | "high_resolution_clock"
                            if lang_id == "cpp" =>
                        {
                            return Some("std::chrono clock");
                        }
                        _ => {}
                    }
                }
            }
            None
        }
        "zig" => {
            for i in 0..tokens.len() {
                if let Tok::Ident(id) = &tokens[i] {
                    match id.as_str() {
                        "milliTimestamp" | "microTimestamp" | "nanoTimestamp" | "timestamp" => {
                            return Some("std.time");
                        }
                        "Instant" | "Timer"
                            if i >= 2
                                && matches!(
                                    (&tokens[i - 2], &tokens[i - 1]),
                                    (Tok::Ident(m), Tok::Dot) if m == "time"
                                ) =>
                        {
                            return Some("std.time");
                        }
                        "clock_gettime" => return Some("clock_gettime"),
                        _ => {}
                    }
                }
            }
            None
        }
        "laser" | "blood" => {
            for i in 0..tokens.len() {
                if let Tok::Ident(id) = &tokens[i] {
                    let is_call = matches!(tokens.get(i + 1), Some(Tok::LParen));
                    match id.as_str() {
                        "clock_gettime" if is_call => return Some("clock_gettime"),
                        "gettimeofday" if is_call => return Some("gettimeofday"),
                        "time" if is_call => return Some("time"),
                        _ => {}
                    }
                }
            }
            None
        }
        "swift" => {
            for i in 0..tokens.len() {
                if let Tok::Ident(id) = &tokens[i] {
                    match id.as_str() {
                        "Date"
                            if matches!(tokens.get(i + 1), Some(Tok::LParen))
                                || matches!(
                                    (tokens.get(i + 1), tokens.get(i + 2)),
                                    (Some(Tok::Dot), Some(Tok::Ident(n))) if n == "now"
                                ) =>
                        {
                            return Some("Date");
                        }
                        "ContinuousClock" => return Some("ContinuousClock"),
                        "SuspendingClock" => return Some("SuspendingClock"),
                        "CFAbsoluteTimeGetCurrent" => return Some("CFAbsoluteTimeGetCurrent"),
                        "clock_gettime" => return Some("clock_gettime"),
                        "gettimeofday" => return Some("gettimeofday"),
                        _ => {}
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Strips `//` and `/* ... */` comments (nested when `nested_comments` is true) and string/char
/// literals, yielding identifiers and minimal punctuation tokens.
fn tokenize(src: &str, nested_comments: bool) -> Vec<Tok> {
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut out = Vec::new();
    while i < n {
        if b[i] == b'/' && i + 1 < n && b[i + 1] == b'/' {
            i += 2;
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i] == b'/' && i + 1 < n && b[i + 1] == b'*' {
            i += 2;
            let mut depth = 1usize;
            while i < n && depth > 0 {
                if nested_comments && b[i] == b'/' && i + 1 < n && b[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && i + 1 < n && b[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Rust raw string literal: r"..." / r#"..."# / br#"..."#
        if nested_comments && (b[i] == b'r' || (b[i] == b'b' && i + 1 < n && b[i + 1] == b'r')) {
            let mut j = i + if b[i] == b'b' { 2 } else { 1 };
            let mut hashes = 0usize;
            while j < n && b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < n && b[j] == b'"' {
                j += 1;
                while j < n {
                    if b[j] == b'"' {
                        let mut k = j + 1;
                        let mut seen = 0usize;
                        while k < n && seen < hashes && b[k] == b'#' {
                            seen += 1;
                            k += 1;
                        }
                        if seen == hashes {
                            j = k;
                            break;
                        }
                    }
                    j += 1;
                }
                i = j;
                out.push(Tok::Other);
                continue;
            }
        }
        if b[i] == b'"' {
            i += 1;
            while i < n {
                if b[i] == b'\\' && i + 1 < n {
                    i += 2;
                } else if b[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(Tok::Other);
            continue;
        }
        if b[i] == b'\'' {
            // Skip char literal `'a'` or `'\n'`, but don't swallow Rust lifetimes like `'a`.
            let save = i;
            i += 1;
            if i < n && b[i] == b'\\' {
                i += 2;
                while i < n && b[i] != b'\'' && b[i] != b'\n' {
                    i += 1;
                }
                if i < n && b[i] == b'\'' {
                    i += 1;
                    out.push(Tok::Other);
                    continue;
                }
            } else if i + 1 < n && b[i + 1] == b'\'' {
                i += 2;
                out.push(Tok::Other);
                continue;
            }
            i = save + 1;
            out.push(Tok::Other);
            continue;
        }
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let start = i;
            i += 1;
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(src[start..i].to_owned()));
            continue;
        }
        if b[i] == b':' && i + 1 < n && b[i + 1] == b':' {
            out.push(Tok::ColonColon);
            i += 2;
            continue;
        }
        if b[i] == b'.' {
            out.push(Tok::Dot);
            i += 1;
            continue;
        }
        if b[i] == b'(' {
            out.push(Tok::LParen);
            i += 1;
            continue;
        }
        if b[i] == b'{' {
            out.push(Tok::LBrace);
            i += 1;
            continue;
        }
        if b[i] == b'}' {
            out.push(Tok::RBrace);
            i += 1;
            continue;
        }
        if !b[i].is_ascii_whitespace() {
            out.push(Tok::Other);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
#[path = "bake_tests.rs"]
mod tests;
