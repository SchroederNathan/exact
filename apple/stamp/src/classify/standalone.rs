//! The options of an iOS build that is linked whole from an Exact checkout.

use crate::SdkTarget;

pub const STANDALONE_BUILD: &str = "For a standalone build use `exact build ios --sdk simulator` or `exact build ios --sdk device --unsigned`. To sign a development build locally on macOS, use `exact build ios --sdk device --sign-identity ID --provisioning-profile FILE` with one profile per bundle.";

pub fn standalone_sdk(sdk: Option<&str>, device_build: bool) -> Result<SdkTarget, String> {
    let sdk = SdkTarget::parse(sdk.unwrap_or("simulator")).map_err(|e| e.message)?;
    if (sdk == SdkTarget::Device) != device_build {
        return Err(STANDALONE_BUILD.into());
    }
    Ok(sdk)
}

/// The standalone linker uses the manifest's identity.
pub fn standalone_plan(
    request: &exact_op::Request,
) -> Result<(SdkTarget, exact_op::Outcome), String> {
    let profile = request.string("profile").unwrap_or("direct");
    let release = request.flag("release");
    let planning = request.flag("plan");
    let device_build = request.flag("unsigned") || request.string("sign-identity").is_some();
    let sdk = match profile {
        "direct" => standalone_sdk(request.string("sdk"), device_build)?,
        "app-drop" | "app-store" => {
            if profile == "app-store" && !release {
                return Err("Use `--release` with `--profile app-store`.".into());
            }
            let sdk = SdkTarget::parse(request.string("sdk").unwrap_or("device"))
                .map_err(|e| e.message)?;
            if sdk != SdkTarget::Device {
                return Err(format!("An iOS {profile} build requires `--sdk device`."));
            }
            if !planning && !device_build {
                return Err(if profile == "app-drop" {
                    format!(
                        "Use `--unsigned` or `--sign-identity` with `--provisioning-profile` for `--profile app-drop`. {STANDALONE_BUILD}"
                    )
                } else {
                    "Use `--unsigned` or `--sign-identity` with `--provisioning-profile` for a source `--profile app-store` archive, or pass `--store-input` and `--expect`.".into()
                });
            }
            sdk
        }
        other => {
            return Err(format!(
                "Unsupported iOS standalone profile `{other}`. Use `direct`, `app-drop`, or `app-store`."
            ));
        }
    };
    if [
        "bundle-id",
        "version",
        "build-number",
        "store-input",
        "expect",
        "notary-profile",
    ]
    .iter()
    .any(|key| request.arg(key).is_some())
        || request.flag("dmg")
    {
        return Err(format!(
            "Standalone builds use the app.json identity. {STANDALONE_BUILD}"
        ));
    }
    let flavor = if release { "release" } else { "development" };
    let mut result = serde_json::json!({
        "target":"ios","release":release,"profile":profile,"flavor":flavor,"sdk":sdk.as_str(),
        "build_mode":"local-xcode","stampable":false,"distributable":false,
        "permits_native_code_ota":false,"privacy_manifest":null,"symbol_archive":null
    });
    if profile != "direct" {
        result["format"] = serde_json::json!("ipa");
    }
    if planning {
        result["state"] = serde_json::json!("prepared");
    }
    let text = match profile {
        "app-store" => {
            "Link a standalone device release archive (.xcarchive) with symbols locally with Xcode."
                .into()
        }
        "app-drop" => {
            format!("Link a standalone device {flavor} IPA with symbols locally with Xcode.")
        }
        _ => format!(
            "Link a standalone {} {flavor} bundle locally with Xcode.",
            sdk.as_str()
        ),
    };
    Ok((sdk, exact_op::Outcome::new(result, text)))
}
