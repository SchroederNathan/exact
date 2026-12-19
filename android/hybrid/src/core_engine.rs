//! Incremental core session for Android products and hostless tests.
use exact_core_engine::HostInputs;
use exact_core_plan::StyleColumn;
use exact_engine_api::{StyledPlatform, Viewport};
use exact_plan::Plan;

// Generated animation names are static alloc::borrow::Cow values.
#[cfg(all(exact_core_product, exact_android_keyframes))]
extern crate alloc;

#[cfg(exact_core_product)]
const LINKS: exact_core_plan::Links = include!(env!("EXACT_CORE_LINKS"));

#[cfg(all(exact_native, exact_core_product))]
pub(crate) const SNAP: bool = matches!(LINKS.native, Some(tables) if tables.snap.is_some());
#[cfg(all(exact_native, not(exact_core_product)))]
pub(crate) const SNAP: bool = true;

#[cfg(exact_core_product)]
pub(crate) type CoreEngine = exact_core_engine::CoreEngine<
    { LINKS.data.is_some() },
    { exact_core_engine::edits(&LINKS) },
    { exact_core_engine::routes(&LINKS) },
    { LINKS.selection() },
>;

#[cfg(not(exact_core_product))]
pub(crate) type CoreEngine = exact_core_engine::CoreEngine;

/// Fail closed (`P13`) when a non-product build lacks the dynamic-colour or colour-scope
/// feature flags required by `plan`.
#[cfg(not(exact_core_product))]
pub fn check_colour_boot_admission(
    plan: &Plan,
    has_dynamic_colours: bool,
    has_colour_scopes: bool,
) -> Result<(), String> {
    if !has_dynamic_colours && exact_core_link::plan_uses_colour_roles(plan) {
        return Err(
            "plan uses semantic colour roles or accent-color, which requires --cfg exact_dynamic_colours on android/hybrid"
                .into(),
        );
    }
    if !has_colour_scopes
        && (exact_core_link::plan_uses_accent_color(plan)
            || exact_core_link::plan_uses_color_scheme(plan))
    {
        return Err(
            "plan uses accent-color or color-scheme scopes, which requires --cfg exact_native --cfg exact_scene_admission on android/hybrid"
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn boot_with_plan(
    bytes: &[u8],
    session_id: u64,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
) -> Result<(CoreEngine, Plan), String> {
    #[cfg(exact_core_product)]
    let decode = Plan::decode_product::<{ LINKS.admitted_tables_mask() }, { LINKS.paged_code() }>;
    #[cfg(not(exact_core_product))]
    let decode = Plan::decode;
    let plan = decode(bytes).map_err(|e| e.to_string())?;
    let engine = from_plan(&plan, session_id, platform, viewport)?;
    Ok((engine, plan))
}

fn from_plan(
    plan: &Plan,
    session_id: u64,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
) -> Result<CoreEngine, String> {
    #[cfg(not(exact_core_product))]
    {
        // Product links check the selected presenters at link time.
        macro_rules! require {
            ($($enabled:meta => $uses:path, $message:literal;)+) => {
                $(
                    #[cfg(not($enabled))]
                    if $uses(plan) {
                        return Err($message.into());
                    }
                )+
            };
        }
        require! {
            exact_android_open_url => exact_core_plan::open_url_required,
                "Android openURL requires --cfg exact_android_open_url";
            exact_canvas_images => exact_core_link::plan_uses_images,
                "plan uses node.Image, which requires --cfg exact_canvas_images on android/hybrid";
            exact_native => exact_core_link::plan_uses_image_events,
                "Android image handlers require --cfg exact_native";
            all(exact_native, exact_field_sizing) => exact_core_link::plan_uses_growing_textarea,
                "Android field-sizing=\"content\" requires --cfg exact_native --cfg exact_field_sizing";
            exact_video => exact_core_link::plan_uses_video,
                "plan uses node.Video, which requires --cfg exact_video on android/hybrid";
            any(not(target_os = "android"), all(exact_native, exact_dialogs, exact_route_sheets))
                => exact_core_link::plan_uses_route_sheets,
                "Android modal routes require the selected sheet presenter";
            all(exact_native, exact_date_input) => exact_core_plan::needs_date_picker,
                "date inputs require --cfg exact_native --cfg exact_date_input";
            exact_dialogs => exact_core_link::plan_uses_dialogs,
                "plan uses native dialogs, which requires --cfg exact_native --cfg exact_dialogs on android/hybrid";
            exact_vectors => exact_core_link::plan_uses_vectors,
                "inline SVG requires --cfg exact_vectors on Android";
        }
        if exact_core_plan::any_command(plan, |name, n| match name {
            "focus" => !cfg!(exact_field_commands) || n != 1,
            "blur" => !cfg!(exact_field_commands) || n != 0,
            _ => false,
        }) {
            return Err("Use focus(id) and blur() with --cfg exact_field_commands".into());
        }
        #[cfg(exact_vectors)]
        if exact_core_link::plan_uses_vectors(plan) {
            let (_, paths) = exact_vector::bake_android(plan)?;
            if paths && !cfg!(exact_bound_path) {
                return Err("Android bound path data requires --cfg exact_bound_path".into());
            }
        }
        require! {
            exact_android_reveals => exact_core_plan::element_reveal_required,
                "Android element scrolling requires the reveal presenter";
            exact_list_reveals => exact_core_plan::list_seek_required,
                "Android keyed scrollIntoView requires --cfg exact_list_reveals";
            all(exact_native, exact_android_keyframes) => exact_core_link::plan_uses_android_keyframes,
                "Android keyframe animations require the selected canvas presenter";
            all(exact_native, exact_layout_motion) => exact_core_plan::presentation::uses_layout_motion,
                "Android layout, translate or opacity transitions require the canvas motion presenter";
            all(exact_native, exact_transforms) => exact_core_link::plan_uses_android_transforms,
                "Android transforms require --cfg exact_native --cfg exact_transforms";
            all(exact_native, exact_android_shadows) => exact_core_link::plan_uses_box_shadow,
                "Android box shadows require --cfg exact_native --cfg exact_android_shadows";
            exact_android_border_patterns => exact_core_link::plan_uses_border_patterns,
                "Android patterned borders require --cfg exact_android_border_patterns";
            all(exact_native, exact_android_press) => exact_core_link::plan_uses_press_feedback,
                "Android press styles require the press feedback presenter";
            all(exact_native, exact_android_selection) => exact_core_plan::uses_selection_group,
                "Android selectable text requires the selection presenter";
            all(exact_native, exact_gradients) => exact_core_link::plan_uses_gradient,
                "Android linear backgrounds require --cfg exact_native --cfg exact_gradients";
            all(exact_native, exact_hrefs) => exact_core_link::plan_uses_hrefs,
                "Android external links require --cfg exact_native --cfg exact_hrefs";
        }
        check_colour_boot_admission(
            plan,
            cfg!(exact_dynamic_colours),
            cfg!(all(exact_native, exact_scene_admission)),
        )?;
        require! {
            all(exact_native, exact_native_views) => exact_core_link::plan_uses_native_views,
                "plan uses node.NativeView, which requires --cfg exact_native --cfg exact_native_views on android/hybrid";
        }
    }
    #[cfg(not(exact_local_calls))]
    if plan
        .modules
        .iter()
        .any(|row| plan.str(row.package).starts_with("local/"))
    {
        return Err("Android app-owned operations require exact_local_calls".into());
    }
    let host = HostInputs {
        viewport,
        platform,
        column: StyleColumn::Web,
    };
    #[cfg(exact_core_product)]
    let mut engine = CoreEngine::product(plan.clone(), session_id, host, LINKS)?;
    #[cfg(not(exact_core_product))]
    let mut engine = {
        let mut links = exact_core_link::dynamic(host.column)
            .with_clipboard_writer(cfg!(feature = "clipboard-writer"))
            .with_wakelock(cfg!(exact_wakelock));
        links.property_mask =
            links.property_mask & !exact_core_plan::TABS | exact_core_plan::tabs(plan);
        CoreEngine::selected(plan.clone(), session_id, host, links)?
    };
    #[cfg(all(exact_native, not(exact_android_refresh)))]
    if engine.uses_refresh() {
        return Err("Android pull-to-refresh requires the refresh presenter".into());
    }
    #[cfg(all(exact_native, exact_android_placement))]
    engine.set_list_placement(true, 0.);
    engine.set_native_button_sizing(true);
    engine.set_portable_symbols(true);
    engine.set_drawn_bars(true);
    engine.set_back_to_first_tab(cfg!(feature = "back-to-first-tab"));
    if exact_core_plan::back_guards_required(plan) {
        engine.select_back_guards()?;
    }
    #[cfg(exact_native)]
    {
        engine.install_field_policy();
        engine.install_field_submit();
    }
    #[cfg(all(exact_native, exact_native_views))]
    {
        engine.install_key_receiver();
        engine.install_hover_receiver();
    }
    Ok(engine)
}

/// Share `app.plan()` across multiple Android Activities in one process (`LLP 1212.003` D3).
pub(crate) fn boot_in_app(
    app: std::sync::Arc<exact_core_engine::ExactApp>,
    session_id: u64,
    is_primary: bool,
    rooted: bool,
    platform: Box<dyn StyledPlatform>,
    viewport: Viewport,
    wake: impl Fn() + Send + Sync + 'static,
) -> Result<CoreEngine, String> {
    let mut engine = from_plan(app.plan(), session_id, platform, viewport)?;
    engine.set_rooted(rooted);
    engine.attach_app(app, is_primary, wake);
    Ok(engine)
}

#[cfg(feature = "ibex-carrier")]
pub(crate) fn open_ibc_carrier(
    engine: &CoreEngine,
    ibc: Option<Vec<u8>>,
) -> Result<Option<exact_core_engine::ibex_carrier::IbexAppCarrier>, String> {
    let needs_ibc = exact_core_plan::has_app_sources(engine.plan());
    match ibc {
        Some(bytes) if bytes.is_empty() => Err("empty app.ibc bytecode is not allowed".into()),
        Some(bytes) => Ok(Some(
            engine
                .open_ibex_carrier(bytes, exact_js_api::EngineConfig::default())
                .map_err(|e| format!("open_ibex_carrier: {e}"))?,
        )),
        None if needs_ibc => {
            Err("plan declares app sources but app.ibc bytecode was not provided".into())
        }
        None => Ok(None),
    }
}

#[cfg(not(feature = "ibex-carrier"))]
pub(crate) fn refuse_unlinked_ibc(engine: &CoreEngine, ibc: Option<Vec<u8>>) -> Result<(), String> {
    if ibc.is_some() {
        return Err("app.ibc requires exact-android built with --features ibex-carrier".into());
    }
    if exact_core_plan::has_app_sources(engine.plan()) {
        return Err(
            "plan declares app sources and requires exact-android built with --features ibex-carrier"
                .into(),
        );
    }
    Ok(())
}

#[cfg(all(feature = "ibex-carrier", not(exact_local_calls)))]
pub(crate) fn pump_loader_with_ibex<T: exact_loader::Transport>(
    engine: &mut CoreEngine,
    loader: &mut exact_loader::Loader<<CoreEngine as exact_engine_api::Engine>::Capability>,
    transport: &mut T,
    ibex: &mut Option<exact_core_engine::ibex_carrier::IbexAppCarrier>,
    now_ms: u64,
) {
    const MAX_PUMP_ROUNDS: usize = 16;
    for round in 0..MAX_PUMP_ROUNDS {
        let _ = engine.sync_auth_fence();
        let _ = loader.pump(engine, transport, now_ms);
        let progressed = ibex.as_mut().is_some_and(|carrier| {
            let (verdicts, fenced) =
                exact_core_engine::ibex_carrier::drive_ibex_calls_with_fence(engine, carrier);
            !verdicts.is_empty() || fenced
        });
        if !progressed {
            break;
        }
        if round + 1 == MAX_PUMP_ROUNDS {
            let _ = engine.sync_auth_fence();
            let _ = loader.pump(engine, transport, now_ms);
        }
    }
}
