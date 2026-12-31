//! Link the screen readers selected by each Apple product (LLP 1172.008.001).

use super::core_product::Selected;
use std::fmt::Write;
use std::path::PathBuf;

/// A UIKit observer can follow a session without reading a wake record.
pub fn visibility_sources() -> [PathBuf; 2] {
    let dir = crate::root().join("apple/wakelock");
    [
        dir.join("WindowVisibility.swift"),
        dir.join("SceneVisibility.swift"),
    ]
}

pub(super) fn reject_unlinked_screen_readers(
    plan: &exact_plan::Plan,
    forwards_turns: bool,
) -> Result<(), String> {
    reject_if!(crate::selection::glass_availability(plan) =>
        "On iOS and macOS, `liquidGlassAvailable` requires a standalone app. Remove it from the `exactViewport()` type for this target.");
    reject_if!(!forwards_turns && crate::selection::screen_turn(plan) =>
        "For `orientationType` or `orientationAngle`, declare screen_orientation() and call scheduleViewportUpdate() on each embedded view when its window scene changes geometry.");
    Ok(())
}

impl Selected {
    pub(super) fn link_screen_requests(
        &self,
        prefix: &str,
        header: &mut String,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) -> Result<(), String> {
        if self.config.glass_availability {
            sources.push(crate::root().join("apple/glass/Availability.swift"));
        }
        if prefix == "exact_account_view_"
            && (self.config.screen_turn || self.config.glass_availability)
        {
            registry.push_str("@MainActor @_cdecl(\"exact_account_display\") func accountDisplay(_ id: UInt64) -> UInt32 {\n");
            if self.config.screen_turn {
                registry.push_str(
                    r#"  let scene = UIApplication.shared.connectedScenes.first {
    ($0.delegate as? AccountOriginStartup)?.pageID == id
  } as? UIWindowScene
  let bits = screenBits(
    scene?.effectiveGeometry.interfaceOrientation ?? .unknown,
    pad: UIDevice.current.userInterfaceIdiom == .pad)
"#,
                );
            } else {
                registry.push_str("  let bits: UInt32 = 0\n");
            }
            registry.push_str(if self.config.glass_availability {
                "  return withGlassAvailability(bits)\n}\n"
            } else {
                "  return bits\n}\n"
            });
        }
        if self.config.screen_turn || self.config.uikit.orientationlock {
            let dir = crate::root().join("apple/screen-turn");
            sources.push(dir.join("SceneGeometry.swift"));
            registry.push_str(match prefix {
                "exact_origin_view_" => "typealias GeometryScene = OriginStartup\nextension OriginStartup { func resampleOrientation() { if let mounted { resampleScreen(mounted) } } }\n",
                "exact_account_view_" => "typealias GeometryScene = AccountOriginStartup\nextension AccountOriginStartup { func resampleOrientation() { sessions.forEach(resampleScreen) } }\n",
                _ => "typealias GeometryScene = SceneDelegate\n",
            });
            registry.push_str("@MainActor func resampleScreen(_ view: SessionView) {\n");
            if self.config.screen_turn {
                sources.push(dir.join("ScreenOrientation.swift"));
                registry.push_str("  view.scheduleViewportUpdate()\n");
            }
            if self.config.uikit.orientationlock {
                registry.push_str("  syncOrientationLock(view)\n");
            }
            registry.push_str("}\n");
        }
        return_if!(!self.config.screen_requests() => Ok(()));
        reject_if!(prefix == "exact_worker_" =>
            "Screen requests need a main-thread UIKit session. Set apple.workerEngine to false in app.json.");
        if self.config.wakelock || self.config.uikit.brightness {
            sources.extend(visibility_sources());
        }
        if self.config.uikit.brightness {
            writeln!(header, "double {prefix}screen_brightness(void *);").unwrap();
            writeln!(registry, "let readBrightness = {prefix}screen_brightness").unwrap();
            sources.push(crate::root().join("apple/wakelock/Brightness.swift"));
        }
        if self.config.wakelock {
            register(prefix, header, registry);
            let dir = crate::root().join("apple/wakelock");
            sources.push(dir.join("WakeCombiner.swift"));
            sources.push(dir.join("Wakelock.swift"));
        }
        if self.config.uikit.orientationlock {
            writeln!(
                header,
                "typedef struct {{ uint8_t manifest, platform, natural, observed; }} ExactOrientationSample;\n\
                 typedef struct {{ uint64_t incarnation, revision; uint8_t mask; }} ExactOrientationRecord;\n\
                 bool {prefix}orientationlock(void *, ExactOrientationSample, ExactOrientationRecord *);"
            ).unwrap();
            writeln!(registry, "let observeOrientation = {prefix}orientationlock").unwrap();
            let dir = crate::root().join("apple/orientationlock");
            sources.push(dir.join("OrientationPolicy.swift"));
            sources.push(dir.join("OrientationLock.swift"));
        }
        let mut hook = |name: &str, wake: &str, brightness: &str, lock: &str| {
            writeln!(registry, "@MainActor func {name}(_ view: SessionView) {{").unwrap();
            if self.config.wakelock {
                writeln!(registry, "  {wake}(view)").unwrap();
            }
            if self.config.uikit.brightness {
                writeln!(registry, "  {brightness}(view)").unwrap();
            }
            if self.config.uikit.orientationlock {
                writeln!(registry, "  {lock}(view)").unwrap();
            }
            registry.push_str("}\n");
        };
        hook(
            "updateScreenWindow",
            "updateWakelockWindow",
            "syncBrightness",
            "syncOrientationLock",
        );
        hook(
            "syncScreenRequests",
            "syncWakelock",
            "syncBrightness",
            "syncOrientationLock",
        );
        hook(
            "closeScreenRequests",
            "closeWakelock",
            "closeBrightness",
            "closeOrientationLock",
        );
        Ok(())
    }
}

/// Both Apple hosts read the same committed record, including from an AppKit worker.
pub fn register(prefix: &str, header: &mut String, registry: &mut String) {
    header.push_str(
        "typedef struct { uint64_t incarnation; uint64_t revision; bool held; } ExactWakeRecord;\n",
    );
    writeln!(header, "bool {prefix}wakelock(void *, ExactWakeRecord *);").unwrap();
    writeln!(registry, "let readWakelock = {prefix}wakelock").unwrap();
}

#[cfg(test)]
#[path = "wakelock_tests.rs"]
mod tests;
