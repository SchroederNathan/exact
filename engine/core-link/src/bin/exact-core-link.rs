use exact_core_plan::vocab::{NodeType, PropId, StyleId};
use exact_core_plan::{native_tables, BindingKey};
use std::{env, fs, process};

/// The questions about a plan, sorted, one a line.
const QUERIES: &[&str] = &[
    "--has-accent-color",
    "--has-access-actions",
    "--has-access-sets",
    "--has-app-sources",
    "--has-atom-faces",
    "--has-atom-press",
    "--has-audio",
    "--has-backdrop-blur",
    "--has-background-playback=<app.json>",
    "--has-border-patterns",
    "--has-box-shadows",
    "--has-bundle-version",
    "--has-caret-color",
    "--has-catalogs",
    "--has-clipboard-writer=<app.json>",
    "--has-clock",
    "--has-color-scheme",
    "--has-colour-roles",
    "--has-composition",
    "--has-context-menus",
    "--has-date-picker",
    "--has-dialogs",
    "--has-disclosures",
    "--has-drag-timelines",
    "--has-exit-motion",
    "--has-field-commands",
    "--has-field-decorations",
    "--has-field-sizing",
    "--has-font-typography",
    "--has-fonts",
    "--has-frame-tabs",
    "--has-frames",
    "--has-gradients",
    "--has-haptic-commands",
    "--has-head",
    "--has-hit-slop",
    "--has-hover-look",
    "--has-hrefs",
    "--has-image-blur",
    "--has-image-events",
    "--has-image-sizes",
    "--has-images",
    "--has-inline-controls",
    "--has-invokers",
    "--has-key-routes",
    "--has-key-shortcuts",
    "--has-keyboard-dismissal",
    "--has-keyframes",
    "--has-layout-motion",
    "--has-link-role",
    "--has-list-placement",
    "--has-list-reveals",
    "--has-live-options",
    "--has-markdown",
    "--has-media-artwork",
    "--has-media-seek",
    "--has-motion-transaction",
    "--has-orientationlock",
    "--has-own-spinbutton",
    "--has-page",
    "--has-pan",
    "--has-paragraphs",
    "--has-player-events",
    "--has-popover-anchor",
    "--has-popovers",
    "--has-press-detail",
    "--has-press-feedback",
    "--has-progress",
    "--has-pull-refresh",
    "--has-reduced-motion",
    "--has-resize",
    "--has-root-settings",
    "--has-rounded-clips",
    "--has-route-sheets",
    "--has-route-zoom",
    "--has-routes",
    "--has-scene-overflow",
    "--has-scroll-clip",
    "--has-scroll-snap",
    "--has-select",
    "--has-set-scheme",
    "--has-share",
    "--has-shared-elements",
    "--has-shared-settings",
    "--has-sizing-titles",
    "--has-slider",
    "--has-snap-changes",
    "--has-sounds=<app.json>",
    "--has-status-bar-style",
    "--has-swipe-toggles",
    "--has-text-box",
    "--has-text-decoration",
    "--has-text-language",
    "--has-text-selection",
    "--has-tier2",
    "--has-time-picker",
    "--has-toggles",
    "--has-transforms",
    "--has-vectors",
    "--has-vertical-input",
    "--has-video",
    "--has-video-controls",
    "--has-video-policy",
    "--has-wakelock",
    "--has-wall-clock",
    "--material-sp",
    "--tier2-text",
];

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!(
            "usage: exact-core-link <app.plan> <core-links.rs> [--images] [--tier2] [--app-module-development] | --font-stacks <app.plan> <out.json> | <query>... <app.plan>\nqueries: {}",
            QUERIES.join(" ")
        );
        process::exit(2);
    }
    if args[1].starts_with("--has-") || matches!(args[1].as_str(), "--tier2-text" | "--material-sp")
    {
        let plan = read_plan(args.last().unwrap());
        let mut answers = Vec::new();
        let bindings = &plan.bindings;
        for query in &args[1..args.len() - 1] {
            let flag = match query.as_str() {
                "--has-image-events" => exact_core_link::plan_uses_image_events(&plan),
                "--has-image-sizes" => native_tables::uses_image_sizes(&plan),
                "--has-pan" => exact_core_plan::presentation::hears_pan(&plan),
                "--has-images" => exact_core_link::plan_uses_images(&plan),
                "--has-set-scheme" => exact_core_link::plan_uses_set_scheme(&plan),
                "--has-haptic-commands" => exact_core_plan::haptic_commands_required(&plan),
                "--has-share" => exact_core_plan::share_required(&plan),
                "--has-orientationlock" => exact_core_plan::orientationlock_required(&plan),
                "--has-wakelock" => exact_core_plan::wakelock_required(&plan),
                "--has-root-settings" => plan.root_settings_required(),
                "--has-shared-settings" => {
                    plan.root_settings_required()
                        && exact_core_link::plan_opens_android_windows(&plan)
                }
                "--has-clock" => {
                    // A sound has a time on the session's clock.
                    !exact_core_plan::never_wakes(&plan) || exact_core_plan::sounds_required(&plan)
                }
                "--has-catalogs" => plan.locale.is_some(),
                "--has-wall-clock" => exact_origin_state::time::reads_wall_clock(&plan),
                "--has-frame-tabs" => exact_core_link::reader::tabs(&plan),
                "--has-frames" => exact_core_link::reader::selected(&plan),
                "--has-video" => exact_core_link::plan_uses_video(&plan),
                "--has-video-controls" => exact_core_link::plan_uses_video_controls(&plan),
                "--has-video-policy" => bindings
                    .iter()
                    .any(|b| b.is_prop(PropId::AudiovisualBackgroundPlaybackPolicy)),
                flag if flag.starts_with("--has-background-playback=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    exact_core_link::app_background_playback(&plan, path)
                        .unwrap_or_else(|e| fail(e))
                }
                "--has-media-artwork" => exact_core_link::plan_uses_media_artwork(&plan),
                "--has-atom-faces" => exact_core_plan::atom_faces(&plan),
                "--has-field-decorations" => exact_core_plan::field_decorations(&plan),
                "--has-atom-press" => exact_core_plan::atom_press(&plan),
                "--has-audio" => native_tables::uses_audio(&plan),
                "--has-transforms" => exact_core_link::plan_uses_android_transforms(&plan),
                "--has-gradients" => exact_core_link::plan_uses_gradient(&plan),
                "--has-backdrop-blur" => exact_core_link::plan_uses_progressive_blur(&plan),
                "--has-status-bar-style" => {
                    bindings.iter().any(|b| b.is_prop(PropId::StatusBarStyle))
                }
                "--has-border-patterns" => exact_core_link::plan_uses_border_patterns(&plan),
                "--has-box-shadows" => exact_core_link::plan_uses_box_shadow(&plan),
                "--has-hit-slop" => exact_core_link::plan_uses_hit_slop(&plan),
                "--has-hover-look" => exact_core_plan::hover_looks(&plan),
                "--has-image-blur" => exact_core_link::plan_uses_foreground_blur(&plan),
                "--has-press-feedback" => exact_core_link::plan_uses_press_feedback(&plan),
                "--has-scene-overflow" => exact_core_link::plan_uses_android_overflow(&plan),
                "--has-rounded-clips" => exact_core_link::plan_uses_android_rounded_clips(&plan),
                "--has-scroll-snap" => native_tables::uses_scroll_snap(&plan),
                "--has-press-detail" => plan.reads_mouse_record(),
                "--has-list-placement" => exact_core_plan::lists::places(&plan),
                "--has-drag-timelines" => exact_core_link::plan_uses_drag_timelines(&plan),
                "--has-keyframes" => exact_core_link::plan_uses_entry_keyframes(&plan),
                "--has-layout-motion" => {
                    exact_core_plan::presentation::uses_layout_motion(&plan)
                        || exact_core_plan::shared_elements(&plan)
                }
                "--has-exit-motion" => exact_core_link::plan_uses_exits(&plan),
                "--has-shared-elements" => exact_core_plan::shared_elements(&plan),
                "--has-list-reveals" => exact_core_link::plan_uses_element_scroll(&plan),
                "--has-field-commands" => exact_core_link::plan_uses_field_commands(&plan),
                flag if flag.starts_with("--has-clipboard-writer=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    exact_core_link::app_clipboard_writer(&plan, path).unwrap_or_else(|e| fail(e))
                }
                "--has-hrefs" => exact_core_link::plan_uses_hrefs(&plan),
                "--has-link-role" => exact_core_link::plan_uses_link_role(&plan),
                "--has-app-sources" => exact_core_plan::has_app_sources(&plan),
                "--has-vectors" => exact_core_link::plan_uses_vectors(&plan),
                "--has-fonts" => exact_core_link::plan_uses_custom_fonts(&plan),
                "--has-font-typography" => exact_core_link::plan_uses_android_typography(&plan),
                "--has-text-selection" => exact_core_plan::uses_text_selection(&plan),
                "--has-text-decoration" => exact_core_link::plan_uses_text_decoration(&plan),
                "--has-text-language" => exact_core_plan::text_language(&plan),
                "--has-scroll-clip" => exact_core_plan::scroll_clip_margin(&plan),
                "--has-swipe-toggles" => exact_core_plan::presentation::has_swipe_toggles(&plan),
                "--has-text-box" => bindings.iter().any(|b| b.is_style(StyleId::TextBoxTrim)),
                flag if flag.starts_with("--has-sounds=") => {
                    let path = std::path::Path::new(flag.split_once('=').unwrap().1);
                    let session = exact_core_link::app_sound_session(&plan, path);
                    answers.push(session.unwrap_or_else(|e| fail(e)).unwrap_or("0".into()));
                    continue;
                }
                "--material-sp" => {
                    answers.push(material_sp(&plan));
                    continue;
                }
                "--has-color-scheme" => exact_core_link::plan_uses_color_scheme(&plan),
                "--has-caret-color" => bindings.iter().any(|b| b.is_style(StyleId::CaretColor)),
                "--has-access-actions" => exact_core_plan::access_actions(&plan),
                "--has-access-sets" => exact_core_plan::access_sets(&plan),
                "--has-accent-color" => exact_core_link::plan_uses_accent_color(&plan),
                "--has-head" => exact_core_link::plan_uses_head(&plan),
                "--has-colour-roles" => exact_core_link::plan_uses_android_palette(&plan),
                "--has-progress" => exact_core_link::plan_uses_android_progress(&plan),
                "--has-select" => exact_core_link::plan_uses_select(&plan),
                "--has-live-options" => exact_core_plan::select_mounts(&plan).next().is_some(),
                "--has-toggles" => exact_core_plan::needs_toggle(&plan),
                "--has-slider" => exact_core_plan::needs_slider(&plan),
                "--has-own-spinbutton" => exact_core_plan::own_spinbutton(&plan),
                "--has-sizing-titles" => exact_core_plan::sizing_titles(&plan),
                "--has-date-picker" => exact_core_plan::needs_date_picker(&plan),
                "--has-time-picker" => exact_core_plan::needs_time_picker(&plan),
                "--has-disclosures" => exact_core_plan::disclosures(&plan),
                "--has-invokers" => native_tables::uses_invokers(&plan),
                "--has-pull-refresh" => exact_core_link::plan_uses_refresh(&plan),
                "--has-key-routes" => exact_core_plan::routes_keys(&plan),
                "--has-key-shortcuts" => exact_core_plan::key_shortcuts(&plan),
                "--has-keyboard-dismissal" => exact_core_plan::keyboard_dismissal(&plan),
                "--has-scroll-drags" => exact_core_plan::scroll_drags(&plan),
                "--has-snap-changes" => exact_core_plan::snap_changes(&plan),
                "--has-dialogs" => {
                    exact_core_link::plan_uses_dialogs(&plan)
                        || exact_core_link::plan_uses_route_sheets(&plan)
                }
                "--has-route-sheets" => exact_core_link::plan_uses_route_sheets(&plan),
                "--has-route-zoom" => {
                    plan.router.is_some()
                        && bindings.iter().any(|b| b.is_prop(PropId::NavigationSource))
                }
                "--has-context-menus" => exact_core_link::plan_uses_context_menus(&plan),
                // A menu that a finger asks for opens at a point, as another opens at its anchor.
                "--has-popover-anchor" => {
                    native_tables::popover_anchor(&plan)
                        || bindings.iter().any(|b| b.is_prop(PropId::ContextPopover))
                            && bindings.iter().any(|b| b.is_prop(PropId::Popover))
                }
                "--has-popovers" => bindings.iter().any(|b| b.is_prop(PropId::Popover)),
                "--has-composition" => exact_core_link::plan_uses_composition(&plan),
                "--has-field-sizing" => exact_core_link::plan_uses_growing_textarea(&plan),
                "--has-vertical-input" => exact_core_link::plan_uses_vertical_input(&plan),
                "--has-paragraphs" => exact_core_link::plan_uses_paragraphs(&plan),
                "--has-media-seek" => exact_core_plan::uses_media_seek(&plan),
                "--has-motion-transaction" => exact_core_plan::uses_motion_transaction(&plan),
                "--has-player-events" => native_tables::uses_player_events(&plan),
                "--has-inline-controls" => exact_core_link::plan_uses_inline_controls(&plan),
                "--has-markdown" => native_tables::node_has(&plan, NodeType::Text, PropId::Markup),
                "--has-routes" => plan.router.is_some(),
                "--has-bundle-version" => exact_core_plan::host_facts::reads_bundle_version(&plan),
                "--has-page" => exact_core_plan::host_facts::reads_window_visibility(&plan),
                "--has-reduced-motion" => exact_core_link::plan_uses_reduced_motion(&plan),
                "--has-resize" => exact_core_link::plan_uses_resize(&plan),
                "--has-tier2" => exact_core_link::plan_needs_tier2_text(&plan),
                "--tier2-text" => {
                    let promotions = exact_core_link::plan_tier2_text_promotions(&plan);
                    if !promotions.is_empty() {
                        let diagnostic =
                            exact_core_link::format_tier2_promotion_diagnostic(&promotions);
                        eprintln!("exact-core-link: {diagnostic}");
                    }
                    !promotions.is_empty()
                }
                _ => {
                    eprintln!("unknown plan query: {query}");
                    process::exit(2);
                }
            };
            answers.push(if flag { "1" } else { "0" }.to_owned());
        }
        println!("{}", answers.join(" "));
        return;
    }
    if args.len() == 4 && args[1] == "--font-stacks" {
        let stacks = exact_core_link::serialize_custom_font_stacks(&read_plan(&args[2]));
        let written = stacks.map(|json| write(&args[3], json)).is_some();
        println!("{}", u8::from(written));
        return;
    }
    let plan = read_plan(&args[1]);
    let images = args.iter().skip(3).any(|a| a == "--images");
    let tier2 = args.iter().skip(3).any(|a| a == "--tier2");
    let emitted = if args[3..].iter().any(|s| s == "--app-module-development") {
        exact_core_link::emit_module_development(&plan, images, tier2)
    } else {
        match (images, tier2) {
            (true, true) => exact_core_link::emit_images_tier2(&plan),
            (true, false) => exact_core_link::emit_images(&plan),
            (false, true) => exact_core_link::emit_tier2(&plan),
            (false, false) => exact_core_link::emit(&plan),
        }
    };
    let source =
        emitted.unwrap_or_else(|refusal| fail(format_args!("core link refused: {refusal}")));
    write(&args[2], source);
}

fn fail(message: impl std::fmt::Display) -> ! {
    eprintln!("{message}");
    process::exit(1)
}

fn write(path: &str, bytes: impl AsRef<[u8]>) {
    fs::write(path, bytes).unwrap_or_else(|e| fail(format_args!("write {path}: {e}")));
}

fn read_plan(input: &str) -> exact_plan::Plan {
    let bytes = fs::read(input).unwrap_or_else(|e| fail(format_args!("read {input}: {e}")));
    exact_plan::Plan::decode(&bytes).unwrap_or_else(|e| fail(format_args!("decode {input}: {e}")))
}

fn material_sp(plan: &exact_plan::Plan) -> String {
    exact_core_link::material_sp(plan).unwrap_or_else(|| "0".into())
}

#[cfg(test)]
#[path = "../query_tests.rs"]
mod tests;
