//! Plan-level capability selection for macOS Core products (`LLP 1252`, `LLP 1258.001`, `P9`).

use crate::MacosAppConfig;
use exact_apple_tool::selection::appkit::{
    node_has, plan_uses_form_controls, plan_uses_menu_placement, plan_uses_window_links,
    uses_shared_editor, worker_font_weights,
};
use exact_apple_tool::{
    build::{native_views::local, scene_catalogue, CapturedInputs, CoreArchivePlan},
    selection,
};
use exact_core_plan::{presentation, AdmissionHost, BindingKey};
use exact_plan::{EventKind, Plan};
use exact_scene::Role;
use exact_schema::PropId::{
    AccessibilityChecked, AccessibilityExpanded, AccessibilityPressed, AccessibilitySelected,
};
use exact_schema::{NodeType, PropId, StyleId};

#[derive(Default)]
struct Requirements {
    hint: bool,
    input: bool,
    shown: bool,
    standard_library: bool,
}

// The flags used to generate Swift links and the template's capability set
// come from one declaration. Destructure Core exhaustively so new archive
// inputs require a compatibility decision. Swift rows give the template default,
// the host requirements and the emitted name. Derived predicates read
// only the direct selections, regardless of the order of the rows.
macro_rules! selection_flags {
    (
        core {
            $($core:ident: $linked:literal $([$($core_need:ident),+])?
                $(derived($archive:expr))? $(from $core_test:expr)?,)*
        }
        swift($plan:ident, $config:ident, $release:ident, $views:ident, $modules:ident)
        deriving_from $base:ident {
            $($flag:ident: $enabled:literal $([$($need:ident),+])? $(=> $name:literal)?
                $(derived($derived:expr))? $(from $predicate:expr)?,)*
        }
    ) => {
        /// Resolved single-archive build selection for a macOS Core product (`P11`).
        #[derive(Clone, Debug, Default)]
        pub struct SelectedPlan {
            pub archive_plan: CoreArchivePlan,
            release_links: Option<Result<String, crate::MacosAdmissionRefusal>>,
            pub(crate) account: Option<exact_apple_tool::build::account_origin::Account>,
            pub(crate) workspace_columns: Vec<String>,
            pub(crate) sound_files: Vec<String>,
            pub worker_font_weights: Vec<u32>,
            pub image_events: exact_apple_tool::build::ImageEvents,
            pub route_dividers: Vec<(u32, u32, u32, u32)>,
            pub route_heights: Vec<(u32, String)>,
            pub form_widths: Vec<(u32, f64)>,
            pub reader_loads: Vec<usize>,
            pub reader_navigations: Vec<usize>,
            pub reader_messages: Vec<usize>,
            pub reader_closes: Vec<usize>,
            pub reader_scrolls: Vec<usize>,
            pub launch: Vec<String>,
            pub tooltip_delays: [Option<u16>; 2],
            pub(crate) world_selector: String,
            pub captured: Option<CapturedInputs>,
            $(pub $flag: bool,)*
            pub no_std: bool,
        }

        /// Full-capability selection for the cached dynamic-core `ExactDevHost.app` template.
        pub fn dynamic_dev_selection(minimum_os: &str) -> SelectedPlan {
            SelectedPlan {
                $($flag: $enabled,)*
                archive_plan: CoreArchivePlan {
                    $($core: $linked,)*
                    target: macos_target_triple().to_owned(),
                    deployment_target: Some(minimum_os.to_owned()),
                    catalogue: "rust-vectors-admission-images".to_owned(),
                    piece: "inputs".to_owned(),
                    ..Default::default()
                },
                image_events: exact_apple_tool::build::ImageEvents {
                    load: true,
                    error: true,
                },
                captured: Some(CapturedInputs {
                    clock: true,
                    shown: true,
                }),
                ..Default::default()
            }
        }

        impl SelectedPlan {
            /// Add all the shared development host has. An app that needs more than that
            /// host then keeps the host it builds when an edit uses another feature. A store
            /// compiles for its plan.
            pub(crate) fn widen(&mut self, config: &MacosAppConfig) -> bool {
                if config.store {
                    return false;
                }
                let host = dynamic_dev_selection(&config.minimum_os);
                $(self.$flag |= host.$flag;)*
                $(self.archive_plan.$core |= host.archive_plan.$core;)*
                self.archive_plan.catalogue = host.archive_plan.catalogue;
                self.archive_plan.piece = host.archive_plan.piece;
                self.image_events = host.image_events;
                self.captured = host.captured;
                self.label_selection |= self.tier2;
                self.no_std = false;
                true
            }

            fn from_plan(
                $plan: &Plan, $config: &MacosAppConfig, $release: bool, $views: bool, $modules: bool,
            ) -> Self {
                use EventKind::*;
                let $base = Self {
                    archive_plan: CoreArchivePlan {
                        $($($core: $core_test,)?)*
                        ..Default::default()
                    },
                    $($($flag: $predicate,)?)*
                    reader_loads: crate::reader::listeners($plan, Load),
                    reader_navigations: crate::reader::listeners($plan, Navigate),
                    reader_messages: crate::reader::listeners($plan, Message),
                    reader_closes: crate::reader::listeners($plan, Close),
                    reader_scrolls: crate::reader::listeners($plan, Scroll),
                    sound_files: exact_apple_tool::build::sounds::files($plan),
                    worker_font_weights: worker_font_weights($plan),
                    launch: $config.launch.clone(),
                    tooltip_delays: $config.tooltip_delays,
                    world_selector: exact_apple_tool::build::world_surface_selector($plan, "world"),
                    ..Self::default()
                };
                Self {
                    archive_plan: CoreArchivePlan {
                        $($($core: $archive,)?)*
                        ..$base.archive_plan
                    },
                    $($($flag: $derived,)?)*
                    ..$base
                }
            }

            fn requirements(&self) -> Requirements {
                let mut needs = Requirements::default();
                $($($(needs.$core_need |= self.archive_plan.$core;)+)?)*
                $($($(needs.$need |= self.$flag;)+)?)*
                needs
            }

            pub(crate) fn emit_swift_flags(&self, swift: &mut String) {
                use std::fmt::Write;
                $(
                    $(writeln!(swift, "let {}: Bool = {}", $name, self.$flag).unwrap();)?
                )*
            }

            pub(crate) fn capabilities(&self) -> std::collections::BTreeSet<&'static str> {
                let CoreArchivePlan {
                    target: _, deployment_target: _, catalogue: _, piece: _, playback: _,
                    // The Mac has no shared text session: a fixed text compiles its own record.
                    text_root: _, uikit: _,
                    mac_store, mac_store_package, mac_store_sources, data_actor, event_streams, $($core,)*
                } = &self.archive_plan;
                let mut flags = std::collections::BTreeSet::new();
                let mut add = |name, enabled: bool| flags.extend(enabled.then_some(name));
                $(add(stringify!($flag), self.$flag);)*
                $(add(concat!("core.", stringify!($core)), *$core);)*
                add("data_actor", !data_actor.is_empty());
                add("event_streams", !event_streams.is_empty());
                add("socket_streams", exact_apple_tool::build::streams::sockets(event_streams));
                add("video_ticks", self.archive_plan.playback.video_ticks);
                add("image_load", self.image_events.load);
                add("image_error", self.image_events.error);
                add("captured_clock", self.captured.is_some_and(|c| c.clock));
                add("captured_shown", self.captured.is_some_and(|c| c.shown));
                add("store", mac_store.is_some() || mac_store_package.is_some() || !mac_store_sources.is_empty());
                add("launch", !self.launch.is_empty());
                add("tooltip_delays", self.archive_plan.interest && self.tooltip_delays != [None; 2]);
                add("route_dividers", !self.route_dividers.is_empty());
                add("route_heights", !self.route_heights.is_empty() || !self.form_widths.is_empty());
                add("reader", !self.reader_loads.is_empty() || !self.reader_navigations.is_empty()
                    || !self.reader_messages.is_empty() || !self.reader_closes.is_empty()
                    || !self.reader_scrolls.is_empty());
                flags
            }
        }
    };
}

selection_flags! {
    core {
        development: true from !release,
        images: true derived(base.vectors || selection::native(plan, "Image")
            || exact_core_plan::atom_faces(plan)),
        worlds: false,
        tier2: false derived(base.tier2),
        gestures: false,
        tier2_stress_lab: false,
        literal_colours: true from true,
        debug_info: false from release,
        appkit_host: true from true,
        mac_reader: false,
        reader_links: false [shown] derived(!base.reader_navigations.is_empty()),
        reader_place: false [shown] derived(!base.reader_scrolls.is_empty()
            || crate::reader::opens_at_a_place(plan)),
        mac_table: false,
        list_selection: false [input] from exact_core_plan::lists::uses_selection(plan),
        mac_type_select: false [hint] from selection::native_property(plan, &[PropId::TypeSelect]),
        mac_swipes: false derived(base.swipes),
        font_smoothing: true [shown] from has_style(plan, StyleId::FontSmoothing),
        selection_events: true,
        mac_paragraph_menus: true derived(base.text_selection
            && plan.nodes.iter().any(|node| exact_core_plan::paragraph_context_menu(plan, &node))),
        composition: true [shown] from handles(plan, &[Compositionstart, Compositionend]),
        mac_file_drops: true [shown] derived(base.file_drops),
        paste: true [shown] derived(base.field && handles(plan, &[Paste])),
        paste_html: true [shown] derived(base.field && handles(plan, &[Paste])
            && exact_core_plan::paste_html_required(plan)),
        writing_suggestions: true [hint] from selection::writing_suggestions(plan),
        field_length: true from selection::field_length(plan),
        range_frames: true from exact_core_plan::uses_range_frame(plan),
        scroll_metrics: true from exact_core_plan::uses_scroll_metrics(plan),
        swipe_toggles: true from presentation::has_swipe_toggles(plan),
        text_language: true from exact_core_plan::text_language(plan),
        popover_side: true from selection::mac_popover_side(plan),
        text_popover: true from selection::text_popover(plan),
        popover_anchor: true from selection::mac_popover_anchor(plan),
        background_layers: true from exact_core_link::plan_uses_background_layers(plan),
        mac_split_resize: false,
        pane_choice: true from plan.pane_slots().next().is_some(),
        mac_replacements: false,
        mac_focus: true derived(base.focus_events),
        mac_characters: true derived(base.character_ranges),
        mac_text_export: false [shown] from exact_core_plan::text_export_required(plan),
        mac_frames: false from exact_core_link::reader::selected(plan)
            && exact_core_plan::document_commands_required(plan),
        mac_export_check: false derived(base.archive_plan.mac_text_export
            || exact_core_plan::declares_text_export(plan)),
        markdown_runs: true [standard_library] from selection::markdown_labels(plan),
        geometry_observers: true [input] from handles(plan, &[Resize, Intersect]),
        host_requires_std: true,
        paint_order: true,
        ibex_carrier: true from (!config.store || !config.store_sources.is_empty())
            && exact_core_plan::has_app_sources(plan),
        app_http: true,
        app_upload: true,
        app_download: true,
        app_secrets: false,
        app_modules: false from app_modules,
        shared_streams: true from exact_core_plan::shares_streams(plan),
        app_module_views: false from local_views,
        account_windows: false,
        wakelock: false from exact_core_plan::wakelock_required(plan),
        sounds: true from exact_core_plan::sounds_required(plan),
        worker_haptics: false,
        inline_atoms: false from exact_core_plan::atom_faces(plan),
        atom_press: false [shown] from exact_core_plan::atom_press(plan),
        clipboard_writer: true from exact_core_plan::clipboard_writer_required(plan),
        header_default: true [hint] from selection::header_default(plan),
        title_segments: true from selection::headers::controls(plan).segments,
        button_hints: true [hint] from selection::native_property(plan, &[PropId::AccessibilityHint, PropId::AccessibilityInputLabels, PropId::AccessibilityValue]),
        access_options: true from exact_core_plan::access_options(plan),
        invokers: true,
        interest: true [input] from selection::native_property(plan, &[PropId::Interestfor]),
        file_picker: true from selection::native(plan, "File"),
        file_cancel: true [hint] from exact_core_plan::file_inputs(plan)
            .any(|id| exact_core_plan::handles(plan, &plan.node(id), Cancel)),
        slider_text: true from exact_core_plan::own_spinbutton(plan)
            || exact_core_plan::needs_slider_text(plan),
        slider_neutral: true from exact_core_plan::slider_neutral(plan),
        bound_path: true derived(base.vectors && (0..plan.nodes.len() as u32)
            .any(|i| exact_vector::lower::has_bound_path(plan, i))),
        sizing_titles: true from exact_core_plan::sizing_titles(plan),
        button_subtitles: true from exact_core_plan::button_subtitles(plan),
        date_picker: true derived(base.day_picker || base.time_picker || base.date_time_picker),
        color_well: true from exact_core_plan::needs_color_well(plan),
        control_label: true [shown] from selection::control_label(plan),
        select_control: true from exact_core_link::plan_uses_select(plan),
        live_options: true from exact_core_plan::select_mounts(plan).next().is_some(),
        switch_control: true from exact_core_plan::needs_switch(plan),
        system_spacing: true from exact_core_plan::needs_system_spacing(plan),
        localized: false from selection::reads_region(plan),
        wall_clock: true from plan.locale.is_some() || selection::reads_wall_clock(plan),
        bundle_version: true from exact_core_plan::host_facts::reads_bundle_version(plan),
        reveal_results: true [input] from !plan.result_actions().is_empty(),
        text_ranges: true [input] from plan.uses_text_ranges(),
        share_html: true from exact_core_plan::share_html_required(plan),
        root_settings: true from plan.root_settings_required(),
        // The scene's entry is for iOS; this host publishes its window itself.
        shared_settings: true derived(base.multi_window && base.archive_plan.root_settings),
        timer_delays: true from selection::timer_delays(plan, config.any_expression),
        any_expression: false from config.any_expression,
    }
    swift(plan, config, release, local_views, app_modules) deriving_from base {
        worker_engine: false,
        typography: true => "macosHasTypography" from selection::typography(plan)
            || exact_core_link::plan_uses_font_typography(plan),
        middle_ellipsis: true => "macosHasMiddleEllipsis" from selection::middle_ellipsis(plan),
        line_room: true from selection::line_room(plan),
        text_box: true from has_style(plan, StyleId::TextBoxTrim),
        text_labels: true from node_has(plan, NodeType::Text, PropId::AccessibilityLabel),
        custom_fonts: true [standard_library] from exact_core_link::plan_uses_custom_fonts(plan),
        font_families: true derived(base.custom_fonts || base.archive_plan.markdown_runs
            || has_style(plan, StyleId::FontFamily)),
        native_hints: true,
        native_events: true,
        scene_admission: true [hint] => "macosHasSceneAdmission" from selection::native(plan, "Head")
            || selection::landmarks(plan)
            || selection::colour_scopes(plan)
            || has_style(plan, StyleId::FontSmoothing)
            || exact_core_link::plan_uses_set_scheme(plan),
        caret_color: true derived(base.field && has_style(plan, StyleId::CaretColor)),
        appearance: true from selection::appearance(plan),
        visual_effects: true [hint] => "macosHasVisualEffects" from selection::visual_effects(plan),
        swipe_actions: true [hint] from presentation::has_swipe_groups(plan),
        snap: true [hint] => "macosHasSnap" from selection::snap(plan),
        scroll_indicators: true => "macosHasScrollIndicators" from selection::scroll_indicators(plan),
        scroll_policy: true [hint] from selection::native_property(plan, &exact_schema::safe_area::SCROLL_PROPERTIES),
        refresh: true [input] from exact_core_link::plan_uses_refresh(plan),
        selection_results: true from !plan.selection_actions().is_empty(),
        reveal_following: true from !plan.reveal_actions().is_empty(),
        scroll_positions: true from selection::native_property(plan, &[PropId::ScrollLeft, PropId::ScrollTop])
            || exact_core_plan::lists::has_scroll_from_end(plan),
        scroll_geometry: true [hint] from selection::geometry_scroll(plan),
        // A reveal that names an action is answered even where nothing scrolls.
        scroll: true => "macosHasScroll" from selection::native(plan, "Scroll")
            || !plan.reveal_actions().is_empty(),
        overscroll: true [hint] derived(base.scroll && has_style(plan, StyleId::OverscrollBehaviorY)),
        virtual_lists: true derived(base.scroll && exact_core_plan::lists::uses_window(plan)),
        pinned_headers: true derived(base.scroll && selection::pinned_headers(plan)),
        grouped_rows: true [hint] from presentation::has_grouped_rows(plan),
        viewport: true [hint],
        screen_reader: true from selection::reads_resource(plan, "exactViewport", &["screenReader"]),
        fullscreen: true from selection::reads_resource(plan, "exactViewport", &["displayMode", "fullscreen"]),
        color_scheme: true from selection::reads_resource(plan, "exactViewport", &["prefersColorScheme"]),
        reduced_motion: true from selection::reads_resource(plan, "exactViewport", &["prefersReducedMotion"]),
        reduced_transparency: true from selection::reads_resource(plan, "exactViewport", &["prefersReducedTransparency"]),
        contrast: true from selection::reads_resource(plan, "exactViewport", &["prefersContrast"]),
        color_differentiation: true from selection::reads_resource(plan, "exactViewport", &["differentiateWithoutColor"]),
        show_borders: true from selection::reads_resource(plan, "exactViewport", &["showBorders"]),
        system_scheme: true derived(base.screen_reader || base.fullscreen || base.color_scheme
            || base.reduced_motion || base.reduced_transparency || base.contrast
            || base.color_differentiation || base.show_borders),
        default_focus: true from exact_core_plan::default_focus(plan),
        access_actions: true from exact_core_plan::access_actions(plan),
        access_details: true from exact_core_plan::access_details(plan),
        spoken_ranges: true from selection::spoken_ranges(plan),
        stepper: true from exact_core_plan::needs_stepper(plan),
        range_text: true from exact_core_plan::needs_slider_text(plan),
        own_spinbutton: true from exact_core_plan::own_spinbutton(plan),
        live_regions: true from selection::native_property(plan, &[PropId::AccessibilityLive])
            || selection::has_role(plan, &["alert", "status"]),
        window_content_insets: true,
        screen_insets: true,
        native_chain: true from selection::native_chain(plan),
        auxiliary_areas: true from exact_core_plan::geometry_auxiliary(plan),
        opening_cover: false,
        window_page: true from plan.has_live_sources() || plan.resources.iter()
            .any(|row| exact_core_plan::host_facts::reads_window(plan, row, None)),
        window_name: true from selection::reads_resource(plan, exact_plan::page::SOURCE, &["name"]),
        keep_running: true from config.window.keep_running,
        hidden_title: true => "macosHasHiddenTitle" from config.window.hidden_title,
        window_background: true => "macosHasWindowBackground" from config.window.background.is_some(),
        accessory: true from config.accessory,
        image_data: true,
        image_cache_only: true from contract::cache_only_image(plan).is_some(),
        image_edges: true from selection::native_property(plan, &[PropId::SafeAreaExtend]),
        symbol_paint: true from has_style(plan, StyleId::SymbolRendering),
        item_order: true from has_style(plan, StyleId::Order),
        field: true from selection::native(plan, "Field"),
        // The engine's submit site is part of the native input layer.
        field_submit: true [hint] derived(base.field && selection::field_submit(plan)),
        recipient_fields: true from node_has(plan, NodeType::TextInput, PropId::Multiple),
        password_field: true from selection::password_field(plan),
        bare_field: true from selection::bare_field(plan),
        spaced_field: true from selection::spaced_field(plan),
        markdown_editor: true [hint, standard_library] from selection::markdown_editor(plan),
        block_moves: true derived(base.markdown_editor && selection::block_moves(plan)),
        field_atoms: false from exact_core_plan::field_atoms(plan),
        block_handles: true derived(base.markdown_editor && selection::block_handles(plan)),
        textarea: true from selection::textarea(plan),
        editor_padding: true [hint] derived(base.textarea && selection::inset_readers::inset_readers(plan).scroll_credit),
        growing_textarea: true [hint] from selection::growing_textarea(plan),
        option_groups: true => "macosHasOptionGroups"
            from exact_core_plan::option_groups(plan).next().is_some(),
        option_lines: true => "macosHasOptionLines"
            from exact_core_plan::option_lines(plan).next().is_some(),
        form_controls: true [shown] derived(base.archive_plan.control_label || plan_uses_form_controls(plan)),
        day_picker: true from selection::native(plan, "Date"),
        time_picker: true from selection::native(plan, "Time"),
        date_time_picker: true from selection::native(plan, "DateTimeLocal"),
        tab_strips: true from selection::segments(plan, Role::Tablist, Role::Tab, AccessibilitySelected),
        radio_strips: true from selection::segments(plan, Role::Radiogroup, Role::Radio, AccessibilityChecked),
        tab_sidebar: true from exact_core_link::plan_uses_native_tab_bar(plan)
            && exact_core_link::plan_uses_sidebar_tabs(plan),
        choice_states: true from selection::native_property(plan, &[
            AccessibilityChecked, AccessibilityPressed, AccessibilitySelected,
        ]),
        button_spinner: true from exact_core_plan::button_spinner(plan),
        disclosures: true from selection::native_property(plan, &[AccessibilityExpanded]),
        vectors: true from selection::native(plan, "Svg"),
        template_icons: true from exact_apple_stamp::vectors::has_templates(plan),
        vector_metrics: true derived(base.vectors && exact_core_plan::native_tables::bound_vector_metrics(plan)),
        vector_dashes: true derived(base.vectors && exact_vector::has_live_dashes(plan)),
        vector_loops: true derived(base.vectors && exact_vector::has_loops(plan)),
        transport: true from !plan.fetches.is_empty(),
        clock: true from selection::clock(plan),
        frame_timers: true from selection::frame_timers(plan),
        heading: true => "macosHasHeading" from plan.bindings.iter().any(|b| {
            b.is_prop(PropId::AccessibilityRole)
                && b.direct_text(plan).is_none_or(|r| r == exact_scene::Role::Heading.name())
        }),
        test_identifiers: true [standard_library] => "macosHasTestIdentifiers" from selection::test_identifiers(plan),
        router: true => "macosHasRouter" from plan.router.is_some(),
        route_sheets: true derived(base.router && selection::route_sheets(plan)),
        route_inspectors: false [hint] from selection::attached_inspectors(plan),
        menus: true [hint] derived(base.shortcuts || selection::menu_commands(plan)
            || ["dock", "status", "search"].iter().any(|word| plan_uses_menu_placement(plan, word))
            || selection::native_property(plan, &[PropId::MenuRemove, PropId::MenuKeys])),
        selection_actions: true [hint] derived(base.field && selection::selection_actions(plan)),
        dock: true,
        status_items: true,
        search_menu: true,
        tooltips: true [hint] from selection::native_property(plan, &[PropId::Title]),
        tab_indices: true [hint] from selection::native_property(plan, &[PropId::TabIndex]),
        return_presses: true [hint] from plan.bindings.iter().any(|b| {
            b.is_prop(PropId::ReturnPresses) && b.direct_text(plan) != Some("default")
        }),
        retain_focus: true [hint] from selection::native_property(plan, &[PropId::RetainFocus]),
        dialogs: true [shown] => "macosHasDialogs",
        prompt_fields: true,
        alert_default: true [hint] from selection::alert_default(plan),
        critical_alerts: true from exact_core_plan::critical_alert(plan),
        alert_icon: true,
        alert_checkboxes: true,
        dialog_commands: true from exact_core_link::dialog_commands_required(plan),
        dialog_sheets: true,
        toggle_events: true => "macosHasToggleEvents" from handles(plan, &[Toggle]),
        shortcuts: true from selection::native_property(plan, &[PropId::AccessibilityKeyShortcuts]),
        menu_shortcuts: true,
        pad_buttons: true from selection::pad_buttons(plan),
        opening_keys: false,
        keyboard_navigation: false => "macKeyboardNavigation" from config.keyboard_navigation,
        ordered_keys: false => "macOrderedKeys",
        prepare_editor: false,
        select_text: true,
        field_selection: true,
        textarea_input: true,
        composition_start: true from handles(plan, &[Compositionstart]),
        document_selection: true,
        label_selection: false,
        range_frame: true derived(base.field && exact_core_plan::uses_range_frame(plan)),
        replace_text: true,
        context_menus: true [shown],
        menu_titles: true from !crate::menu_titles::for_language(&config.lang).is_empty(),
        protocol_handlers: true,
        multi_window: true [standard_library] => "macosHasMultiWindow" from exact_core_link::plan_uses_open_window(plan)
            || !plan.route_windows.is_empty()
            || plan_uses_window_links(plan),
        named_windows: true => "macosHasNamedWindows" from exact_core_plan::native_tables::plan_uses_named_windows(plan),
        host_commands: true [hint, standard_library] derived(base.reveal || base.share || base.open_url
            || base.archive_plan.mac_text_export || base.archive_plan.mac_frames || base.video_seeks || base.video_picture || exact_core_link::plan_closes_window(plan) || exact_core_link::plan_uses_host_commands(plan)),
        share: true from exact_core_plan::any_command(plan, |name, _| name == "share"),
        open_url: true from exact_core_plan::open_url_required(plan),
        reveal: true from exact_core_link::plan_uses_element_scroll(plan)
            || exact_core_plan::lists::uses_selection(plan),
        window_commands: true from exact_core_link::plan_uses_window_commands(plan),
        page_zoom: true from uses_page_zoom(plan),
        nav_chrome: true [hint] => "macosHasNavChrome" from selection::navigation_chrome(plan),
        navigation_scroll: true,
        hidden_bars: true from selection::hidden_bars(plan),
        header_subtitle: true from selection::header_subtitle(plan),
        search_controls: true [hint] from selection::search_controls(plan),
        header_search: true derived(base.nav_chrome && base.field && selection::header_search(plan)),
        first_click: true from plan.bindings.iter()
            .any(|b| b.is_prop(PropId::Href) && b.direct_text(plan) != Some(""))
            || ["Button", "Pressable"].iter().any(|kind| selection::native(plan, kind))
            || exact_core_plan::native_tables::listeners(plan, Press)
                .any(|(_, node)| [NodeType::View as u8, NodeType::Text as u8].contains(&node.node_type))
            || exact_core_plan::app_region(plan),
        app_region: true from exact_core_plan::app_region(plan),
        hrefs: true [shown] => "macosHasHrefs" from selection::hrefs(plan),
        links: true => "macosHasLinks" from selection::appkit::links(plan),
        external_links: true from exact_core_plan::plan_uses_hrefs(plan),
        link_titles: true from selection::appkit::titled_links(plan),
        drag_links: true from selection::drag_links(plan),
        file_drops: true [shown] from plan.bindings.iter()
            .any(|b| b.is_prop(PropId::DropAccept) && b.direct_text(plan) == Some("x-exact/file")),
        local_drops: true derived(base.file_drops || selection::local_drops(plan)),
        picked_files: false,
        spring_links: true from selection::native_property(plan, &[PropId::Springload]),
        material: true [hint] => "macosHasMaterial" from exact_core_link::plan_uses_material(plan)
            || exact_core_link::plan_uses_glass_button(plan),
        button_face: true [hint] from exact_core_link::plan_uses_button_face(plan),
        button_accent: true derived(base.button_face && uses_button(plan, "push-accent")),
        button_tint: true derived(base.button_face
            && (uses_button(plan, "push-accent") || uses_button(plan, "glass-accent"))
            && (exact_core_link::plan_uses_accent_color(plan) || exact_core_link::app_accent(plan).is_some())),
        box_shadow: true [hint] from exact_core_link::plan_uses_box_shadow(plan),
        gradient: true from exact_core_link::plan_uses_gradient(plan),
        text_selection: true from exact_core_plan::uses_text_selection(plan),
        paragraph_links: true derived(base.archive_plan.markdown_runs && presentation::uses_paragraph_links(plan, AdmissionHost::AppKit)),
        inline_paragraphs: true derived(base.archive_plan.markdown_runs || selection::inline_paragraphs(plan)),
        inline_pills: true => "macosHasInlinePills" from selection::appkit::inline_pills(plan),
        run_room: true from exact_core_plan::pads_runs(plan),
        run_symbol: true from exact_core_plan::symbol_runs(plan),
        transform: true [hint],
        fades: true [hint] from exact_core_link::plan_uses_animations(plan),
        press_look: true [hint] from exact_core_link::plan_uses_press_feedback(plan),
        press_cues: true [hint] from selection::press_haptics(plan),
        haptic_commands: true from exact_core_plan::haptic_commands_required(plan),
        scale_keyframes: true => "macScaleKeyframes" derived(base.fades && exact_core_link::appkit_scale_keyframes(plan)),
        scale_pairs: true => "macScalePairs" derived(base.fades && exact_core_link::appkit_scale_pairs(plan)),
        transitions: true,
        layout_transitions: true,
        height_transitions: true from presentation::uses_height_transition(plan),
        hover: true [input] => "macosHasHover" from handles(plan, &[Hover]),
        hover_record: true from plan.takes_event_record(Hover, 1),
        run_hover: true from selection::appkit::hovered_runs(plan),
        pointer: true [input],
        reorder: false,
        lifts_selection: false from exact_core_plan::lists::lifts_selections(plan),
        swipes: false => "macosHasSwipes" from handles(plan, &[Swipeleft, Swiperight]),
        wheel: true from handles(plan, &[Wheel]),
        history_swipe: true from handles(plan, &[Historyswipe]),
        mouse_press: true [input] => "macMouseValues" derived(base.archive_plan.list_selection || plan.reads_mouse_record()),
        double_clicks: true [shown] from handles(plan, &[Dblclick]),
        context_events: true => "macContextEvents" from plan.takes_event_record(Contextmenu, 0),
        text_menus: true derived(plan.nodes.iter()
            .any(|node| exact_core_plan::text_context_menu(plan, &node)
                && (base.tier2 || !exact_core_plan::paragraph_context_menu(plan, &node)))),
        character_ranges: true from plan.names_character(),
        definitions: false from local::shows_definitions(plan),
        focus_events: true => "macFocusEvents" from handles(plan, &[Focusin, Focusout])
            // A field reports its own editing. Any other element is seen by the window alone.
            || [Focus, Blur].iter().any(|&event| exact_core_plan::native_tables::listeners(plan, event)
                .any(|(_, node)| node.node_type != NodeType::TextInput as u8)),
        field_keys: true [input] derived(base.key_capture || base.focus_events || handles(plan, &[Key, Keyup, Focus, Blur])),
        key_releases: true from handles(plan, &[Keyup]),
        modifier_keys: true from handles(plan, &[Key, Keyup, Keycapture]),
        editor_keys: true,
        // A field, Tab or a bound list answers a key after the app, which can prevent it.
        held_keys: true,
        key_capture: true from handles(plan, &[Keycapture]),
        list_delete: true from handles(plan, &[Delete]),
        focus_ring_override: true [hint] from config.store || exact_core_plan::uses_focus_ring_override(plan),
        video: true [hint] from exact_core_link::plan_uses_video(plan),
        video_controls: false derived(base.video && exact_core_link::plan_uses_video_controls(plan)),
        video_seeks: false from exact_core_link::plan_uses_video(plan)
            && exact_core_plan::any_command(plan, |name, _| name == "fastSeek"),
        video_picture: false [shown] from exact_core_link::plan_uses_video(plan)
            && (exact_core_plan::native_tables::drives_picture(plan)
                || exact_core_plan::native_tables::picture_button(plan, true)),
        video_reports: false [shown] from exact_apple_stamp::classify::unlinked_video_events(plan).is_some(),
        webview: false [hint, standard_library] from crate::reader::selected(plan),
        prewarm_reader: false derived(base.webview && config.prewarm_reader),
        reader_find: false derived(base.webview && exact_core_plan::opens_find(plan)),
        native_views: false [shown] from local_views || exact_core_link::plan_uses_native_views(plan),
        worlds: false,
        surfaces: false,
        surface_events: false [shown] from exact_apple_tool::build::hears_surfaces(plan),
        origin: false => "macosUsesOrigin",
        workspace: true from config.workspace.is_some(),
        document: false from config.document.is_some(),
        workspace_activation: false,
        styled_measure: true,
        tier2: false from selection::needs_tier2_text(plan),
    }
}

impl SelectedPlan {
    pub(crate) fn core_links(
        &mut self,
        plan: &Plan,
    ) -> Result<String, crate::MacosAdmissionRefusal> {
        if let Some(links) = self.release_links.take() {
            return links;
        }
        let mut gaps = Default::default();
        self.archive_plan
            .emit_links(
                plan,
                self.tier2,
                self.native_hints.then_some(self.scene_admission),
                &mut gaps,
            )
            .map_err(|raw| crate::admit::link_refusal(raw, gaps))
    }

    pub(crate) fn mac_prefix(&self) -> &'static str {
        if self.worker_engine {
            "exact_worker_"
        } else {
            "exact_mac_"
        }
    }

    /// The entries that the session view calls, those of a collection's engine included.
    pub(crate) fn view_prefix(&self) -> &'static str {
        match (self.origin, &self.account) {
            (true, Some(_)) => "exact_account_view_",
            (true, None) => "exact_origin_view_",
            (false, _) => self.session_prefix(),
        }
    }

    pub(crate) fn session_prefix(&self) -> &'static str {
        CapturedInputs::session_prefix(self.captured, self.worker_engine)
    }

    pub(crate) fn has_window_registry(&self) -> bool {
        self.nav_chrome || self.material || self.router || self.multi_window || self.workspace
    }

    pub(crate) fn toolbar_menus(&self) -> bool {
        self.context_menus && self.native_hints && self.has_window_registry()
    }

    pub(crate) fn has_menu_host(&self) -> bool {
        self.dialogs || self.menus || self.shortcuts || self.context_menus
    }

    /// Whether drops or file inputs give the app copies of files, or a module can read what a
    /// paste gives it.
    pub(crate) fn imports_files(&self) -> bool {
        self.file_drops
            || self.archive_plan.file_picker
            || (self.picked_files && self.archive_plan.paste)
    }

    pub(crate) fn collects_menu_rows(&self) -> bool {
        self.native_hints && (self.context_menus || (self.status_items && self.dialogs))
    }

    pub(crate) fn worker_needs_faces(&self) -> bool {
        self.font_families
            || self.worker_font_weights.is_empty()
            || self.worker_font_weights.iter().any(|w| w % 100 != 0)
    }

    pub fn segmented_controls(&self) -> bool {
        self.tab_strips || self.radio_strips
    }
}

/// Target triple for native Apple Silicon / Intel macOS builds.
pub fn macos_target_triple() -> &'static str {
    cfg!(target_arch = "x86_64")
        .then_some("x86_64-apple-darwin")
        .unwrap_or("aarch64-apple-darwin")
}

/// The conditions of the shared Swift sources that hold for a selection.
pub fn swift_defines(selected: &SelectedPlan) -> Vec<String> {
    let shown = selected.captured.is_some_and(|c| c.shown);
    [
        (shown, "CAPTURED_SHOWN"),
        (selected.vector_dashes, "VECTOR_DASHES"),
        (selected.vector_loops, "VECTOR_LOOPS"),
    ]
    .into_iter()
    .filter(|(holds, _)| *holds)
    .flat_map(|(_, name)| ["-D".to_owned(), name.to_owned()])
    .collect()
}

/// Swift target triple for `xcrun --sdk macosx swiftc`.
pub fn swift_target_triple(minimum_os: &str) -> String {
    let arch = cfg!(target_arch = "x86_64")
        .then_some("x86_64")
        .unwrap_or("arm64");
    format!("{arch}-apple-macos{minimum_os}")
}

/// Select the single staticlib archive, scene catalogue, and Swift feature flags for `plan`.
pub fn select_for_plan(plan: &Plan, config: &MacosAppConfig, release: bool) -> SelectedPlan {
    use exact_apple_tool::build::native_views::local;
    select_with_modules(
        plan,
        config,
        release,
        local::has_views(plan),
        local::has_calls(plan),
    )
}

pub(crate) fn uses_page_zoom(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, _| name == exact_core_plan::PAGE_ZOOM_COMMAND)
}

fn handles(plan: &Plan, events: &[EventKind]) -> bool {
    plan.handlers.iter().any(|h| events.contains(&h.event))
}

/// Whether an element without a press listens for a double-click. It then takes the pointer
/// itself.
fn double_clicks_unpressed(plan: &Plan) -> bool {
    exact_core_plan::native_tables::listeners(plan, EventKind::Dblclick).any(|(_, node)| {
        node.node_type != NodeType::Pressable as u8
            && !exact_core_plan::handles(plan, &node, EventKind::Press)
    })
}

fn has_style(plan: &Plan, id: StyleId) -> bool {
    plan.bindings.iter().any(|b| b.is_style(id))
}

impl SelectedPlan {
    /// The display settings that the app reads, in the bits of the preference report.
    pub(crate) fn display_preferences(&self) -> u32 {
        [
            (self.reduced_motion, 0),
            (self.reduced_transparency, 1),
            (self.contrast, 2),
            (self.color_differentiation, 19),
            (self.show_borders, 20),
        ]
        .into_iter()
        .map(|(reads, bit)| u32::from(reads) << bit)
        .sum()
    }
}

/// Whether a button can have a style that AppKit draws as `look`.
fn uses_button(plan: &Plan, look: &str) -> bool {
    plan.bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ButtonStyle))
        .any(|b| {
            let mut accent = false;
            let closed = exact_core_plan::closed_words(plan, &b, |name| {
                accent |= exact_schema::button_style(name)
                    .is_some_and(|style| style.macos.trim_start_matches('~') == look);
            });
            accent || !closed
        })
}

pub(crate) fn select_with_modules(
    plan: &Plan,
    config: &MacosAppConfig,
    release: bool,
    local_views: bool,
    app_modules: bool,
) -> SelectedPlan {
    let mut s = SelectedPlan::from_plan(plan, config, release, local_views, app_modules);
    let images = s.archive_plan.images;
    let has_prop = |prop| selection::native_property(plan, &[prop]);
    let context_popover = has_prop(PropId::ContextPopover);
    use exact_plan::EventKind::*;
    s.context_menus = context_popover || handles(plan, &[Contextmenu]);
    s.dialogs = selection::alerts(plan)
        || s.dialog_commands
        || s.toggle_events
        || context_popover
        || s.archive_plan.interest;
    s.dialog_sheets = s.dialogs && selection::dialog_sheet(plan);
    s.prompt_fields = s.dialogs && s.field && selection::prompt_fields(plan);
    s.alert_icon = s.dialogs && images && exact_core_plan::alert_icon(plan);
    s.alert_checkboxes = s.dialogs && s.form_controls && exact_core_plan::alert_checkboxes(plan);
    (s.layout_transitions, s.transitions, s.transform) = selection::appkit::motion(plan);
    s.native_chain |= s.auxiliary_areas;
    (s.window_content_insets, s.screen_insets) = if s.auxiliary_areas {
        (true, true)
    } else {
        selection::appkit_window_insets(plan)
    };
    s.viewport = s.page_zoom
        || s.system_scheme
        || s.window_content_insets
        || s.screen_insets
        || selection::appkit_viewport(plan);
    s.reorder = s.virtual_lists && selection::appkit::single_list_reorder(plan);
    s.pointer = s.reorder
        || s.swipes
        || s.wheel
        || s.history_swipe
        || handles(plan, &[Pan, Pointerdown, Pointermove, Pointerup])
        || s.double_clicks && double_clicks_unpressed(plan)
        || has_style(plan, StyleId::Cursor);
    s.image_events = exact_apple_tool::build::ImageEvents::select(plan, images, false);
    let command = |wanted: &str| exact_core_plan::any_command(plan, |name, _| name == wanted);
    let listens = |kind: NodeType| {
        exact_core_plan::native_tables::listeners(plan, Selectionchange)
            .any(|(_, node)| node.node_type == kind as u8)
    };
    let text_ranges = plan.uses_text_ranges();
    s.replace_text = s.field && (command("setRangeText") || command("format") || text_ranges);
    s.textarea_input = s.textarea && selection::textarea_input(plan);
    s.field_selection = s.field
        && (text_ranges
            || command("setSelectionRange")
            || listens(NodeType::TextInput)
            || (command("setRangeText") && plan.takes_event_record(Input, 1)));
    s.document_selection =
        s.text_selection && (command("removeAllRanges") || listens(NodeType::Text));
    // A shaped label takes a selection without `user-select`.
    s.label_selection = s.tier2 && command("removeAllRanges");
    let selection_input = s.textarea_input || s.field_selection || s.document_selection;
    s.workspace_columns = config.workspace_columns(plan).unwrap_or_default();
    s.archive_plan.mac_table = !s.workspace_columns.is_empty();
    s.workspace_activation = s.archive_plan.mac_table && s.double_clicks;
    let needs = s.requirements();
    let shown = selection_input || needs.shown || needs.input;
    s.native_events = shown;
    s.native_hints = shown
        || needs.hint
        || has_prop(PropId::NavigationHistory)
        || s.image_events.any()
        || selection::shared_native_hints(plan)
        || node_has(plan, NodeType::TextInput, PropId::Type)
        // The minimal engine does not tell the host that a text takes a press.
        || exact_core_plan::native_tables::listeners(plan, Press)
            .any(|(_, node)| node.node_type == NodeType::Text as u8)
        // The field's flags tell the host that the page has no value to write.
        || selection::field_without_value(plan);
    // The minimal engine leaves the header in the page. The other one takes it out, so its
    // controls need the toolbar.
    s.header_subtitle &= s.native_hints;
    s.archive_plan.title_segments &= s.native_hints;
    if s.native_hints && !s.nav_chrome {
        let controls = selection::headers::controls(plan);
        s.nav_chrome = controls.action || controls.search || controls.segments;
        s.header_search = s.field && controls.search;
    }

    s.captured =
        CapturedInputs::for_plan(plan, s.clock || s.dialog_commands, s.scroll, false, shown);
    let piece = match s.captured {
        Some(c) if c.clock || s.scroll || needs.input || s.dialog_commands => "inputs",
        Some(_) => "shown",
        None if s.transport => "transport",
        None => "session",
    };
    let catalogue = scene_catalogue(
        s.vectors,
        s.scene_admission,
        s.native_hints,
        s.typography,
        images,
    );

    s.route_dividers.extend(
        plan.route_splits
            .iter()
            .filter(|r| r.max_pane > r.min_pane)
            .map(|r| (r.route.0 + 1, r.width, r.min_pane, r.max_pane)),
    );
    s.archive_plan = CoreArchivePlan {
        target: macos_target_triple().to_owned(),
        deployment_target: Some(config.minimum_os.clone()),
        catalogue,
        piece: piece.to_owned(),
        gestures: s.reorder || s.swipes,
        selection_events: selection_input,
        host_requires_std: selection_input
            || needs.standard_library
            || !s.route_dividers.is_empty(),
        mac_store: config.store.then(|| "store.rs".into()),
        mac_store_sources: if config.store && config.store_sources.is_empty() {
            exact_core_plan::app_sources(plan)
        } else {
            config.store_sources.clone()
        },
        playback: exact_apple_tool::admit::Playback {
            video_seek: s.video_seeks,
            picture: s.video_picture,
            video_reports: s.video_reports,
            video_ticks: s.video_reports && handles(plan, &[EventKind::Timeupdate]),
            ..Default::default()
        },
        ..s.archive_plan
    };

    // Only a candidate for the minimal archive needs its engine links before
    // Swift selects the session constructor. Keep them for the archive build.
    if s.archive_plan.uses_no_std() {
        s.release_links = Some(s.core_links(plan));
    }
    s.no_std = s.archive_plan.uses_no_std();
    // Every selected entry must accept a WorkerSession. Companions with
    // direct engine access stay on the ordinary captured session.
    s.worker_engine = config.worker_engine
        && release
        && s.scroll
        && !s.no_std
        && (s.virtual_lists || config.workspace.is_some());
    let keys = exact_core_plan::native_tables::key_listeners(plan);
    let keyboard = s.key_capture || s.shortcuts || keys.any;
    s.editor_keys = s.field && s.key_capture || keys.editor;
    s.held_keys = s.editor_keys
        || s.keyboard_navigation
        || s.archive_plan.list_selection && (s.key_capture || keys.any);
    s.select_text = s.host_commands && command("selectText");
    let can_focus = s.select_text
        || s.replace_text
        || selection::autofocus(plan)
        || (s.host_commands
            && exact_core_plan::any_command(plan, |name, argc| name == "focus" && argc != 0));
    s.prepare_editor = keyboard && can_focus && s.field && uses_shared_editor(plan);
    // A handler can remove its editor or change the first eligible listener
    // without issuing a focus command.
    s.ordered_keys = s.worker_engine
        && (keyboard || s.focus_events && s.menus)
        && (can_focus
            || s.focus_events
            || s.held_keys
            || (s.shortcuts && (s.field || keys.any))
            || keys.multiple
            || (s.host_commands
                && exact_core_plan::any_command(plan, |name, _| {
                    matches!(name, "focus" | "blur" | "setRangeText" | "format")
                })));
    s.archive_plan.mac_split_resize =
        s.worker_engine && (!s.route_dividers.is_empty() || s.archive_plan.pane_choice);
    s.archive_plan.mac_replacements = s.worker_engine && s.replace_text;
    s.archive_plan.mac_reader = s.worker_engine && s.webview;
    s.archive_plan.worker_haptics = s.worker_engine && s.haptic_commands;

    s.opening_cover = s.worker_engine
        && s.viewport
        && exact_core_plan::native_tables::opening_viewport_cover(plan);
    s.image_data = images && exact_apple_tool::build::uses_image_data(plan);
    if s.route_sheets {
        s.form_widths.extend(
            plan.route_form_widths
                .iter()
                .map(|s| (s.route.0 + 1, s.width)),
        );
        for (index, route) in plan.routes.iter().enumerate() {
            let first = plan
                .str(route.detents)
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .find(|word| !word.is_empty());
            if let Some(word) = first.filter(|word| exact_schema::detents::detent_word(word)) {
                s.route_heights.push((index as u32 + 1, word.to_owned()));
            }
        }
    }
    s.dock = s.menus && plan_uses_menu_placement(plan, "dock");
    s.status_items = s.menus && plan_uses_menu_placement(plan, "status");
    s.search_menu = s.menus && s.header_search && plan_uses_menu_placement(plan, "search");
    s.opening_keys = s.worker_engine && (keyboard || can_focus);
    s.navigation_scroll =
        s.nav_chrome && s.scroll && (s.viewport || has_prop(PropId::NavigationScroll));
    let command_arrow = |keys: &str| {
        let keys = keys.to_ascii_lowercase();
        let modifiers = ["meta+", "cmd+", "command+"];
        let arrow = keys.contains("arrow")
            || keys.contains(['\u{f700}', '\u{f701}', '\u{f702}', '\u{f703}']);
        arrow && modifiers.iter().any(|m| keys.contains(m))
    };
    s.menu_shortcuts = s.shortcuts
        && ((s.nav_chrome && selection::header_shortcuts(plan))
            || plan.bindings.iter().any(|b| {
                b.is_prop(PropId::AccessibilityKeyShortcuts)
                    && b.direct_text(plan).is_none_or(command_arrow)
            }));
    s.styled_measure = !s.no_std;
    s
}
