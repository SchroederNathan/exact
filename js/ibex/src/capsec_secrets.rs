//! JavaScript `exact:secrets` binding over the engine-free [`exact_service_secrets`] crate
//! (LLP 1172.009.000 D1–D3, LLP 1279.000 D4).
//!
//! All grant admission, compare-and-swap tracking, size bounds, and disclosure checks live in
//! `exact-service-secrets` so compiled app code shares them without linking a JS engine.
//!
//! - A read runs only while an export runs, never while the module evaluates.
//! - A write or removal runs only in the one-shot `send` that the HTTP gate also opens.
//! - A write or removal of a name the call read or wrote fails with `ECHANGED` when another
//!   writer changed the item since.
//! - In a session actor all three run in every turn once the module has loaded, and what the
//!   instance read or wrote takes the place of what the call did.
//! - Every call settles a promise. A failure carries a code and never a value.
//!
//! An engine reaches this module only through the [`Bind`] that `with_secret_store` makes, so
//! a host that never calls it links neither this carrier nor the disclosure check (P9). It
//! keeps only the check that refuses a module with `secret.keep` lines.

use crate::capsec::{carrier_error_js, js_str, wrap_frozen_binding};
use exact_js_api::RuntimeFault;
use exact_service_authority::CapSecSession;
use exact_service_secrets::{ExactSecretCarrier, SecretCall, SecretFailure, SecretStore};
use ibex_value::Value as JsValue;
use ibex_vm::Vm;
use ibex_vm::promise::{PROMISE_FULFILLED, PROMISE_REJECTED, alloc_promise, settle_promise};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Mints the `exact:secrets` namespace for a package.
pub(crate) type Mint = Arc<dyn Fn(&mut Vm, &str) -> Result<JsValue, JsValue> + Send + Sync>;

/// Opens the secrets of one engine, whose writes run only while the flag is set. Calls that
/// wait at the same time each have an engine, so none sees what another read.
pub(crate) type Bind =
    Arc<dyn Fn(&CapSecSession, &[String], Arc<AtomicBool>) -> (Mint, Arc<dyn Watch>) + Send + Sync>;

/// What an engine tells its secrets about the call that runs.
pub(crate) trait Watch: Send + Sync {
    /// Forget what an earlier call read or wrote.
    fn begin(&self);

    /// Admit operations while an export runs. Module evaluation finds the gate shut.
    fn set_open(&self, open: bool);

    /// Why the call's outcome, its answer and console lines or its fault, must not be
    /// delivered.
    fn refuse(&self, outcome: Result<(&[u8], &[String]), &RuntimeFault>) -> Option<RuntimeFault>;
}

struct JsSecretWatch(Arc<SecretCall>);

impl Watch for JsSecretWatch {
    fn begin(&self) {
        self.0.begin();
    }

    fn set_open(&self, open: bool) {
        self.0.set_open(open);
    }

    fn refuse(&self, outcome: Result<(&[u8], &[String]), &RuntimeFault>) -> Option<RuntimeFault> {
        let why = match outcome {
            Ok((bytes, console)) => self.0.refuse_answer(bytes, console),
            Err(fault) => self.0.refuse_failure(&fault_detail(fault)),
        }?;
        Some(RuntimeFault::runtime_error(why))
    }
}

fn fault_detail(fault: &RuntimeFault) -> String {
    match fault {
        RuntimeFault::ForbiddenGlobal { name } | RuntimeFault::UnknownExport { name } => {
            name.clone()
        }
        RuntimeFault::UnsettledMicrotask { detail }
        | RuntimeFault::InvalidBytecode { detail }
        | RuntimeFault::BadArguments { detail } => detail.clone(),
        RuntimeFault::RuntimeError {
            detail,
            source_code,
        } => format!("{detail} {}", source_code.as_deref().unwrap_or_default()),
        RuntimeFault::EngineRetired { prior_fault } => prior_fault.clone(),
        RuntimeFault::MemoryLimitExceeded { .. } | RuntimeFault::TurnTimeout { .. } => {
            String::new()
        }
    }
}

/// The secrets a module reaches in `store`.
pub(crate) fn bind(store: Arc<dyn SecretStore>) -> Bind {
    Arc::new(move |session, lines, armed| {
        let call = Arc::<SecretCall>::default();
        let store = store.clone();
        let carrier = ExactSecretCarrier::new(session.clone(), store, lines, call.clone(), armed);
        let carrier = Arc::new(carrier);
        let mint: Mint = Arc::new(move |vm, principal| mint_binding(vm, &carrier, principal));
        let watch: Arc<dyn Watch> = Arc::new(JsSecretWatch(call));
        (mint, watch)
    })
}

fn failure_to_js_error(failure: SecretFailure, vm: &mut Vm) -> JsValue {
    match failure {
        SecretFailure::Carrier(error) => carrier_error_js(vm, error),
        SecretFailure::Coded(code, message) => coded_error(vm, code, &message),
    }
}

/// An `Error` whose `code` property is `code`.
fn coded_error(vm: &mut Vm, code: &str, message: &str) -> JsValue {
    let error = vm.make_type_error(message);
    let Some(ptr) = error.as_ptr().filter(|_| error.is_object()) else {
        return error;
    };
    let saved = vm.push_root(error);
    if let Ok(text) = vm.alloc_str(code) {
        let atom = vm.roots.atoms.intern("code");
        let live = vm.root_at(saved).as_ptr().unwrap_or(ptr);
        let _ = ibex_vm::object::put_own_prop_unchecked(vm, live, atom, JsValue::from_string(text));
    }
    let error = vm.root_at(saved);
    vm.pop_roots(saved);
    error
}

/// A promise already settled with `result`.
fn settled(vm: &mut Vm, result: Result<JsValue, JsValue>) -> Result<JsValue, JsValue> {
    let (state, value) = match result {
        Ok(value) => (PROMISE_FULFILLED, value),
        Err(error) => (PROMISE_REJECTED, error),
    };
    let saved = vm.push_root(value);
    let promise = alloc_promise(vm).map_err(|_| {
        vm.pop_roots(saved);
        vm.make_range_error("out of memory")
    })?;
    let promise_root = vm.push_root(JsValue::from_object(promise));
    let value = vm.root_at(saved);
    let live = vm.root_at(promise_root).as_ptr().unwrap_or(promise);
    let _ = settle_promise(vm, live, state, value);
    let promise = vm.root_at(promise_root);
    vm.pop_roots(saved);
    Ok(promise)
}

fn name_arg(vm: &mut Vm, args: &[JsValue], call: &str) -> Result<String, JsValue> {
    args.first()
        .copied()
        .and_then(|value| js_str(vm, value))
        .map(|name| name.into_owned())
        .ok_or_else(|| vm.make_type_error(&format!("secrets.{call} requires a string name")))
}

/// The frozen `exact:secrets` namespace for `principal`.
fn mint_binding(
    vm: &mut Vm,
    carrier: &Arc<ExactSecretCarrier>,
    principal: &str,
) -> Result<JsValue, JsValue> {
    let saved = vm.push_root(JsValue::UNDEFINED);
    let mut fns = Vec::with_capacity(3);
    for call in ["read", "write", "remove"] {
        let carrier = carrier.clone();
        let principal = principal.to_owned();
        let minted = vm.mint_host_cap(
            match call {
                "read" => "exact:secrets.read",
                "write" => "exact:secrets.write",
                _ => "exact:secrets.remove",
            },
            Box::new(move |vm, _this, args| {
                let outcome = run(vm, &carrier, &principal, call, args);
                settled(vm, outcome)
            }),
        );
        match minted {
            Ok((function, _)) => fns.push(vm.push_root(function)),
            Err(_) => {
                vm.pop_roots(saved);
                return Err(vm.make_range_error("capability table exhausted"));
            }
        }
    }
    let entries: Vec<(&str, JsValue)> = ["read", "write", "remove"]
        .into_iter()
        .zip(fns.iter().map(|&root| vm.root_at(root)))
        .collect();
    let binding = wrap_frozen_binding(vm, &entries);
    vm.pop_roots(saved);
    binding
}

fn run(
    vm: &mut Vm,
    carrier: &ExactSecretCarrier,
    principal: &str,
    call: &str,
    args: &[JsValue],
) -> Result<JsValue, JsValue> {
    let name = name_arg(vm, args, call)?;
    let result = match call {
        "read" => carrier.read(principal, &name).map(Some),
        "write" => {
            let Some(value) = args.get(1).copied().and_then(|v| js_str(vm, v)) else {
                return Err(
                    vm.make_type_error("secrets.write(name, value) requires a string value")
                );
            };
            let value = value.into_owned();
            carrier.write(principal, &name, Some(&value)).map(|()| None)
        }
        _ => carrier.write(principal, &name, None).map(|()| None),
    };
    match result {
        Ok(Some(Some(value))) => {
            let text = vm
                .alloc_str(&value)
                .map_err(|_| vm.make_range_error("out of memory"))?;
            Ok(JsValue::from_string(text))
        }
        Ok(Some(None)) => Ok(JsValue::NULL),
        Ok(None) => Ok(JsValue::UNDEFINED),
        Err(failure) => Err(failure_to_js_error(failure, vm)),
    }
}
