use super::{parse_nm_symbol_line, HashSet, Result};
use exact_core_plan::{
    lists, needs_date_picker, needs_time_picker, open_url_required, orientationlock_required,
    share_required, wakelock_required,
};
use exact_plan::Plan;

pub(super) fn product(
    plan: &Plan,
    host_dev: bool,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    use exact_core_plan::{
        node_bindings,
        vocab::{NodeType, PropId},
        BindingKey,
    };
    let required = host_dev || crate::needs_gestures(plan);
    let mut exports = symbols.lines().filter_map(parse_nm_symbol_line);
    // Both variants declare native methods. Only the full controller reads eight sample values.
    let fix = if required { "add" } else { "remove" };
    if dex.contains("exact.android.GestureController$StyleSlot") != required {
        return Err(format!("{fix} the DEX gesture controller for this plan"));
    }
    for name in [
        "Java_exact_android_Native_gestureCreate",
        "Java_exact_android_Native_gestureSetBoxStyle",
    ] {
        if exports.clone().any(super::exports(name)) != required {
            return Err(format!("{fix} JNI export {name}"));
        }
    }
    if !exports.any(|s| s == ('R', "EXACT_MARKDOWN"))
        && plan.nodes.iter().any(|node| {
            node.node_type == NodeType::Text as u8
                && node_bindings(plan, &node)
                    .any(|b| b.is_prop(PropId::Markup) && b.direct_text(plan) != Some("none"))
        })
    {
        return Err("Rebuild the Android library with Markdown for this plan.".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn verify(plan: &Plan, calls: bool, dex: &HashSet<String>, symbols: &str) -> Result<()> {
    bridges(plan, calls, false, dex, symbols)
}

pub(super) fn bridges(
    plan: &Plan,
    calls: bool,
    all_features: bool,
    dex: &HashSet<String>,
    symbols: &str,
) -> Result<()> {
    let placement = lists::places(plan);
    let settings = plan.root_settings_required();
    let delivery = dex.contains(super::delivery::APPLICATION);
    let wall_clock = exact_origin_state::time::reads_wall_clock(plan)
        || exact_core_plan::host_facts::reads_bundle_version(plan);
    let sounds = exact_core_plan::sounds_required(plan);
    let page = exact_core_plan::host_facts::reads_window_visibility(plan);
    let players = exact_core_plan::native_tables::uses_player_events(plan);
    let scheme = exact_core_link::plan_uses_set_scheme(plan);
    let motion = exact_core_link::plan_uses_reduced_motion(plan);
    // These bridges use the JNI short name. No identifier needs escaping.
    let classes: &[(&str, bool, &[&str])] = &[
        (
            "ProgressKt",
            exact_core_link::plan_uses_android_progress(plan),
            &[],
        ),
        ("ProgressStubKt", false, &[]),
        ("TogglesKt", exact_core_plan::needs_toggle(plan), &[]),
        ("TogglesStubKt", false, &[]),
        ("SliderKt", exact_core_plan::needs_slider(plan), &[]),
        ("SliderStubKt", false, &[]),
        ("SpinbuttonKt", exact_core_plan::own_spinbutton(plan), &[]),
        ("SpinbuttonStubKt", false, &[]),
        ("ButtonValueKt", exact_core_plan::button_value(plan), &[]),
        ("ButtonValueStubKt", false, &[]),
        ("ExactPickerHost", needs_date_picker(plan), &[]),
        ("ExactPickerHostStubKt", false, &[]),
        ("TimePickerKt", needs_time_picker(plan), &[]),
        ("TimePickerStubKt", false, &[]),
        ("SelectHost", exact_core_link::plan_uses_select(plan), &[]),
        ("SelectMenuStubKt", false, &[]),
        (
            "KeyframesNative",
            exact_core_link::plan_uses_entry_keyframes(plan),
            &["play"],
        ),
        ("KeyframesStubKt", false, &[]),
        (
            "ExitNative",
            exact_core_link::plan_uses_exits(plan),
            &["play", "sample", "end"],
        ),
        ("ExitMotionStubKt", false, &[]),
        ("PlacementNative", placement, &["scale", "answer", "scroll"]),
        ("SettingsNative", settings, &["createApp"]),
        ("ExactDelivery", delivery, &["bindRelease"]),
        ("LocalCalls", calls, &["take", "complete", "sample"]),
        ("app.GeneratedLocalCalls", calls, &[]),
        (
            "orientation.OrientationNative",
            orientationlock_required(plan),
            &["observe"],
        ),
        ("power.WakeNative", wakelock_required(plan), &["takeDelta"]),
        ("PageNative", page, &["set"]),
        ("ExactPageStubKt", false, &[]),
        ("PlayerNative", players, &["report"]),
        ("PlayerReportsStubKt", false, &[]),
        ("MediaSeekStubKt", false, &[]),
        ("MotionTransactionStubKt", false, &[]),
        ("PlaybackLevelStubKt", false, &[]),
        ("VideoAlphaStubKt", false, &[]),
        ("SchemeNative", scheme, &["take"]),
        ("AppSchemeStubKt", false, &[]),
        ("MotionNative", motion, &["set"]),
        ("MotionPreferenceStubKt", false, &[]),
        ("WallClockNative", wall_clock, &["create", "refresh"]),
        (
            "HapticNative",
            exact_core_plan::haptic_commands_required(plan),
            &["take"],
        ),
        ("HapticsStubKt", false, &[]),
        ("SoundNative", sounds, &["take", "files"]),
        ("SoundOutput", sounds, &[]),
        ("SoundsStubKt", false, &[]),
        (
            "OpenUrlNative",
            open_url_required(plan) || share_required(plan),
            &["take"],
        ),
        // The sheet reads from OpenUrlNative too, so its own class tells the two readers apart.
        ("ShareKt", share_required(plan), &[]),
        ("ShareStubKt", false, &[]),
    ];
    let exports: HashSet<_> = symbols
        .lines()
        .filter_map(parse_nm_symbol_line)
        .filter_map(|(ty, name)| matches!(ty, 'T' | 'W').then_some(name))
        .collect();
    for &(class, required, methods) in classes {
        let name = format!("exact.android.{class}");
        let fix = if required { "add" } else { "remove" };
        if dex.contains(&name) != required && (required || !all_features) {
            return Err(format!("{fix} DEX class {name}"));
        }
        for method in methods {
            let symbol = format!("Java_{}_{method}", name.replace('.', "_"));
            if exports.contains(symbol.as_str()) != required && (required || !all_features) {
                return Err(format!("{fix} JNI export {symbol}"));
            }
        }
    }
    let html = exact_module_schema::local::writes_clipboard_html(plan);
    let class = "exact.modules.exact_clipboard.ExactClipboardSanitizer";
    let fix = if html { "add" } else { "remove" };
    if dex.contains(class) != html {
        return Err(format!("{fix} DEX class {class}"));
    }
    if let Some(symbol) = exports.iter().find(|s| {
        s.starts_with("exact_clipboard_")
            || **s == "Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizePng"
    }) {
        return Err(format!("remove unused clipboard export {symbol}"));
    }
    for method in ["sanitizeHtml", "plainText"] {
        let symbol =
            format!("Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_{method}");
        if exports.contains(symbol.as_str()) != html {
            return Err(format!("{fix} JNI export {symbol}"));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod tests;
