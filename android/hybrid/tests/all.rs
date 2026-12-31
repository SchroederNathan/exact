// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#[path = "activities.rs"]
mod activities;
#[path = "app_http.rs"]
mod app_http;
#[path = "app_library.rs"]
mod app_library;
#[path = "app_library_services.rs"]
mod app_library_services;
#[path = "apps.rs"]
mod apps;
#[path = "atoms.rs"]
mod atoms;
#[path = "audio.rs"]
mod audio;
#[path = "backdrop_blur.rs"]
mod backdrop_blur;
#[path = "build_tools.rs"]
mod build_tools;
#[path = "canvas_capture.rs"]
mod canvas_capture;
#[path = "custom_fonts.rs"]
mod custom_fonts;
#[cfg(all(exact_local_calls, feature = "data-actor"))]
#[path = "data_actor.rs"]
mod data_actor;
#[path = "date_picker.rs"]
mod date_picker;
#[path = "deadlines.rs"]
mod deadlines;
#[path = "defect_pointer_occlusion.rs"]
mod defect_pointer_occlusion;
#[path = "dials.rs"]
mod dials;
#[path = "disclosure.rs"]
mod disclosure;
#[path = "event_streams.rs"]
mod event_streams;
#[path = "field_decorations.rs"]
mod field_decorations;
#[path = "field_sizing.rs"]
mod field_sizing;
#[path = "fields_1246.rs"]
mod fields_1246;
#[path = "file_picker.rs"]
mod file_picker;
#[path = "frame_counts.rs"]
mod frame_counts;
#[path = "gradients.rs"]
mod gradients;
#[path = "http_transport.rs"]
mod http_transport;
#[path = "ibex_carrier.rs"]
mod ibex_carrier;
#[path = "image_events.rs"]
mod image_events;
#[path = "image_placeholder.rs"]
mod image_placeholder;
#[path = "key_surfaces.rs"]
mod key_surfaces;
#[path = "keyboard_dismissal.rs"]
mod keyboard_dismissal;
#[path = "markdown_field.rs"]
mod markdown_field;
#[path = "motion_positions.rs"]
mod motion_positions;
#[path = "motion_results.rs"]
mod motion_results;
#[path = "page.rs"]
mod page;
#[path = "pull_refresh.rs"]
mod pull_refresh;
#[path = "regressions_1241.rs"]
mod regressions_1241;
#[path = "route_header.rs"]
mod route_header;
#[path = "select_picker.rs"]
mod select_picker;
#[path = "shortcuts.rs"]
mod shortcuts;
#[path = "slider.rs"]
mod slider;
#[path = "symbols.rs"]
mod symbols;
#[path = "tab_bar.rs"]
mod tab_bar;
#[path = "text_fit.rs"]
mod text_fit;
#[path = "text_selection.rs"]
mod text_selection;
#[path = "tier2_text.rs"]
mod tier2_text;
#[path = "toggles.rs"]
mod toggles;
#[path = "transforms_href.rs"]
mod transforms_href;
#[path = "video.rs"]
mod video;
#[path = "wall_clock.rs"]
mod wall_clock;
