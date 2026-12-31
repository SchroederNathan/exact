//! The app.ts whose `dataActor` keeps a client for its window (LLP 1192 D1).
use super::*;
use exact_js_ts_build::{unapplied_policy, Reservations};
use exact_module_schema::local;

/// Refuses `dataActor` beside `what`, whose window has no place for the kept client.
pub(super) fn refusal(what: &str) -> String {
    format!("A Linux app cannot use {what} with `dataActor` yet. Remove one of the two. `dataActor` is in app.json.")
}

/// The sources that share the client, after the refusal of an app whose window cannot keep it.
pub(super) fn sources(root: &Path, plan: &exact_plan::Plan) -> Result<Vec<String>, String> {
    let sources = contract::Manifest::read(root)?.data_actor();
    if sources.is_empty() {
        return Ok(sources);
    }
    // This presenter runs no operation or view of a package.
    let operations = plan.modules.iter().map(|m| plan.str(m.package));
    let views = plan.views.iter().map(|v| plan.str(v.package));
    let package = operations
        .chain(views.filter(|package| package.starts_with("local/")))
        .next();
    let package = package.map(|name| format!("`{}`", local::provider_interface(name)));
    let beside = if drawing::setting(root)?.is_some() {
        "`host.linux.drawing`"
    } else if api::providers::reminders(plan) {
        "`scheduleLocal`, `cancelLocal` or `setAppBadge`"
    } else if api::services::sends(plan) {
        "live activities"
    } else if let Some(package) = &package {
        package
    } else if exact_core_plan::clipboard_writer_required(plan) {
        "the clipboard module"
    } else if exact_static_web::rust_snapshot::package(root)
        .map_err(|e| e.detail)?
        .is_some()
    {
        "`rust.module`"
    } else if api::documents::read(root, plan)?.is_some() {
        "a document store"
    } else if exact_core_plan::native_tables::plan_uses_transfers(plan) {
        "drag and drop"
    } else if !root.join("app.ts").is_file() {
        return Err("`dataActor` in app.json shares the state of app.ts. Add app.ts, or remove `dataActor`.".into());
    } else {
        return Ok(sources);
    };
    Err(refusal(beside))
}

pub(super) fn compile(
    map: &contract::SourceMap,
    plan: &exact_plan::Plan,
    actor: &[String],
    release: bool,
) -> Result<Vec<u8>, String> {
    let reserved = Reservations {
        auth: None,
        headers: exact_core_plan::secret_header_names(plan),
    };
    // These name the sources that may answer with an iterator.
    let declarations = map
        .publication_declarations_excluding(plan, true, false, &[])?
        .ok_or("missing TypeScript declarations for app.ts")?;
    let env = PublicEnv::for_app(map.app_settings()?, map.api_bases().keys().cloned());
    let bytes = calls::compile_app_with_direct(
        map.compiled_app_root(),
        &declarations.text,
        &exact_core_plan::app_sources(plan),
        release,
        &env,
        actor,
        &reserved,
        None,
    )?;
    let kept = api::script::secret_grants(&bytes).map_err(|e| format!("app.ts: {e:?}"))?;
    match unapplied_policy("linux", &kept) {
        Some(why) => Err(format!("app.ts: {why}")),
        None => Ok(bytes),
    }
}
