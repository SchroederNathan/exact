use super::source_finding;
use base64::{engine::general_purpose::STANDARD, Engine};
use exact_op::{Outcome, Request};
use serde_json::json;

/// Select the presenters and generate their headers without building a second app.
pub fn swift(request: &Request) -> Outcome {
    let host = request.host.expect("swift requires an Apple host");
    let app = &request.cwd;
    let out = app.join(request.string("out").expect("swift requires --out"));
    let sdk = request.string("sdk").map(|path| app.join(path));
    if host == "macos" && sdk.is_some() {
        return source_finding(
            host,
            "Only UIKit takes an iOS SDK. Omit --sdk for macOS.".into(),
        );
    }
    if out.symlink_metadata().is_ok() {
        return source_finding(
            host,
            format!(
                "Choose a new --out directory. {} already exists.",
                out.display()
            ),
        );
    }
    let entry = app.join("app.contract");
    let compiled = match contract::compile_path_ported_for_target(&entry, host) {
        Ok(contract::PortCompiled::Ordinary(plan, map)) => (plan, map),
        Ok(contract::PortCompiled::Collection(_)) => {
            return source_finding(
                host,
                "An origin collection needs the standalone host.".into(),
            );
        }
        Err(errors) => return source_finding(host, contract::format_compile_errors(&errors)),
    };
    let selection = match host {
        "ios" => {
            let Some(sdk) = sdk.as_deref().map_or(Some(""), std::path::Path::to_str) else {
                return source_finding(host, "The SDK path must be UTF-8.".into());
            };
            exact_apple_tool::build::embedded_swift_for_sdk(app, compiled, &out, sdk)
                .map_err(|e| e.to_string())
        }
        "macos" => {
            let (mut plan, map) = compiled;
            exact_macos::admit::select_scroll_views(&mut plan, &map);
            exact_macos::build::embedded_swift_mapped(app, &plan, Some(&map), &out)
        }
        _ => unreachable!("the operation table admits only Apple hosts"),
    };
    match selection {
        Ok(swift) => {
            let resources: serde_json::Map<_, _> = swift
                .resources
                .into_iter()
                .map(|(path, bytes)| (path, json!(STANDARD.encode(bytes))))
                .collect();
            Outcome::new(
                json!({"sources": swift.sources, "defines": swift.defines, "rustflags": swift.rustflags, "resources": resources}),
                format!(
                    "Selected {} Swift files for {host}. See --json for paths and conditions.",
                    swift.sources.len()
                ),
            )
        }
        Err(message) => source_finding(host, message),
    }
}
