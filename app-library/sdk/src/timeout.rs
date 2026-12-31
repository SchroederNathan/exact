//! Per-request HTTP time limits for compiled Rust app code (LLP 1279, step 2).

use crate::{http::Request, value::Value};
use std::time::Duration;

/// How long Exact waits for an HTTP request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Timeout {
    /// Ends only silence, not a long transfer.
    #[default]
    Idle,
    /// No time limit.
    None,
    /// Ends the request after this many milliseconds in all.
    LimitMs(u64),
}

impl Timeout {
    pub(crate) fn encode(self) -> Value {
        match self {
            Timeout::Idle => Value::Option(None),
            Timeout::None => Value::Option(Some(Box::new(Value::Number(0.0)))),
            Timeout::LimitMs(ms) => Value::Option(Some(Box::new(Value::Number(ms as f64)))),
        }
    }
}

impl Request {
    /// Sets a total time limit for this request, covering redirects and reading the reply.
    /// Non-zero durations below 1 ms (and `Duration::ZERO`) clamp to 1 ms; use
    /// [`Self::no_timeout`] to disable the timeout.
    pub fn timeout(mut self, limit: Duration) -> Self {
        // Carrier whole-number decoding accepts values strictly below 9e15.
        const MAX_TIMEOUT_MS: u128 = 8_999_999_999_999_999;
        let ms = limit.as_millis().clamp(1, MAX_TIMEOUT_MS) as u64;
        self.timeout = Timeout::LimitMs(ms);
        self
    }

    /// Disables both silence and total time limits for this request.
    pub fn no_timeout(mut self) -> Self {
        self.timeout = Timeout::None;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http;

    #[test]
    fn timeout_builder_encodes_default_limit_and_none() {
        let default = http::get("https://example.test/");
        assert_eq!(default.timeout.encode(), Value::Option(None));

        let limited = http::get("https://example.test/").timeout(Duration::from_millis(250));
        assert_eq!(
            limited.timeout.encode(),
            Value::Option(Some(Box::new(Value::Number(250.0))))
        );

        let sub_ms = http::get("https://example.test/").timeout(Duration::ZERO);
        assert_eq!(
            sub_ms.timeout.encode(),
            Value::Option(Some(Box::new(Value::Number(1.0))))
        );

        let unlimited = http::get("https://example.test/").no_timeout();
        assert_eq!(
            unlimited.timeout.encode(),
            Value::Option(Some(Box::new(Value::Number(0.0))))
        );

        let huge = http::get("https://example.test/").timeout(Duration::MAX);
        match huge.timeout.encode() {
            Value::Option(Some(inner)) => match *inner {
                Value::Number(n) => assert!(n > 0.0 && n < 9e15, "timeout {n} must be < 9e15"),
                other => panic!("unexpected inner: {other:?}"),
            },
            other => panic!("unexpected timeout: {other:?}"),
        }
    }
}
