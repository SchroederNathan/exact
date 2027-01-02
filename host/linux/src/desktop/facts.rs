use super::*;

/// `MOTION` is for an app whose boxes move.
pub fn run_facts<const MOTION: bool>(provider: api::Provider) -> Result<(), String> {
    let Some((bundle, dev, entry)) = package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.decode(|data| api::delivery::decode_for::<MOTION>(data, provider))?;
    if dev && !app.dev {
        return Err("wrong Linux launch mode".into());
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    #[cfg(all(feature = "commands", feature = "wall-clock"))]
    if provider.still() == api::Provider::TimedCommands {
        return windows::run::<MOTION, _>(app, plan, entry, dev, |_| Ok(()));
    }
    let catalogue = vector::decode(&app)?;
    resource_window(app, plan, entry, dev, catalogue, ())
}

pub(super) fn resource_window(
    app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    catalogue: vector::Catalogue,
    calls: impl crate::Calls + Send + 'static,
) -> Result<(), String> {
    let settings = settings::open(&plan, || data_dir(&app));
    let before_unload = Rc::new(Cell::new(api::before_unload(&plan)));
    let installed = api::delivery::installed(&app).map(|v| v.facts());
    #[cfg(feature = "surfaces")]
    let surfaces = surface::App::new(&app);
    let window = Options {
        entry,
        dev,
        ..Options::of(&plan)
    }
    .returning(&plan, || data_dir(&app));
    show(
        app,
        plan,
        catalogue,
        calls,
        installed,
        Options {
            settings,
            before_unload,
            #[cfg(feature = "surfaces")]
            surfaces,
            ..window
        },
    )
}

pub(super) fn show(
    app: api::App,
    plan: exact_plan::Plan,
    catalogue: vector::Catalogue,
    calls: impl crate::Calls + Send + 'static,
    installed: Option<exact_core_plan::host_facts::DeliveryFacts>,
    options: Options,
) -> Result<(), String> {
    let mut options = options.linked_motion(&plan);
    options.hint_delays = app.hint_delays;
    let reorder = options.reorder;
    window(app.name, options, move |font, channels| {
        worker::work_session::<LINKED_MOTION, _>(
            plan,
            reorder,
            (calls, ()),
            catalogue,
            app.images,
            font,
            channels,
            installed,
            #[cfg(feature = "activities")]
            None,
        )
    })
}
