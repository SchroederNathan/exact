use exact_plan::Plan;
use serde_json::Value;
use std::path::Path;

/// Shared by Android check and APK staging. Only the standalone hybrid Activity
/// opens URLs, the share sheet and a file in another app. A selected plan can have zero additional grants.
pub fn android_open_url(
    plan: &Plan,
    app: &Path,
    origin: bool,
) -> Result<Option<Vec<String>>, (&'static str, String)> {
    if exact_core_plan::any_command(plan, |name, n| name == "openURL" && n == 2) {
        let reason = "Android cannot report whether openURL(url, id) opened. Call openURL(url).";
        return Err(("command.openURL.reply", reason.into()));
    }
    let opens = exact_core_plan::open_url_required(plan);
    let key = match () {
        () if opens => "command.openURL",
        () if exact_core_plan::share_required(plan) => "command.share",
        () if exact_core_plan::show_file_required(plan) => "command.showFile",
        () => return Ok(None),
    };
    let refuse = |reason: &str| (key, reason.to_owned());
    let manifest = super::native::app_manifest(&app.join("app.json")).map_err(|e| (key, e))?;
    let worlds = manifest["worlds"]
        .as_object()
        .is_some_and(|w| !w.is_empty());
    if origin || worlds {
        let reason = "openURL, share and showFile require the standalone Android hybrid host.";
        return Err(refuse(reason));
    }
    let schemes = manifest.pointer("/open_url/schemes").filter(|_| opens);
    let Some(schemes) = schemes else {
        return Ok(Some(Vec::new()));
    };
    let grant = |value: &Value| {
        let scheme = value.as_str()?;
        let mut bytes = scheme.bytes();
        let valid = bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
            && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        valid.then(|| scheme.to_ascii_lowercase())
    };
    let invalid = || refuse("Declare open_url.schemes as an array of URL schemes in app.json.");
    let schemes = schemes.as_array().ok_or_else(invalid)?;
    let grants = schemes.iter().map(grant).collect::<Option<Vec<_>>>();
    Ok(Some(grants.ok_or_else(invalid)?))
}
