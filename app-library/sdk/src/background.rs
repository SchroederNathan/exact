//! Headless background work scheduling (`BGTaskScheduler` on iOS, `JobScheduler` on Android,
//! while-running scheduler on desktop, deterministic test clock under `exact test`)
//! (LLP 1279 step 5, LLP 1266.003).

use crate::{abi, runtime, value::Value, Error};
use std::time::Duration;

/// Class of scheduled background work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    /// Short periodic refresh (`BGAppRefreshTask` / periodic `JobScheduler` job).
    Refresh,
    /// Longer maintenance work (`BGProcessingTask` / constrained `JobScheduler` job).
    Processing,
}

impl TaskKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Refresh => "refresh",
            Self::Processing => "processing",
        }
    }
}

/// Host background scheduling availability report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Availability {
    /// `"system-relaunch"` (iOS/Android), `"while-running"` (desktop), or `"none"` (web/tvOS).
    pub lifetime: String,
    pub reason: String,
}

/// Specification for registering a recurring background task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskSpec {
    pub kind: TaskKind,
    /// Declared Contract/library source name invoked headlessly when woken.
    pub source: String,
    pub earliest: Option<Duration>,
    pub requires_network: bool,
    pub requires_power: bool,
}

impl TaskSpec {
    pub fn refresh(source: impl Into<String>) -> Self {
        Self {
            kind: TaskKind::Refresh,
            source: source.into(),
            earliest: None,
            requires_network: false,
            requires_power: false,
        }
    }

    pub fn processing(source: impl Into<String>) -> Self {
        Self {
            kind: TaskKind::Processing,
            source: source.into(),
            earliest: None,
            requires_network: false,
            requires_power: false,
        }
    }

    pub fn earliest(mut self, delay: Duration) -> Self {
        self.earliest = Some(delay);
        self
    }

    pub fn requires_network(mut self, yes: bool) -> Self {
        self.requires_network = yes;
        self
    }

    pub fn requires_power(mut self, yes: bool) -> Self {
        self.requires_power = yes;
        self
    }
}

/// Specification for requesting a one-shot background execution.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestSpec {
    pub earliest: Option<Duration>,
    pub requires_network: bool,
    pub requires_power: bool,
}

impl RequestSpec {
    pub fn earliest(mut self, delay: Duration) -> Self {
        self.earliest = Some(delay);
        self
    }

    pub fn requires_network(mut self, yes: bool) -> Self {
        self.requires_network = yes;
        self
    }

    pub fn requires_power(mut self, yes: bool) -> Self {
        self.requires_power = yes;
        self
    }
}

fn opt_ms(d: Option<Duration>) -> Value {
    match d {
        Some(dur) => Value::Option(Some(Box::new(Value::Number(dur.as_millis() as f64)))),
        None => Value::Option(None),
    }
}

/// Queries the host's honest background scheduling capability.
pub async fn availability() -> Result<Availability, Error> {
    let val =
        runtime::current(|rt| rt.bg_op(abi::bg_action::AVAILABILITY, String::new(), Value::Unit))
            .await?;
    let Value::List(mut items) = val else {
        return Err(Error::code("E_PROTOCOL", "invalid background availability"));
    };
    if items.len() != 2 {
        return Err(Error::code("E_PROTOCOL", "invalid availability length"));
    }
    let reason = match items.pop() {
        Some(Value::Text(s)) => s,
        _ => String::new(),
    };
    let lifetime = match items.pop() {
        Some(Value::Text(s)) => s,
        _ => String::new(),
    };
    Ok(Availability { lifetime, reason })
}

/// Registers a recurring background task (`task_id`) whose wake opens the library without a screen
/// and invokes `spec.source`.
pub async fn register(task_id: &str, spec: &TaskSpec) -> Result<(), Error> {
    let extra = Value::List(vec![
        Value::Text(spec.kind.as_str().into()),
        Value::Text(spec.source.clone()),
        opt_ms(spec.earliest),
        Value::Bool(spec.requires_network),
        Value::Bool(spec.requires_power),
    ]);
    let _ = runtime::current(|rt| rt.bg_op(abi::bg_action::REGISTER, task_id.to_owned(), extra))
        .await?;
    Ok(())
}

/// Requests a coalesced one-shot background wake for a declared task.
pub async fn request(task_id: &str, spec: &RequestSpec) -> Result<(), Error> {
    let extra = Value::List(vec![
        opt_ms(spec.earliest),
        Value::Bool(spec.requires_network),
        Value::Bool(spec.requires_power),
    ]);
    let _ =
        runtime::current(|rt| rt.bg_op(abi::bg_action::REQUEST, task_id.to_owned(), extra)).await?;
    Ok(())
}

/// Unregisters and cancels any scheduled background wake for `task_id`.
pub async fn unregister(task_id: &str) -> Result<(), Error> {
    let _ = runtime::current(|rt| {
        rt.bg_op(abi::bg_action::UNREGISTER, task_id.to_owned(), Value::Unit)
    })
    .await?;
    Ok(())
}
