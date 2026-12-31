//! Runtime transport for generated typed device package bindings (`exact_packages`)
//! (LLP 1279 step 5c).

use crate::{runtime, value::Value, Error};
use std::future::poll_fn;
use std::task::Poll;

/// Calls one device package operation asynchronously through the host's provider.
#[doc(hidden)]
pub async fn call(
    package: &str,
    operation: &str,
    args: Value,
    views: Vec<Vec<u8>>,
) -> Result<(Value, Vec<Vec<u8>>), Error> {
    let fut = runtime::current(|rt| rt.package_call(package, operation, args, views));
    fut.await
}

/// Subscribes to a device package event stream, decoding each sample via `decode`.
#[doc(hidden)]
pub fn subscribe<T>(
    package: &str,
    event: &str,
    args: Value,
    views: Vec<Vec<u8>>,
    decode: impl Fn(&Value, &mut [Vec<u8>]) -> Option<T> + 'static,
) -> PackageEvents<T> {
    let label = format!("{package}.{event}");
    PackageEvents::subscribe(package, event, args, views, move |val, mut views| {
        decode(&val, &mut views)
            .ok_or_else(|| Error::code("E_PROTOCOL", format!("unexpected event from {label}")))
    })
}

/// Async stream of typed events or samples emitted by a device package.
///
/// Dropping `PackageEvents` automatically unsubscribes (`EXACT_PACKAGE_UNSUBSCRIBE`).
pub struct PackageEvents<T> {
    sub_id: u64,
    decode: Box<dyn Fn(Value, Vec<Vec<u8>>) -> Result<T, Error>>,
    closed: bool,
}

impl<T> PackageEvents<T> {
    #[doc(hidden)]
    pub fn subscribe(
        package: &str,
        event: &str,
        args: Value,
        views: Vec<Vec<u8>>,
        decode: impl Fn(Value, Vec<Vec<u8>>) -> Result<T, Error> + 'static,
    ) -> Self {
        let sub_id = runtime::current(|rt| rt.package_subscribe(package, event, args, views));
        Self {
            sub_id,
            decode: Box::new(decode),
            closed: false,
        }
    }

    /// Awaits the next event or sample, returning `None` when the subscription ends cleanly.
    pub async fn next(&mut self) -> Option<Result<T, Error>> {
        if self.closed {
            return None;
        }
        let sub_id = self.sub_id;
        let item = poll_fn(|cx| {
            runtime::try_current(|rt| rt.poll_package_event(sub_id, cx))
                .unwrap_or(Poll::Ready(None))
        })
        .await;
        match item {
            Some(Ok((val, views))) => Some((self.decode)(val, views)),
            Some(Err(err)) => {
                self.closed = true;
                Some(Err(err))
            }
            None => {
                self.closed = true;
                None
            }
        }
    }
}

impl<T> Drop for PackageEvents<T> {
    fn drop(&mut self) {
        if !self.closed {
            self.closed = true;
            let _ = runtime::try_current(|rt| rt.package_unsubscribe(self.sub_id));
        }
    }
}
