//! The Caltrain app as a host sees it: compile, bake, boot with compiled `app.rs`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn;
use exact_engine_api::{Calls, Engine, Reply, StyledPlatform, Verdict, Viewport};
use exact_library_session::bake::Evaluator;
use exact_plan::{Plan, Value};
use exact_scene::{Acknowledgement, Metrics};
use std::path::Path;

#[path = "../../projector/src/stack.rs"]
pub mod stack;

/// The app's Contract source.
pub const SOURCE: &str = include_str!("../../app.contract");

/// The root directory of the Caltrain app (`apps/caltrain`).
pub fn app_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("harness lives inside apps/caltrain")
}

/// Deterministic monospace text measurer for headless tests and hosts.
pub struct MonospacePlatform;

impl StyledPlatform for MonospacePlatform {
    fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
        let width = match r.width {
            exact_scene::text::AxisOffer::Definite(w) => w,
            exact_scene::text::AxisOffer::MinContent => 0.0,
            exact_scene::text::AxisOffer::MaxContent => f32::INFINITY,
        };
        let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
        let size = r.runs.first().map_or(16.0, |run| run.style.font_size);
        let advance = size * 0.5;
        let per_line = ((width / advance).floor() as usize).max(1);
        let (mut widest, mut lines) = (0usize, 0usize);
        for line in text.split('\n') {
            let chars = line.chars().count();
            widest = widest.max(chars.min(per_line));
            lines += chars.max(1).div_ceil(per_line);
        }
        Metrics::new(
            (advance * widest as f32).min(width),
            size * 1.25 * lines as f32,
            size * 0.75,
        )
    }
}

/// Compile the app.
pub fn compile() -> Result<Plan, contract::CompileError> {
    // By path, so a `use … from "./other.contract"` resolves (LLP 1017 P8).
    contract::compile_path(&app_dir().join("app.contract"))
}

/// Compile the app and bake its first frame from the native build-host library of `app.rs`.
pub fn build() -> Result<Plan, Box<dyn std::error::Error>> {
    let plan = compile()?;
    let entries = contract::snapshot::entries(app_dir())?;
    contract::snapshot::bake_app_code(app_dir(), &entries, plan).map_err(Into::into)
}

/// Default headless host inputs for Caltrain (`390×844` mobile viewport).
pub fn host_inputs() -> HostInputs {
    HostInputs {
        viewport: Viewport {
            width: 390.0,
            height: 844.0,
            font: 16.0,
        },
        platform: Box::new(MonospacePlatform),
        column: StyleColumn::Web,
    }
}

/// Open a fresh evaluator backed by the native build-host library of `apps/caltrain/app.rs`.
pub fn app_evaluator(plan: &Plan) -> Result<Evaluator, String> {
    let root = app_dir()
        .parent()
        .and_then(Path::parent)
        .expect("apps/caltrain lives under workspace root");
    let plans = contract::app_code_plans(app_dir(), Some(plan), None)?;
    let built = exact_library_build::build_host_libraries(app_dir(), root, Some(&plans))?;
    let mut entries = Vec::with_capacity(built.len());
    for lib in &built {
        entries.push(exact_library_session::load_dynamic_entry_named(
            &lib.library,
            lib.language.entry_symbol(),
        )?);
    }
    Evaluator::new_all(&entries, plan).map_err(|e| e.to_string())
}

/// Answer all outstanding app calls using `answer` until the engine asks for nothing more.
pub fn drain_calls_with(
    engine: &mut CoreEngine,
    mut answer: impl FnMut(&str, &[Value]) -> Reply,
) -> usize {
    let mut asked = 0;
    loop {
        let calls = engine.take_calls();
        if calls.is_empty() {
            return asked;
        }
        asked += calls.len();
        for call in calls {
            let args = match Value::from_bytes(&call.args) {
                Ok(Value::List(args)) => args.to_vec(),
                _ => Vec::new(),
            };
            let reply = answer(&call.source, &args);
            let verdict = engine.deliver(&call.capability, reply);
            debug_assert!(
                matches!(verdict, Verdict::Accepted | Verdict::Cancelled),
                "unexpected deliver verdict: {verdict:?}"
            );
        }
        let _ = engine.run();
    }
}

/// Answer all outstanding app calls using compiled `apps/caltrain/app.rs`.
pub fn drain_calls(engine: &mut CoreEngine, evaluator: &mut Evaluator) -> usize {
    drain_calls_with(engine, |source, args| {
        match evaluator.evaluate(source, args) {
            Ok(value) => Reply::Called(Ok(value.to_bytes())),
            Err(error) => Reply::Called(Err(exact_engine_api::CallFailure::new(
                exact_engine_api::CallFailureKind::Unavailable,
                error.to_string(),
            ))),
        }
    })
}

/// Acknowledge the next pending scene revision, if any.
pub fn present(engine: &mut CoreEngine) -> Option<exact_scene::Revision> {
    let rev = engine.take_revision().ok()??;
    let verdict = engine.acknowledge(Acknowledgement {
        session: rev.header.session,
        generation: rev.header.generation,
        revision: rev.header.revision,
    });
    debug_assert_eq!(verdict, Verdict::Accepted);
    Some(rev)
}

/// Boot a [`CoreEngine`] for `plan` at `url` and answer any boot calls against compiled `app.rs`.
pub fn boot_at(plan: Plan, url: &str) -> Result<CoreEngine, String> {
    let mut evaluator = app_evaluator(&plan)?;
    let mut engine = CoreEngine::new(plan, 1, host_inputs())?;
    engine.open(url).map_err(|e| format!("{e:?}"))?;
    drain_calls(&mut engine, &mut evaluator);
    present(&mut engine);
    Ok(engine)
}

/// Boot a [`CoreEngine`] for `plan` at `"/"` against compiled `app.rs`.
pub fn boot(plan: Plan) -> Result<CoreEngine, String> {
    boot_at(plan, "/")
}
