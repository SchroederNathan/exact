//! What the widget extension reads of a session (LLP 1126.000 D5).
use crate::Session;
#[cfg(any(exact_activities, test))]
use exact_plan::{SlotsId, Value};
use std::ffi::c_void;

/// A `time` that ticks: 1 for `relative`, 2 for `timer` and 3 for `countdown`, with its instant
/// in `unix_ms`. Zero for any other node, whose text the scene holds.
///
/// # Safety
/// The session is live and exclusive, and `unix_ms` is writable.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_time(raw: *mut c_void, node: u32, unix_ms: *mut f64) -> u32 {
    let session = &mut *raw.cast::<Session>();
    let time = session
        .engine()
        .ok()
        .and_then(|loaded| loaded.engine.live_time(node));
    let Some((instant, format)) = time else {
        return 0;
    };
    *unix_ms = instant;
    match format {
        "relative" => 1,
        "timer" => 2,
        "countdown" => 3,
        _ => 0,
    }
}

/// Give WidgetKit the interval that produced the fraction in the settled frame.
///
/// # Safety
/// The session is live and exclusive. The three outputs are writable.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_interval(
    raw: *mut c_void,
    node: u32,
    start_ms: *mut f64,
    end_ms: *mut f64,
    countdown: *mut bool,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let Some(interval) = session
        .engine()
        .ok()
        .and_then(|loaded| loaded.engine.live_progress(node))
    else {
        return false;
    };
    (*start_ms, *end_ms, *countdown) = interval;
    true
}

/// The nearest accent in both appearances. False leaves the choice to the system.
///
/// # Safety
/// The session is live and exclusive. Both outputs are writable.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_accent(
    raw: *mut c_void,
    node: u32,
    light: *mut u32,
    dark: *mut u32,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let Some(pair) = session
        .engine()
        .ok()
        .and_then(|loaded| loaded.engine.node_accent(node))
    else {
        return false;
    };
    [*light, *dark] = pair;
    true
}

/// The state in `text` for the plan of an activity, or none for the plan of a widget.
#[cfg(any(exact_activities, test))]
fn activity_state(
    plan: &exact_plan::Plan,
    text: &[u8],
) -> Option<Result<(SlotsId, Value), String>> {
    use exact_js_value::{from_json_text, Shape};
    let mut slots = plan.slots.iter();
    let index = slots.position(|slot| plan.str(slot.name) == "snapshot_state")?;
    let id = SlotsId(index as u32);
    let text = std::str::from_utf8(text).ok();
    let shape = Shape::from_plan(plan, plan.slot(id).ty).ok();
    let value = text
        .zip(shape)
        .and_then(|(text, shape)| from_json_text(text, &shape).ok());
    Some(
        value
            .map(|value| (id, value))
            .ok_or("the state has another shape".into()),
    )
}

/// Show the props in `bytes`, one entry that the app saved, or the state of a Live Activity as
/// JSON. False when they have another shape, as those of another version of the app.
///
/// # Safety
/// The session is live, open and exclusive. `bytes` is readable for `len`.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_settle(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let text = std::slice::from_raw_parts(bytes, len);
    crate::watch_state::settle(session, |plan| {
        #[cfg(any(exact_activities, test))]
        if let Some(state) = activity_state(plan, text) {
            return Ok(vec![state?]);
        }
        exact_plan_observe::restore_snapshot(plan, text).map(|props| vec![props])
    })
}

/// Show the widget with the choices in `bytes`, each a parameter's name and its value separated
/// by NUL. A value that this version of the app does not offer leaves the default. A chosen row of
/// the app is any text, and `none` until the person chooses.
///
/// # Safety
/// The session is live, open and exclusive. `bytes` is readable for `len`.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_choose(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let text = crate::captured_session::read(bytes, len);
    let loaded = session.engine().ok();
    let defaults = loaded.and_then(|loaded| loaded.engine.slot_by_name("snapshot_configuration"));
    let defaults = defaults.cloned();
    crate::watch_state::settle(session, |plan| {
        Ok(vec![exact_plan_observe::restore_choices(
            plan,
            defaults.as_ref(),
            text?,
        )?])
    })
}

#[cfg(any(feature = "ibex-carrier", exact_app_library, test))]
fn refresh_plan(plan: &[u8]) -> Option<exact_plan::Plan> {
    use exact_plan::{Plan, TypeKind};

    let mut parts = plan.splitn(2, |byte| *byte == 0);
    let kind = std::str::from_utf8(parts.next()?).ok()?;
    let plan = Plan::decode_snapshot(parts.next()?, kind).ok()?;
    let source = plan.source(plan.snapshot_refresh?);
    let param = plan.source_param(source.params.iter().next()?);
    if source.params.len != 1 || plan.type_(param.ty).kind != TypeKind::Number {
        return None;
    }

    let slot = plan
        .slots
        .iter()
        .find(|slot| plan.str(slot.name) == "snapshot_props")?;
    let result = plan.type_(source.ty);
    let entry = plan.type_(result.elem?);
    let mut fields = entry.fields.iter().map(|id| plan.field(id));
    let date = fields.next()?;
    let props = fields.next()?;
    if result.kind != TypeKind::List
        || entry.kind != TypeKind::Record
        || entry.fields.len != 2
        || plan.str(date.name) != "date"
        || plan.type_(date.ty).kind != TypeKind::Number
        || plan.str(props.name) != "props"
        || props.ty != slot.ty
        || plan.type_(props.ty).kind != TypeKind::Record
    {
        return None;
    }
    Some(plan)
}

#[cfg(any(feature = "ibex-carrier", test))]
fn refresh_config() -> exact_js_api::EngineConfig {
    exact_js_api::EngineConfig {
        memory_limit_bytes: 8 << 20,
        runaway_timeout_ms: 500,
        grant_limit: Some(Default::default()),
        ..Default::default()
    }
}

#[cfg(any(feature = "ibex-carrier", exact_app_library, test))]
fn timeline(plan: &exact_plan::Plan, value: exact_plan::Value) -> Option<String> {
    let ty = plan.source(plan.snapshot_refresh?).ty;
    if !value.conforms(plan, ty) {
        return None;
    }
    exact_plan_observe::save_widget_value(plan, ty, &value)
}

#[cfg(any(feature = "ibex-carrier", test))]
fn refresh(plan: &[u8], ibc: &[u8], now_ms: f64) -> Option<String> {
    use exact_js_ibex::{signatures_from_plan, IbexRuntime};
    let plan = refresh_plan(plan)?;
    let name = plan.str(plan.source(plan.snapshot_refresh?).name);
    let signatures = signatures_from_plan(&plan).ok()?;
    let mut runtime =
        IbexRuntime::from_bytecode("widget.ibc", ibc.to_vec(), signatures, refresh_config())
            .ok()?;
    let value = runtime
        .call(name, &[exact_plan::Value::Number(now_ms)])
        .ok()?;
    timeline(&plan, value)
}

/// Run the snapshot's refresh without an app session. The plan follows the NUL-terminated
/// widget kind. Return the timeline length, including zero for an empty list, or -1 on failure.
///
/// # Safety
/// The inputs are readable for their lengths. The output is writable for `capacity` bytes
/// and disjoint from the inputs.
#[cfg(any(feature = "ibex-carrier", test))]
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_refresh(
    plan: *const u8,
    plan_len: usize,
    ibc: *const u8,
    ibc_len: usize,
    now_ms: f64,
    out: *mut u8,
    capacity: usize,
) -> isize {
    run_refresh(
        (plan, plan_len),
        (ibc, ibc_len),
        now_ms,
        out,
        capacity,
        refresh,
    )
}

#[cfg(any(feature = "ibex-carrier", test))]
unsafe fn run_refresh(
    (plan, plan_len): (*const u8, usize),
    (ibc, ibc_len): (*const u8, usize),
    now_ms: f64,
    out: *mut u8,
    capacity: usize,
    run: impl FnOnce(&[u8], &[u8], f64) -> Option<String>,
) -> isize {
    if plan.is_null() || ibc.is_null() || out.is_null() || !now_ms.is_finite() {
        return -1;
    }
    let plan = std::slice::from_raw_parts(plan, plan_len);
    let ibc = std::slice::from_raw_parts(ibc, ibc_len);
    let Some(text) = run(plan, ibc, now_ms) else {
        return -1;
    };
    if text.len() > capacity {
        return -1;
    }
    out.copy_from_nonoverlapping(text.as_ptr(), text.len());
    text.len() as isize
}

#[cfg(exact_app_library)]
pub(crate) fn refresh_library(
    plan: &[u8],
    libraries: &exact_library_session::AppLibraries,
    now_ms: f64,
    #[cfg(exact_app_http)] http: Option<crate::library_http::Hooks>,
) -> Option<String> {
    use exact_engine_api::Reply;
    use exact_library_session::{abi, Libraries, NoNetwork};
    use std::sync::{Arc, Condvar, Mutex};

    if !now_ms.is_finite() {
        return None;
    }
    let plan = refresh_plan(plan)?;
    let name = plan
        .str(plan.source(plan.snapshot_refresh?).name)
        .to_owned();
    let ready = Arc::new((Mutex::new(false), Condvar::new()));
    let wake = ready.clone();
    let mut libs = Libraries::<()>::new(move || {
        let (lock, cv) = &*wake;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cv.notify_one();
    });
    // SAFETY: `libraries` is the static entry table linked into this extension.
    #[cfg(exact_app_http)]
    let installed = match http {
        Some(hooks) => unsafe {
            libs.install(libraries, &abi::Platform::NONE, |grants| {
                exact_library_session::network::Network::new(
                    grants,
                    Arc::new(move || hooks.open_client()),
                )
            })
        },
        None => unsafe { libs.install(libraries, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) },
    };
    #[cfg(not(exact_app_http))]
    let installed =
        unsafe { libs.install(libraries, &abi::Platform::NONE, |_| Ok((NoNetwork, ()))) };
    installed.ok()?;
    libs.set_plan(&plan);
    let args = exact_plan::Value::list(vec![exact_plan::Value::Number(now_ms)]).to_bytes();
    if !libs.ask(0, (), &name, args) {
        return None;
    }
    let reply = loop {
        if let Some((_, reply)) = libs.answers().pop() {
            break reply;
        }
        let (lock, cv) = &*ready;
        let mut done = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*done {
            done = cv.wait(done).unwrap_or_else(|e| e.into_inner());
        }
        *done = false;
    };
    drop(libs);
    let Reply::Called(Ok(bytes)) = reply else {
        return None;
    };
    let value = exact_plan::Value::from_bytes(&bytes).ok()?;
    let ty = plan.source(plan.snapshot_refresh?).ty;
    if !value.conforms(&plan, ty) {
        return None;
    }
    let props = plan.slot(exact_plan_observe::snapshot_slot(&plan).ok()?).ty;
    exact_plan_observe::save_entries_unbounded(&plan, props, &value)
}

/// Callback that receives a formatted widget timeline of any length before Rust frees it.
#[cfg(exact_app_library)]
pub type TimelineWrite = unsafe extern "C" fn(*mut c_void, *const u8, usize);

/// Run the snapshot's refresh through the app's linked compiled library (LLP 1279 step 4).
///
/// # Safety
/// `plan` is readable for `plan_len`, `libraries` is the extension's linked `exact_app_libraries()`
/// table, and `write` borrows the output bytes only for the duration of the call.
#[cfg(exact_app_library)]
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_library_refresh(
    plan: *const u8,
    plan_len: usize,
    libraries: *const exact_library_session::AppLibraries,
    now_ms: f64,
    write_ctx: *mut c_void,
    write: Option<TimelineWrite>,
) -> bool {
    let (Some(libraries), Some(write)) = (libraries.as_ref(), write) else {
        return false;
    };
    if plan.is_null() {
        return false;
    }
    let plan = std::slice::from_raw_parts(plan, plan_len);
    let Some(text) = refresh_library(
        plan,
        libraries,
        now_ms,
        #[cfg(exact_app_http)]
        None,
    ) else {
        return false;
    };
    write(write_ctx, text.as_ptr(), text.len());
    true
}

/// Run the snapshot's refresh through the app's linked compiled library with pooled `URLSession`
/// HTTP requests (LLP 1279 step 4).
///
/// # Safety
/// As for [`exact_widget_library_refresh`], and the six HTTP callbacks follow the
/// `LibraryHttpPool` ownership contract for the lifetime of the process.
#[cfg(all(exact_app_library, exact_app_http))]
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_widget_library_refresh_http(
    plan: *const u8,
    plan_len: usize,
    libraries: *const exact_library_session::AppLibraries,
    now_ms: f64,
    open: unsafe extern "C" fn(
        *mut c_void,
        crate::library_http::OnHttpEvent,
        crate::library_http::Release,
    ) -> *mut c_void,
    start: unsafe extern "C" fn(
        *mut c_void,
        u64,
        *const u8,
        usize,
        u8,
        *const u8,
        usize,
        u64,
        i64,
        u8,
        *const u8,
        usize,
        u8,
        u64,
    ),
    read_next: unsafe extern "C" fn(*mut c_void, u64),
    push_body: unsafe extern "C" fn(*mut c_void, u64, *const u8, usize, bool),
    cancel: unsafe extern "C" fn(*mut c_void, u64),
    close: unsafe extern "C" fn(*mut c_void),
    write_ctx: *mut c_void,
    write: Option<TimelineWrite>,
) -> bool {
    let (Some(libraries), Some(write)) = (libraries.as_ref(), write) else {
        return false;
    };
    if plan.is_null() {
        return false;
    }
    let plan = std::slice::from_raw_parts(plan, plan_len);
    let hooks = crate::library_http::Hooks {
        http: crate::library_http::ExactLibraryHttpHooks {
            open,
            start,
            read_next,
            push_body,
            cancel,
            close,
        },
        transfers: None,
    };
    let Some(text) = refresh_library(plan, libraries, now_ms, Some(hooks)) else {
        return false;
    };
    write(write_ctx, text.as_ptr(), text.len());
    true
}

#[cfg(any(
    test,
    all(
        feature = "ibex-carrier",
        exact_app_http,
        exact_app_secrets,
        target_os = "macos"
    )
))]
#[path = "widget_auth.rs"]
mod auth;

#[cfg(test)]
#[path = "widget_tests.rs"]
mod tests;
