//! A plan's first frame at build: baked with its data, checked and linted.

use super::*;

/// Boot the plan once against `data` and write eligible resource boot values
/// into the plan as compiled data. The result still validates and its bytes
/// are a pure function of (source, data).
pub fn bake<D: DataSource>(plan: Plan, data: D) -> Result<Plan, BakeError> {
    bake_with_warnings(plan, data).map(|(plan, _)| plan)
}

/// Boot the plan once against `data` to bake a subset of resources while leaving unselected
/// resources at their placeholders (skipping layout-lint verdicts that could rest on placeholders).
pub fn bake_selected<D: DataSource>(plan: Plan, data: D) -> Result<Plan, BakeError> {
    bake_inner(plan, data, false).map(|(plan, _)| plan)
}

/// Bake the first frame and retain warnings about calls deferred until launch.
pub fn bake_with_warnings<D: DataSource>(
    plan: Plan,
    data: D,
) -> Result<(Plan, Vec<String>), BakeError> {
    bake_inner(plan, data, true)
}

fn bake_inner<D: DataSource>(
    mut plan: Plan,
    data: D,
    answered: bool,
) -> Result<(Plan, Vec<String>), BakeError> {
    // The manifest names the app. An unnamed stand-in source preserves it;
    // Runner::boot refuses a nonempty source identity that disagrees.
    if plan.app_id.is_empty() {
        plan.app_id = data.app_id().to_string();
    }
    let runner = first_frame(&plan, data, answered)?;
    let sources = runner.resource_sources();
    plan.clear_account_initials(sources);
    let mut b = PlanBuilder::from_plan(plan);
    let pending: Vec<String> = runner.pending();
    let dated = runner.resources_reading_clock();
    // The window supplies geometry at launch, when list and page arguments also become known.
    let plan = runner.plan();
    for (i, row) in plan.resources.iter().enumerate() {
        if matches!(plan.str(row.source), "exactGeometry" | "exactNativeChain")
            || plan.is_split_viewport(row.ty)
            || sources.get(i).is_some_and(|source| source.account_scoped())
            || !row.each.is_empty()
            || plan.pagination(ResourcesId(i as u32)).is_some()
        {
            continue;
        }
        let name = plan.str(row.name).to_string();
        // A resource that observed secrets or external storage is the device's to answer,
        // not the build's (LLP 1018 D4): the bake's store is empty by
        // construction, so what is compiled for it is the empty-store answer
        // — the fresh install's first frame, never a developer's session —
        // and the row says so (`reader`, LLP 1027 D4),
        // so the host treats that value as a placeholder: a kept answer
        // from the device beats it, and a data source not ready at boot is
        // asked again at `data_ready`.
        if runner.resource_reads_store(&name) {
            b.set_resource_reader(ResourcesId(i as u32), true);
        }
        // @ref LLP 1048.003 D6 — a source that answers later at build shows
        // its placeholder there; that is not its answer, so a launch asks it.
        // @ref LLP 1054.000.002 D4 — nor is any placeholder, even one shown
        // without a ticket (a source not ready).
        // @ref LLP 1069.005 D2 — nor is an answer that drew randomness: its
        // value would be one draw every install shares.
        // @ref LLP 1027.000.000 D2 — nor is an answer asked at the bake's
        // date, which is unknown (zero): a launch would show it as the
        // device's, as a fresh install's "edited 20743d ago".
        if pending.contains(&name)
            || runner.resource_is_placeholder(&name)
            || runner.resource_draws_entropy(&name)
            || dated.get(i) == Some(&true)
        {
            continue;
        }
        if let Some(v) = runner.resource(&name) {
            b.set_resource_initial(ResourcesId(i as u32), v);
            // @ref LLP 1038 D5 — the compiled value is keyed by evaluated arguments.
            b.set_resource_initial_args(
                ResourcesId(i as u32),
                runner.resource_args(&name).expect("settled resource"),
            );
        }
    }
    b.finish()
        .map(|plan| (plan, runner.bake_warnings().to_vec()))
        .map_err(|e| BakeError::Runner(BakeRunError::Plan(e)))
}

/// The bake's refusals for a build that does not bake — the web's JS target (LLP 1071), whose
/// page asks its data module after it boots: the same shape checks and the same layout lint,
/// at the same point, so the web loop fails where a native bake would. The frame linted is
/// the one that page shows first — every app source not yet answering, each resource at its
/// placeholder. What only an answer shows is the native bake's alone, and a boot that needs
/// an answer to finish (an `else source()` row) is not refused here: the page's own boot
/// reports it.
pub fn check(plan: &Plan) -> Result<(), BakeError> {
    struct Unanswered;
    impl DataSource for Unanswered {
        fn ready(&self) -> bool {
            false
        }
        fn query(
            &mut self,
            source: &str,
            _: &[exact_plan::Value],
        ) -> Result<exact_plan::Value, exact_data_seam::DataError> {
            Err(exact_data_seam::DataError::Unavailable(format!(
                "{source} answers in the page, not at build"
            )))
        }
    }
    // Only the unanswered source is excused: a trap, a shape, a derive's type or anything
    // else the boot refuses fails here as a bake fails.
    match first_frame(plan, Unanswered, false) {
        Err(BakeError::Runner(BakeRunError::Data {
            error: exact_data_seam::DataError::Unavailable(_),
            ..
        }))
        | Ok(_) => Ok(()),
        Err(refused) => Err(refused),
    }
}

/// The checks every build runs before it uses a plan, ending at the first
/// frame laid out and linted: the settled session, booted on `data`, for the bake.
/// `answered` is false for [`check`]'s frame, whose placeholders say
/// nothing about the content a layout verdict may rest on.
fn first_frame<D: DataSource>(
    plan: &Plan,
    data: D,
    answered: bool,
) -> Result<bake::BakedSession, BakeError> {
    use exact_plan_analysis::{delivery, page, transport, viewport};
    fact_shape(
        plan,
        exact_plan_analysis::midi::SOURCE,
        exact_plan_analysis::midi::FIELDS,
        "bake-midi-field",
    )?;
    midi::shape(plan)?;
    fact_shape(
        plan,
        "exactActivities",
        exact_plan_analysis::activity::FIELDS,
        "bake-activities-field",
    )?;
    activities::shape(plan)?;
    fact_shape(
        plan,
        delivery::SOURCE,
        &delivery::FIELDS,
        "bake-delivery-field",
    )?;
    fact_shape(
        plan,
        viewport::SOURCE,
        viewport::FIELDS,
        "bake-viewport-field",
    )?;
    fact_shape(plan, page::SOURCE, page::FIELDS, "bake-page-field")?;
    fact_shape(
        plan,
        transport::SOURCE,
        transport::FIELDS,
        "bake-transport-field",
    )?;
    surface::shape(plan)?;
    let mut runner = bake::BakedSession::boot(plan.clone(), data, bake::BootOptions::default())?;
    // A binding that traps on the baked answers fails the build, where runtime
    // would unset its row and go on (LLP 1017.003 D3).
    if let Some(line) = runner.journal().find(|l| l.contains(" trapped Trap(")) {
        let site = line
            .split("(site ")
            .nth(1)
            .and_then(|s| s.split(')').next());
        return Err(BakeError::Lint {
            id: "bake-binding-trap",
            message: line.to_string(),
            site: site.and_then(|s| s.parse().ok()).map(exact_plan::NodesId),
        });
    }
    lint(&mut runner, answered)?;
    Ok(runner)
}

/// The runner's own sources (LLP 1030 D7 delivery; LLP 1039 D1 viewport;
/// LLP 1069.000 D2 page) are answered by the runner, not by the data crate,
/// so the fields each can fill are a closed set — a declared field it does
/// not know would refuse every boot on every device, which is a build-time
/// refusal here instead, naming the field.
fn fact_shape(
    plan: &Plan,
    source: &str,
    fields: &[&str],
    id: &'static str,
) -> Result<(), BakeError> {
    for row in plan.resources.iter() {
        if plan.str(row.source) != source {
            continue;
        }
        let name = plan.str(row.name);
        let ty = plan.type_(row.ty);
        if (source == exact_plan_analysis::viewport::SOURCE && plan.is_split_viewport(row.ty))
            || (source == exact_plan::page::SOURCE && name == exact_plan::page::KEYBOARD)
        {
            continue;
        }
        if ty.kind != exact_plan::TypeKind::Record {
            return Err(BakeError::Lint {
                site: None,
                id,
                message: format!(
                    "`resource {name} = {source}()` must be `as shape` a record of {}",
                    fields.join(", ")
                ),
            });
        }
        for f in ty.fields.iter() {
            let field = plan.str(plan.field(f).name);
            if !fields.contains(&field) {
                return Err(BakeError::Lint {
                    site: None,
                    id,
                    message: format!(
                        "`{name}` declares `{field}`, which {source} does not answer; it answers {}",
                        fields.join(", ")
                    ),
                });
            }
            fact_enums::check(plan, source, field, plan.field(f).ty, id)?;
        }
    }
    Ok(())
}

/// The layout lint (LLP 1017 P1d): the compiler cannot see layout, bake can.
/// The first frame is laid out at [`LINT_VIEWPORT`] on the monospace
/// measurer, and two invalid forms are refused with the
/// node's name: a `scroll` that is exactly as tall as its children with
/// nothing bounding it (it grows, and never scrolls), and a
/// pressable with zero area (nothing can press it). A pressable
/// holding an image or a canvas is exempt: their size is the host's.
/// A pressable hidden by `display: none` on itself or an ancestor is skipped.
///
/// Unanswered (`answered` false, [`check`]), a verdict that could rest on a
/// placeholder is not given: an empty list's `scroll`, or a button whose
/// label is a resource's empty zero. A zero-area pressable is still refused
/// if its own `width` or `height` is explicitly zero.
fn lint(runner: &mut bake::BakedSession, answered: bool) -> Result<(), BakeError> {
    lint_at(runner, LINT_VIEWPORT, answered)
}
