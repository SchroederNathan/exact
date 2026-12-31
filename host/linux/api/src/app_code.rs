//! Compiled app code (`app.rs`, `app.c`) packaged beside a Linux GTK presenter (LLP 1279).
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

/// The shared library beside the Linux app executable that exports `exact_app_libraries`.
pub const FILE: &str = "libexact_app_code.so";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppCode {
    /// Lowercase hex SHA-256 of [`FILE`], sealed at build time.
    pub sha256: String,
    /// Whether `app.json` grants `net.fetch` so the presenter links an HTTP sender.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub http: bool,
    /// Plan sources owned by the compiled library. Remaining plan sources belong to `app.ts`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

fn digest(file: &Path) -> Result<String, String> {
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl AppCode {
    pub fn new(http: bool, sources: Vec<String>) -> Self {
        Self {
            sha256: String::new(),
            http,
            sources,
        }
    }

    /// Ties the package to the compiled shared library placed beside it.
    pub fn seal(&mut self, file: &Path) -> Result<(), String> {
        self.sha256 = digest(file)?;
        Ok(())
    }

    /// Parses the sealed hex digest into 32 raw bytes.
    pub fn digest_bytes(&self) -> Result<[u8; 32], String> {
        if self.sha256.len() != 64 {
            return Err("Invalid compiled app-code digest in package".into());
        }
        let mut out = [0u8; 32];
        for (i, chunk) in self.sha256.as_bytes().chunks_exact(2).enumerate() {
            let text = std::str::from_utf8(chunk)
                .map_err(|_| "Invalid compiled app-code digest in package")?;
            out[i] = u8::from_str_radix(text, 16)
                .map_err(|_| "Invalid compiled app-code digest in package")?;
        }
        Ok(out)
    }

    /// Refuses a shared library from another build.
    pub fn check(&self, file: &Path) -> Result<(), String> {
        if digest(file)? != self.sha256 {
            return Err(format!(
                "{} is of another build of this app",
                file.display()
            ));
        }
        Ok(())
    }
}

/// Describes a standalone Linux app whose application sources are answered by compiled app code.
pub fn describe(root: &Path, plan: &Plan, dev: bool, code: AppCode) -> Result<App, Refusals> {
    describe_with_app_code(root, plan, dev, None, Some(code))
}

/// Describes a Linux app whose sources are split between compiled app code and `app.ts` (including
/// direct functions via `exact:app` and `exact:table`).
#[cfg(feature = "script")]
pub fn describe_script(
    root: &Path,
    plan: &Plan,
    dev: bool,
    code: AppCode,
    module: Vec<u8>,
) -> Result<App, Refusals> {
    let app = describe_with_app_code(root, plan, dev, Some(Payload::Script(module)), Some(code))?;
    if let (Some(Payload::Script(module)), Some(code)) = (&app.payload, &app.app_code) {
        verify_script(plan, module, &code.sources)?;
    }
    Ok(app)
}

/// Describes a Linux document-store app (`host.linux.store`) whose remaining sources are answered
/// by compiled app code, optionally split with `app.ts`.
#[cfg(feature = "documents")]
pub fn describe_documents(
    root: &Path,
    plan: &Plan,
    dev: bool,
    code: AppCode,
    binding: documents::Binding,
    module: Vec<u8>,
) -> Result<App, Refusals> {
    let app = describe_with_app_code(
        root,
        plan,
        dev,
        Some(Payload::Documents(Box::new(binding), module)),
        Some(code),
    )?;
    #[cfg(feature = "script")]
    if let (Some(Payload::Documents(binding, module)), Some(code)) = (&app.payload, &app.app_code) {
        if !module.is_empty() {
            let mut native = binding.sources.clone();
            native.extend(code.sources.iter().cloned());
            verify_script(plan, module, &native)?;
        }
    }
    Ok(app)
}

#[cfg(feature = "script")]
pub(super) fn verify_script(plan: &Plan, module: &[u8], native: &[String]) -> Result<(), String> {
    #[cfg(feature = "script-app-code")]
    {
        exact_js_ibex::IbexAppCarrier::verify_sending_with_direct(plan, module, native, false)
    }
    #[cfg(not(feature = "script-app-code"))]
    {
        exact_js_ibex::IbexAppCarrier::verify_sending(plan, module, native)
    }
}

pub(super) fn validate(app: &App, p: &Plan) -> Result<(), String> {
    let Some(code) = &app.app_code else {
        return Ok(());
    };
    #[cfg(feature = "account")]
    if matches!(&app.payload, Some(Payload::Account(_))) {
        return Ok(());
    }
    let is_device = matches!(&app.payload, Some(Payload::Device(_)));
    #[cfg(feature = "script")]
    let is_device = is_device || matches!(&app.payload, Some(Payload::DeviceScript(_, _)));
    if app.world.is_some()
        || app.regions.is_some()
        || app.binding.is_some()
        || app.images.remote()
        || (!is_device && !streams::only(app, p))
        || !exact_core_plan::has_app_sources(p)
        || p.sources.iter().any(|s| {
            let name = p.str(s.name);
            exact_plan::host_owned_source(name)
                && !matches!(name, "exactPage" | "exactGeometry" | exact_plan::FRAMES)
                && !(is_device && matches!(name, "exactTime" | "exactViewport"))
                && !(name == "exactSurface" && app.surfaces.is_some())
                && !p.split_source(s.name)
        })
    {
        return Err(
            "Linux compiled app code requires a window with supported application calls".into(),
        );
    }
    #[cfg(feature = "documents")]
    if let Some(Payload::Documents(binding, module)) = &app.payload {
        binding.validate(p)?;
        if let Some(overlap) = code
            .sources
            .iter()
            .find(|name| binding.sources.iter().any(|s| s == *name))
        {
            return Err(format!(
                "Compiled app code and host.linux.store both answer `{overlap}`"
            ));
        }
        if !module.is_empty() {
            #[cfg(feature = "script")]
            {
                let mut native = binding.sources.clone();
                native.extend(code.sources.iter().cloned());
                return verify_script(p, module, &native);
            }
            #[cfg(not(feature = "script"))]
            return Err("Linux document app code with app.ts requires the script feature".into());
        }
        if let Some(missing) = exact_core_plan::app_source_names(p).find(|name| {
            !binding.sources.iter().any(|s| s == name) && !code.sources.iter().any(|s| s == name)
        }) {
            return Err(format!(
                "Linux compiled app code package does not list declared source `{missing}`"
            ));
        }
        return Ok(());
    }
    #[cfg(feature = "script")]
    if let Some(Payload::Script(module) | Payload::DeviceScript(_, module)) = &app.payload {
        return verify_script(p, module, &code.sources);
    }
    if let Some(missing) =
        exact_core_plan::app_source_names(p).find(|name| !code.sources.iter().any(|s| s == name))
    {
        return Err(format!(
            "Linux compiled app code package does not list declared source `{missing}`"
        ));
    }
    Ok(())
}

/// Decodes a standalone compiled-app-code package for `Provider::AppCode` or `Provider::AppCodeHttp`.
pub fn decode_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
) -> Result<(App, Plan), String> {
    let (header, plan) = unpack_plan(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol()) || header.app.app_code.is_none() {
        return Err("Wrong Linux presenter for compiled app code".into());
    }
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}

#[cfg(feature = "documents")]
fn split_payload(payload: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (length, body) = payload
        .split_first_chunk::<8>()
        .ok_or("Missing app call plan")?;
    let length =
        usize::try_from(u64::from_le_bytes(*length)).map_err(|_| "Invalid app call length")?;
    body.split_at_checked(length)
        .ok_or_else(|| "Truncated app call plan".into())
}

/// Decodes a Linux document-store package with compiled app code (and optional `app.ts`).
#[cfg(feature = "documents")]
pub fn decode_documents_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
    http: bool,
) -> Result<(App, Plan), String> {
    let (mut header, payload) = unpack(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol())
        || MOTION != matches!(presenter, Provider::MotionWindow(_))
        || header.app.app_code.is_none()
    {
        return Err("Wrong Linux document presenter for compiled app code".into());
    }
    let end = payload
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Missing document binding")?;
    let binding: Box<documents::Binding> = serde_json::from_slice(&payload[..end])
        .map_err(|e| format!("Invalid document binding: {e}"))?;
    let (plan_bytes, module) = split_payload(&payload[end + 1..])?;
    let plan = Plan::decode(plan_bytes).map_err(|e| format!("{e:?}"))?;
    if !http && header.app.app_code.as_ref().is_some_and(|c| c.http) {
        return Err("Wrong Linux document presenter for outbound HTTP".into());
    }
    header.app.payload = Some(Payload::Documents(binding, module.to_owned()));
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}

/// Decodes a combined compiled-app-code + `app.ts` package for `Provider::ScriptAppCode` or
/// `Provider::ScriptAppCodeHttp`.
#[cfg(feature = "script")]
pub fn decode_script_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
    http: bool,
) -> Result<(App, Plan), String> {
    let (mut header, payload) = unpack(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol()) || header.app.app_code.is_none() {
        return Err("Wrong Linux presenter for compiled app code and app.ts".into());
    }
    let (plan_bytes, module) = script::split_module(payload)?;
    let plan = Plan::decode(plan_bytes).map_err(|e| format!("{e:?}"))?;
    if !http && (header.app.app_code.as_ref().is_some_and(|c| c.http) || script::sends(module)) {
        return Err("Wrong Linux presenter for outbound HTTP".into());
    }
    header.app.payload = Some(Payload::Script(module.to_owned()));
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}
