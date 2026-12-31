//! The files that an Android app lends to another app: those that `showFile` opens (LLP 1069.012)
//! and those that `share` sends (LLP 1069.003).
use crate::hybrid_verify::app_config;
use exact_plan::Plan;
use std::path::Path;

/// The key that `exact check` points at in the source.
pub const SHOW_FILE: &str = "command.showFile";

/// The folders whose files the app can show or share. Shared by the check and the APK. `None` for
/// an app that does neither.
pub fn show_file(plan: &Plan, app: &Path) -> Result<Option<Vec<String>>, String> {
    if exact_core_plan::show_file_required(plan) {
        return contract::file_commands::show_file(plan, &app_config(app)?).map(Some);
    }
    if !shares_files(plan) {
        return Ok(None);
    }
    // Without a grant `canShareFiles` is false, so a guarded share needs none.
    let folders = contract::file_commands::folders(&app_config(app)?, "fs.read")?;
    Ok(Some(contract::file_commands::staged(&folders)))
}

/// Whether the app can reach a share of its own files, given a grant to read them.
pub(crate) fn shares_files(plan: &Plan) -> bool {
    exact_core_plan::share_required(plan)
        && exact_plan_analysis::arguments::plan_shares_app_files(plan, "android")
}

/// Whether the app links the host code and the provider that lend a file.
pub(crate) fn lends_files(plan: &Plan) -> bool {
    exact_core_plan::show_file_required(plan) || shares_files(plan)
}
