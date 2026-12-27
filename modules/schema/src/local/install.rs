//! Sources copied into the app by the module installer.
pub fn files(name: &str) -> Result<Vec<(String, String)>, String> {
    macro_rules! apple {
        ($name:literal) => {
            vec![
                (
                    "module.contract".into(),
                    include_str!(concat!("install/", $name, "/module.contract")).into(),
                ),
                (
                    "apple/Provider.swift".into(),
                    include_str!(concat!("install/", $name, "/Provider.swift")).into(),
                ),
            ]
        };
    }
    macro_rules! windows {
        ($name:literal) => {
            vec![
                (
                    "module.contract".into(),
                    include_str!(concat!("install/", $name, "/module.contract")).into(),
                ),
                (
                    "windows/lib.rs".into(),
                    include_str!(concat!("install/", $name, "/lib.rs")).into(),
                ),
            ]
        };
    }
    Ok(match name {
        "audio" => vec![
            ("module.contract".into(), include_str!("install/audio/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/audio/Provider.swift").into()),
            ("android/Audio.kt".into(), include_str!("install/audio/Audio.kt").into()),
            ("web/index.mjs".into(), include_str!("install/audio/index.mjs").into()),
        ],
        "midi" => vec![
            ("module.contract".into(), include_str!("install/midi/module.contract").into()),
            ("ios/Provider.swift".into(), include_str!("install/midi/Provider.swift").into()),
            ("android/Midi.kt".into(), include_str!("install/midi/Midi.kt").into()),
            ("web/index.mjs".into(), include_str!("install/midi/index.mjs").into()),
        ],
        "microphone" => vec![
            ("module.contract".into(), include_str!("install/microphone/module.contract").into()),
            (
                "android/AndroidManifest.xml".into(),
                include_str!("install/microphone/AndroidManifest.xml").into(),
            ),
            ("android/Microphone.kt".into(), include_str!("install/microphone/Microphone.kt").into()),
            ("web/index.mjs".into(), include_str!("install/microphone/index.mjs").into()),
        ],
        "storage" => {
            let mut files = apple!("storage");
            files.push((
                "apple/Files.swift".into(),
                include_str!("install/storage/Files.swift").into(),
            ));
            files.push((
                "android/Storage.kt".into(),
                include_str!("install/storage/Storage.kt").into(),
            ));
            files
        }
        "contacts" => apple!("contacts"),
        "desktop-window" => vec![
            (
                "module.contract".into(),
                include_str!("install/desktop-window/module.contract").into(),
            ),
            (
                "macos/Provider.swift".into(),
                include_str!("install/desktop-window/Provider.swift").into(),
            ),
            (
                "windows/lib.rs".into(),
                include_str!("install/desktop-window/lib.rs").into(),
            ),
        ],
        "documents" => vec![
            (
                "module.contract".into(),
                include_str!("install/documents/module.contract").into(),
            ),
            (
                "android/Documents.kt".into(),
                include_str!("install/documents/Documents.kt").into(),
            ),
        ],
        "global-shortcuts" => windows!("global-shortcuts"),
        "maps" => vec![
            (
                "module.contract".into(),
                include_str!("install/maps/module.contract").into(),
            ),
            (
                "package.json".into(),
                include_str!("install/maps/package.json").into(),
            ),
            (
                "web/index.mjs".into(),
                include_str!("install/maps/index.mjs").into(),
            ),
        ],
        "process" => vec![
            (
                "module.contract".into(),
                include_str!("install/process/module.contract").into(),
            ),
            (
                "rust/lib.rs".into(),
                include_str!("install/process/lib.rs").into(),
            ),
        ],
        "reading-text" => vec![
            (
                "module.contract".into(),
                include_str!("install/reading-text/module.contract").into(),
            ),
            (
                "web/index.mjs".into(),
                include_str!("install/reading-text/index.mjs").into(),
            ),
        ],
        "reminders" => apple!("reminders"),
        "scanner" => apple!("scanner"),
        "screen-capture" => windows!("screen-capture"),
        "speech" => apple!("speech"),
        "speech-synthesis" => {
            let mut files = apple!("speech-synthesis");
            files.extend([
                (
                    "android/Speech.kt".into(),
                    include_str!("install/speech-synthesis/Speech.kt").into(),
                ),
                (
                    "android/AndroidManifest.xml".into(),
                    include_str!("install/speech-synthesis/AndroidManifest.xml").into(),
                ),
                (
                    "web/index.mjs".into(),
                    include_str!("install/speech-synthesis/index.mjs").into(),
                ),
            ]);
            files
        }
        "camera" => {
            let mut files = apple!("camera");
            files.push((
                "web/index.mjs".into(),
                include_str!("install/camera/index.mjs").into(),
            ));
            files
        }
        "window-capture" => vec![
            ("module.contract".into(), include_str!("install/window-capture/module.contract").into()),
            ("macos/Provider.swift".into(), include_str!("install/window-capture/Provider.swift").into()),
            ("macos/Frame.swift".into(), include_str!("install/window-capture/Frame.swift").into()),
            ("rust/Cargo.toml".into(), include_str!("install/window-capture/Cargo.toml.in").into()),
            ("rust/Cargo.lock".into(), include_str!("install/window-capture/Cargo.lock").into()),
            ("rust/lib.rs".into(), include_str!("install/window-capture/lib.rs").into()),
            ("rust/session.rs".into(), include_str!("install/window-capture/session.rs").into()),
            ("rust/picker.rs".into(), include_str!("install/window-capture/picker.rs").into()),
            ("rust/frame.rs".into(), include_str!("install/window-capture/frame.rs").into()),
            ("rust/queue.rs".into(), include_str!("install/window-capture/queue.rs").into()),
            ("rust/source.rs".into(), include_str!("install/window-capture/source.rs").into()),
        ],
        _ => {
            return Err(
                "Choose audio, camera, contacts, desktop-window, documents, global-shortcuts, maps, microphone, midi, process, reading-text, reminders, scanner, screen-capture, speech, speech-synthesis, storage or window-capture."
                    .into(),
            )
        }
    })
}

/// A new package has one working call on each target.
pub fn starter(name: &str) -> Vec<(String, String)> {
    let class = crate::codegen::pascal_slug(name);
    let swift = format!(
        r#"import ExactAppModules
import struct ExactModules.CallContext

final class {class}Module: ExactModule {{
    func read(context: CallContext, args: Local{class}_ReadArgs) async throws -> String {{
        "ready"
    }}
}}
"#
    );
    let kotlin = format!(
        r#"package {}

import exact.android.ExactModule
import exact.android.ExactModuleContext

fun exactModule(context: ExactModuleContext): ExactModule = object : ExactModule(context) {{}}

suspend fun read(context: ExactModuleContext): String = "ready"
"#,
        super::kotlin_package(name)
    );
    vec![
        (
            "module.contract".to_string(),
            "module:\n  async read() -> string\n".into(),
        ),
        (
            "web/index.mjs".to_string(),
            "export async function read() { return \"ready\" }\n".into(),
        ),
        (format!("ios/{class}.swift"), swift.clone()),
        (format!("macos/{class}.swift"), swift),
        (format!("android/{class}.kt"), kotlin),
    ]
}
