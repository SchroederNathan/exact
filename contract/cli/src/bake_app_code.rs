//! First-frame baking backed by the native build-host library of compiled app code (`app.rs`,
//! `app.c`, `app.swift`) (LLP 1279).

use crate::{snapshot, BakeError as PlanBakeError, DataSource, Plan};
use exact_data_seam::{DataError, Value};
use exact_library_build::{build_host_libraries, Host};
use exact_library_session::{
    bake::{check_clock_reads, BakeError, Evaluator},
    load_dynamic_entry_named,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

struct AppCodeDataSource<'a> {
    app_id: String,
    plan: &'a Plan,
    evaluator: Evaluator,
    answers: BTreeMap<(String, Vec<u8>), Value>,
    error: Option<BakeError>,
    allow_http_defer: bool,
}

impl<'a> AppCodeDataSource<'a> {
    fn new(app_id: String, plan: &'a Plan, evaluator: Evaluator, allow_http_defer: bool) -> Self {
        Self {
            app_id,
            plan,
            evaluator,
            answers: BTreeMap::new(),
            error: None,
            allow_http_defer,
        }
    }

    fn finish(self) -> Result<(), BakeError> {
        if let Some(err) = self.error {
            return Err(err);
        }
        self.evaluator.finish()
    }
}

impl DataSource for AppCodeDataSource<'_> {
    fn app_id(&self) -> &str {
        &self.app_id
    }

    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        if let Some(err) = &self.error {
            return Err(DataError::Unavailable(err.to_string()));
        }
        if !self.evaluator.offers(source) {
            return Err(DataError::UnknownSource(source.to_owned()));
        }
        let key = (source.to_owned(), Value::list(args.to_vec()).to_bytes());
        if let Some(cached) = self.answers.get(&key) {
            return Ok(cached.clone());
        }
        let result = self.evaluator.evaluate(source, args);
        match result {
            Ok(value) => {
                if let Some(sig) = self
                    .plan
                    .sources
                    .iter()
                    .find(|row| self.plan.str(row.name) == source)
                {
                    if !value.conforms(self.plan, sig.ty) {
                        let msg = exact_plan::mismatch(self.plan, &value, sig.ty);
                        let err = BakeError::Failed {
                            source: source.to_owned(),
                            code: Some("E_TYPE".into()),
                            message: msg.clone(),
                        };
                        self.error = Some(err);
                        return Err(DataError::Interface(msg));
                    }
                }
                self.answers.insert(key, value.clone());
                Ok(value)
            }
            Err(BakeError::SendRequest { .. }) if self.allow_http_defer => Err(
                DataError::Unavailable(format!("{source} sends HTTP and runs on the device")),
            ),
            Err(err) => {
                let msg = err.to_string();
                self.error = Some(err);
                Err(DataError::Interface(msg))
            }
        }
    }
}

fn sdk_root() -> PathBuf {
    let sdk = crate::root::sdk_root();
    if sdk.join("app-library/sdk/Cargo.toml").is_file() {
        return sdk.canonicalize().unwrap_or_else(|_| sdk.to_path_buf());
    }
    crate::root::checkout()
}

fn load_app_code(
    app: &Path,
    plan: &Plan,
) -> Result<(Vec<exact_library_session::DynamicEntry>, String), String> {
    let langs = exact_library_build::detect_all_for(app, Host::Hostless)?;
    if langs.is_empty() {
        return Err(format!("no compiled app code file in {}", app.display()));
    }
    let plans = if langs.iter().any(|(l, _)| l.needs_plans()) {
        Some(crate::app_code_plans(app, Some(plan), None)?)
    } else {
        None
    };
    let root = sdk_root();
    let built_all = build_host_libraries(app, &root, plans.as_ref())?;
    let mut entries = Vec::with_capacity(built_all.len());
    for built in &built_all {
        check_clock_reads(built.language.id(), app, &built.files).map_err(|e| e.to_string())?;
        entries.push(load_dynamic_entry_named(
            &built.library,
            built.language.entry_symbol(),
        )?);
    }
    let app_id = if !plan.app_id.is_empty() {
        plan.app_id.clone()
    } else {
        crate::Manifest::read(app)
            .ok()
            .and_then(|m| m.json["app"]["id"].as_str().map(str::to_owned))
            .unwrap_or_default()
    };
    Ok((entries, app_id))
}

/// Bakes `plan`'s first frame against the native library compiled from `app`'s compiled app code
/// on the build machine. Refuses sources that send HTTP requests, read the native clock, or keep
/// state between calls; Contract clock resources (`exactTime()`, `performanceNow()`) remain
/// unbaked as in [`crate::bake`].
pub fn bake_app_code(app: &Path, plan: Plan) -> Result<Plan, String> {
    let (entries, app_id) = load_app_code(app, &plan)?;
    let evaluator = Evaluator::new_all(&entries, &plan).map_err(|e| e.to_string())?;
    let mut data = AppCodeDataSource::new(app_id, &plan, evaluator, false);
    let baked = bake_with_ref_source(plan.clone(), &mut data)?;
    data.finish().map_err(|e| e.to_string())?;
    Ok(baked)
}

/// Bakes `plan`'s first frame and checks every widget refresh in `entries` against the native
/// library compiled from `app`'s compiled app code on the build machine.
pub fn bake_app_code_with_entries(
    app: &Path,
    entries: &BTreeMap<String, snapshot::Entry>,
    plan: Plan,
) -> Result<Plan, String> {
    let (dyn_entries, app_id) = load_app_code(app, &plan)?;
    for (kind, widget_entry) in entries {
        if widget_entry.plan.snapshot_refresh.is_none()
            || snapshot::names_value(&plan, widget_entry)
        {
            continue;
        }
        let mut refresh_data = AppCodeDataSource::new(
            app_id.clone(),
            &widget_entry.plan,
            Evaluator::new_all(&dyn_entries, &widget_entry.plan).map_err(|e| e.to_string())?,
            true,
        );
        let one = BTreeMap::from([(kind.clone(), widget_entry.clone())]);
        snapshot::check_refreshes(&one, &mut refresh_data)?;
        refresh_data.finish().map_err(|e| e.to_string())?;
    }
    let evaluator = Evaluator::new_all(&dyn_entries, &plan).map_err(|e| e.to_string())?;
    let mut data = AppCodeDataSource::new(app_id, &plan, evaluator, false);
    let baked = bake_with_ref_source(plan.clone(), &mut data)?;
    data.finish().map_err(|e| e.to_string())?;
    Ok(baked)
}

fn bake_with_ref_source(plan: Plan, data: &mut AppCodeDataSource<'_>) -> Result<Plan, String> {
    struct RefSource<'a, 'b>(&'a mut AppCodeDataSource<'b>);
    impl DataSource for RefSource<'_, '_> {
        fn app_id(&self) -> &str {
            self.0.app_id()
        }
        fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
            self.0.query(source, args)
        }
    }
    let res = crate::bake(plan, RefSource(data));
    if let Some(err) = &data.error {
        return Err(err.to_string());
    }
    res.map_err(format_plan_bake_error)
}

fn format_plan_bake_error(err: PlanBakeError) -> String {
    format!("{err:?}")
}

#[cfg(test)]
mod tests {
    use super::bake_app_code;
    use std::fs;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bakes_first_frame_from_native_app_rs_and_skips_clock_resources() {
        let dir = TempDir(std::env::temp_dir().join(format!(
            "exact-contract-bake-app-code-{}",
            std::process::id()
        )));
        let _ = fs::remove_dir_all(&dir.0);
        fs::create_dir_all(&dir.0).unwrap();
        let app = dir.0.as_path();

        fs::write(
            app.join("app.json"),
            r#"{"app":{"id":"org.example.firstframe","name":"FirstFrame"}}"#,
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"type Clock = { epochAtZero: number }
component App:
  resource clock = exactTime() as shape Clock
  resource greeting = greeting() as shape string
  resource live = stamped(clock.epochAtZero) when clock.epochAtZero > 0 as shape string
  view:
    column:
      text greeting
      text live
"#,
        )
        .unwrap();
        fs::write(
            app.join("app.rs"),
            r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: greeting, stamped);
impl App {
    async fn greeting(&self) -> Result<String, Error> {
        Ok("baked first frame".into())
    }
    async fn stamped(&self, at: f64) -> Result<String, Error> {
        Ok(format!("at-{at}"))
    }
}
"#,
        )
        .unwrap();

        let plan = crate::compile_path(&app.join("app.contract")).unwrap();
        let baked = bake_app_code(app, plan).unwrap();
        let greeting = baked
            .resources
            .iter()
            .find(|r| baked.str(r.name) == "greeting")
            .unwrap();
        assert!(greeting.initial.len > 0, "pure resource must be baked");
        assert_eq!(
            exact_plan::Value::from_bytes(baked.bytes(greeting.initial)).unwrap(),
            exact_plan::Value::str("baked first frame")
        );
        let live = baked
            .resources
            .iter()
            .find(|r| baked.str(r.name) == "live")
            .unwrap();
        assert_eq!(
            live.initial.len, 0,
            "exactTime() resource must stay unbaked"
        );
    }
}
