//! What an app's Rust code uses to answer its sources (LLP 1279.000 D2, D3, D5).
//!
//! Each call is a future on the library's one thread. A turn runs the futures that can go on, and
//! ends when none can.
pub mod background;
mod blocking;
pub mod files;
pub mod http;
#[doc(hidden)]
pub mod join;
pub mod json;
pub mod life;
pub mod packages;
pub mod platform;
mod random;
mod refresh;
mod runtime;
pub mod secrets;
pub mod slab;
pub mod socket;
mod spawn;
mod state;
pub mod stream;
mod sync;
mod table;
mod time;
mod timeout;
mod value;

pub use blocking::blocking;
pub use exact_library_abi as abi;
pub use join::join_all;
pub use life::life;
pub use packages::PackageEvents;
pub use random::{random_array, random_bytes};
pub use refresh::{refresh, refresh_all, refresh_many, refresher, Refresher};
#[cfg(not(target_arch = "wasm32"))]
pub use runtime::thread;
pub use slab::{Row, Rows};
pub use spawn::spawn;
pub use state::State;
pub use stream::{Bytes, Every, EveryStream, Latest, Stream};
pub use sync::{channel, Receiver, Sender, TryRecvError, TrySendError};
pub use table::{Table, TableBuilder, TableEditor};
pub use time::{
    interval, now, now_duration, now_ms, sleep, timeout, Elapsed, Instant, Interval, Sleep,
};

use std::fmt;

/// Why a source has no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub code: String,
    pub message: String,
}

impl Error {
    pub fn code(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

impl From<http::Error> for Error {
    fn from(err: http::Error) -> Self {
        Self::code(err.code, err.message)
    }
}

impl From<socket::Error> for Error {
    fn from(err: socket::Error) -> Self {
        Self::code(err.code, err.message)
    }
}

impl From<json::Error> for Error {
    fn from(err: json::Error) -> Self {
        Self::code("E_JSON", err.to_string())
    }
}

/// Whether an earlier library instance of this session failed, so its state is gone.
pub fn after_failure() -> bool {
    runtime::current(|runtime| runtime.after_failure())
}

/// Closes this library after the turn. The next call opens a new one.
pub fn reopen() {
    runtime::current(|runtime| runtime.reopen());
}

/// Exports the WebAssembly entry points for `$app`, with `$library` returning its table.
#[doc(hidden)]
#[macro_export]
macro_rules! export_wasm {
    ($app:ty, $library:expr) => {
        #[no_mangle]
        pub extern "C" fn exact_library() -> *const $crate::abi::Library {
            $library()
        }

        #[no_mangle]
        pub extern "C" fn exact_reserve(length: usize) -> *mut u8 {
            $crate::__private::wasm::reserve(length)
        }

        #[no_mangle]
        pub extern "C" fn exact_alloc(length: usize) -> *mut u8 {
            $crate::__private::wasm::alloc(length)
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_free(ptr: *mut u8, length: usize) {
            unsafe { $crate::__private::wasm::free(ptr, length) }
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_drop_view(handle: u64) {
            unsafe { $crate::__private::wasm::drop_view(handle) }
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_open(
            host: *const $crate::abi::Host,
        ) -> *mut ::core::ffi::c_void {
            unsafe { $crate::__private::wasm::open::<$app>(host) }
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_turn(
            app: *mut ::core::ffi::c_void,
            events: *const $crate::abi::Batch,
            work: *mut $crate::abi::Batch,
        ) -> i32 {
            unsafe { $crate::__private::wasm::turn::<$app>(app, events, work) }
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_release(app: *mut ::core::ffi::c_void) {
            unsafe { $crate::__private::wasm::release::<$app>(app) }
        }

        #[no_mangle]
        pub unsafe extern "C" fn exact_close(app: *mut ::core::ffi::c_void) {
            unsafe { $crate::__private::wasm::close::<$app>(app) }
        }
    };
}

/// Makes `app.rs` the library of its app:
/// - `exact_app::export!(App: notes, addNote);` exports typed inherent source methods,
/// - `exact_app::export!(App: notes; best);` exports typed sources and direct functions,
/// - `exact_app::export!(direct: best);` exports only direct functions.
#[macro_export]
macro_rules! export {
    (direct: $($direct:ident),+ $(,)?) => {
        ::exact_types::__exact_export!(direct: $($direct),+);
    };
    ($app:ty: $($source:ident),* $(,)? ; $($direct:ident),+ $(,)?) => {
        ::exact_types::__exact_export!($app: $($source),* ; $($direct),+);
    };
    ($app:ty: $($source:ident),+ $(,)?) => {
        ::exact_types::__exact_export!($app: $($source),+);
    };
}

/// Generated glue and carrier test internals; not part of the author surface.
#[doc(hidden)]
pub mod __private {
    #[cfg(target_arch = "wasm32")]
    pub use crate::runtime::wasm;
    pub use crate::runtime::{library, Function};
    pub use crate::stream::{IntoStreamOutcome, StreamPayload};
    pub use crate::table::{AnswerTable, RawKept, RawTable};
    pub use crate::value::{ContractValue, Value};
    use crate::{abi, Error};
    use std::{future::Future, pin::Pin, rc::Rc};

    pub enum Answer {
        Value(Value),
        Table(AnswerTable),
        /// A stream source's future finished cleanly; `EXACT_STREAM_END` is sent once its last
        /// `Stream<T, Mode>` handle drops.
        StreamDone,
    }

    impl From<Value> for Answer {
        fn from(value: Value) -> Self {
            Self::Value(value)
        }
    }

    pub type Answering = Pin<Box<dyn Future<Output = Result<Answer, Error>>>>;

    pub trait App: Default + 'static {
        fn call(self: Rc<Self>, source: &str, args: Vec<Value>, tables: Vec<RawTable>)
            -> Answering;
    }

    #[derive(Default)]
    pub struct DirectOnly;

    impl App for DirectOnly {
        fn call(self: Rc<Self>, source: &str, _: Vec<Value>, _: Vec<RawTable>) -> Answering {
            let source = source.to_owned();
            Box::pin(async move { Err(Error::code("E_UNKNOWN", source)) })
        }
    }

    pub fn exports(sources: &[&str]) -> &'static [u8] {
        exports_with_functions(sources, &[])
    }

    pub fn exports_with_functions(sources: &[&str], functions: &[(&str, &str)]) -> &'static [u8] {
        let entry = |kind: u8, name: &str, digest: &str| {
            Value::List(vec![
                Value::Number(f64::from(kind)),
                name.into(),
                digest.into(),
            ])
        };
        let mut items = Vec::with_capacity(sources.len() + functions.len());
        for &name in sources {
            items.push(entry(abi::export::SOURCE, name, ""));
        }
        for &(name, digest) in functions {
            items.push(entry(abi::export::FUNCTION, name, digest));
        }
        let mut exports = Vec::new();
        Value::List(items).encode(&mut exports);
        exports.leak()
    }
}
