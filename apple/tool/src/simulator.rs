use crate::{build::Product, root, run, sdk_tool, strings, tool_command, Failure, Result, SUITE};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Read, Seek},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{
        mpsc::{self, Receiver},
        Mutex,
    },
    time::{Duration, Instant},
};

/// The app's entry events, its refusal line, and the system's request to confirm an open.
const EVENTS: &str = "(subsystem == \"org.exact.skeleton\" OR subsystem == \"org.exact.launch\") OR eventMessage BEGINSWITH \"Exact refused\" OR (process == \"SpringBoard\" AND eventMessage CONTAINS \"Received request to activate alertItem\")";

/// One event observed while a URL was opened.
#[derive(Debug)]
pub enum Seen {
    /// The app logged this JSON event, from this PID.
    App(Value, i32),
    /// The app logged a refusal line.
    Refusal(String),
    /// SpringBoard presented this alert before the app was called.
    SystemAlert(String),
}

/// A log stream on the simulator, started before the action it observes.
pub struct Events {
    child: Child,
    lines: Receiver<String>,
}

impl Events {
    /// Waits for the next event, bounded by a timeout that names what it waited for.
    pub fn next(&self, until: Instant, waiting_for: &str) -> Result<Seen> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| format!("no {waiting_for} was logged before the timeout"))?;
            let Ok(event) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let message = event["eventMessage"].as_str().unwrap_or_default();
            if matches!(
                event["subsystem"].as_str(),
                Some("org.exact.skeleton" | "org.exact.launch")
            ) {
                let pid = event["processID"].as_i64().unwrap_or(0) as i32;
                let value = serde_json::from_str(message)
                    .map_err(|e| format!("app event is not JSON ({e}): {message}"))?;
                return Ok(Seen::App(value, pid));
            }
            if message.starts_with("Exact refused") {
                return Ok(Seen::Refusal(message.into()));
            }
            if message.contains("alertItem") {
                return Ok(Seen::SystemAlert(message.into()));
            }
        }
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The simulator commands used by a lease must end even when CoreSimulator stalls.
pub fn simctl(args: &[&str]) -> Result<String> {
    let booting = args.starts_with(&["bootstatus"]);
    let seconds = if booting { 90 } else { 30 };
    simctl_with_limit(args, Duration::from_secs(seconds))
}

fn simctl_with_limit(args: &[&str], limit: Duration) -> Result<String> {
    let mut command = tool_command("xcrun");
    command.arg("simctl").args(args).current_dir(root());
    let stage = args.join(" ");
    let out = simctl_until(command, &stage, limit)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Failure::Internal(format!(
            "simctl {stage} refused ({}):\n{stdout}\n{stderr}",
            out.status
        )));
    }
    Ok(stdout.trim().into())
}

fn simctl_until(mut command: Command, stage: &str, limit: Duration) -> Result<Output> {
    let capture = || tempfile::tempfile().map_err(|e| format!("capture simctl {stage}: {e}"));
    let mut stdout = capture()?;
    let mut stderr = capture()?;
    let mut child = command
        .stdout(stdout.try_clone().map_err(|e| e.to_string())?)
        .stderr(stderr.try_clone().map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| {
            Failure::environment(format!("cannot start simctl {stage}: {e}; check Xcode"))
        })?;
    let status = wait_for_simctl(&mut child, stage, limit)?;
    let read = |file: &mut fs::File| {
        let mut bytes = Vec::new();
        file.rewind()
            .and_then(|_| file.read_to_end(&mut bytes))
            .map_err(|e| format!("read simctl {stage}: {e}"))?;
        Ok::<_, String>(bytes)
    };
    Ok(Output {
        status,
        stdout: read(&mut stdout)?,
        stderr: read(&mut stderr)?,
    })
}

fn wait_for_simctl(child: &mut Child, stage: &str, limit: Duration) -> Result<ExitStatus> {
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            result => {
                let killed = child.kill();
                child
                    .wait()
                    .map_err(|e| format!("reap simctl {stage}: {e}"))?;
                if let Err(error) = result {
                    return Err(format!("inspect simctl {stage}: {error}").into());
                }
                if let Err(error) = killed {
                    if error.kind() != std::io::ErrorKind::InvalidInput {
                        return Err(format!("stop stalled simctl {stage}: {error}").into());
                    }
                }
                return Err(Failure::environment(format!(
                    "simctl {stage} exceeded its {limit:?} deadline; inspect CoreSimulator"
                )));
            }
        }
    }
}

#[derive(Clone, Copy, serde::Deserialize)]
pub struct SimulatorPin<'a> {
    pub runtime: &'a str,
    pub device_type: &'a str,
}

/// The common simulator selection used by the tool and session pool.
pub const INVENTORY_ARGS: &[&str] = &["list", "devicetypes", "runtimes", "-j"];

pub fn pin() -> SimulatorPin<'static> {
    serde_json::from_str(include_str!("../simulator-pin.json")).expect("valid simulator pin")
}

fn parse_json_unique_keys(raw: &str) -> std::result::Result<Value, String> {
    let value: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    enum Container {
        Object {
            expect_key: bool,
            keys: BTreeSet<String>,
        },
        Array,
    }
    let bytes = raw.as_bytes();
    let mut stack: Vec<Container> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                stack.push(Container::Object {
                    expect_key: true,
                    keys: BTreeSet::new(),
                });
                i += 1;
            }
            b'}' => {
                if !matches!(stack.pop(), Some(Container::Object { .. })) {
                    return Err("unbalanced JSON object".to_owned());
                }
                i += 1;
            }
            b'[' => {
                stack.push(Container::Array);
                i += 1;
            }
            b']' => {
                if !matches!(stack.pop(), Some(Container::Array)) {
                    return Err("unbalanced JSON array".to_owned());
                }
                i += 1;
            }
            b',' => {
                if let Some(Container::Object { expect_key, .. }) = stack.last_mut() {
                    *expect_key = true;
                }
                i += 1;
            }
            b':' => {
                if let Some(Container::Object { expect_key, .. }) = stack.last_mut() {
                    *expect_key = false;
                }
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        break;
                    } else {
                        i += 1;
                    }
                }
                if i >= bytes.len() {
                    return Err("unterminated JSON string".to_owned());
                }
                let end = i;
                i += 1;
                if let Some(Container::Object { expect_key, keys }) = stack.last_mut() {
                    if *expect_key {
                        let key: String = serde_json::from_str(&raw[start..=end])
                            .map_err(|e| format!("invalid JSON key: {e}"))?;
                        if !keys.insert(key.clone()) {
                            return Err(format!("duplicate JSON object key {key:?}"));
                        }
                        *expect_key = false;
                    }
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    if !stack.is_empty() {
        return Err("unclosed JSON container".to_owned());
    }
    Ok(value)
}

fn validate_identifier_rows(value: &Value, label: &str, target: &str) -> Result<bool> {
    let rows = value
        .as_array()
        .ok_or_else(|| format!("simctl inventory {label} is not a JSON array"))?;
    let mut matched = false;
    for row in rows {
        let obj = row
            .as_object()
            .ok_or_else(|| format!("simctl inventory {label} entry is not a JSON object"))?;
        let id = obj
            .get("identifier")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                format!("simctl inventory {label} entry is missing string identifier")
            })?;
        if id == target {
            matched = true;
        }
    }
    Ok(matched)
}

impl SimulatorPin<'_> {
    pub fn validate(self, inventory: &str) -> Result<String> {
        let list = parse_json_unique_keys(inventory)
            .map_err(|e| format!("simctl inventory is not valid JSON: {e}"))?;
        let runtimes = list["runtimes"]
            .as_array()
            .ok_or("simctl inventory has no runtime list")?;
        let mut matched_runtime: Option<&serde_json::Map<String, Value>> = None;
        for row in runtimes {
            let obj = row
                .as_object()
                .ok_or("simctl inventory runtime entry is not a JSON object")?;
            let id = obj
                .get("identifier")
                .and_then(Value::as_str)
                .ok_or("simctl inventory runtime entry is missing string identifier")?;
            let _available = obj
                .get("isAvailable")
                .and_then(Value::as_bool)
                .ok_or_else(|| format!("simctl runtime {id} is missing boolean isAvailable"))?;
            if let Some(avail_err) = obj.get("availabilityError") {
                if !avail_err.is_null() && !avail_err.is_string() {
                    return Err(
                        format!("simctl runtime {id} has non-string availabilityError").into(),
                    );
                }
            }
            if id == self.runtime {
                if matched_runtime.is_some() {
                    return Err(format!(
                        "simctl inventory contains duplicate entries for runtime {}",
                        self.runtime
                    )
                    .into());
                }
                matched_runtime = Some(obj);
            }
        }
        let has_device_type =
            validate_identifier_rows(&list["devicetypes"], "devicetypes", self.device_type)?;
        let Some(runtime) = matched_runtime else {
            return Err(Failure::environment(format!(
                "simulator requires {}; install it in Xcode Settings > Components",
                self.runtime,
            )));
        };
        if !runtime["isAvailable"].as_bool().unwrap_or(false) {
            if let Some(detail) = runtime
                .get("availabilityError")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Err(format!(
                    "simulator runtime {} is unavailable: {detail}",
                    self.runtime
                )
                .into());
            }
            return Err(Failure::environment(format!(
                "simulator requires {}; install it in Xcode Settings > Components",
                self.runtime,
            )));
        }
        let supported_on_runtime = validate_identifier_rows(
            &runtime["supportedDeviceTypes"],
            &format!("runtime {} supportedDeviceTypes", self.runtime),
            self.device_type,
        )?;
        if !has_device_type || !supported_on_runtime {
            return Err(Failure::environment(format!(
                "simulator requires {} on {}; install Xcode and the simulator components that support it",
                self.device_type, self.runtime,
            )));
        }
        Ok(format!(
            "Simulator iOS {} ({}) on {}",
            runtime
                .get("version")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or("simulator runtime has no version")?,
            runtime
                .get("buildversion")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or("simulator runtime has no build version")?,
            self.device_type,
        ))
    }

    fn validate_booted(self, inventory: &Value, id: &str) -> Result<()> {
        let booted = inventory["devices"][self.runtime]
            .as_array()
            .is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["udid"] == id
                        && row["state"] == "Booted"
                        && row["deviceTypeIdentifier"] == self.device_type
                })
            });
        if !booted {
            return Err(Failure::environment(format!(
                "test simulator {id} must be a booted {} on {}; point EXACT_TEST_BOOTED_SIMULATOR at that device",
                self.device_type, self.runtime
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    const INVENTORY: &str = include_str!("../tests/fixtures/simctl-inventory.json");

    #[test]
    fn booted_override_requires_the_pinned_device_type() {
        let pin = pin();
        let tablet = "com.apple.CoreSimulator.SimDeviceType.iPad-Pro-13-inch-M5";
        let inventory = serde_json::json!({"devices": {(pin.runtime): [
            {"udid": "phone", "state": "Booted", "deviceTypeIdentifier": pin.device_type},
            {"udid": "tablet", "state": "Booted", "deviceTypeIdentifier": tablet},
        ]}});
        pin.validate_booted(&inventory, "phone").unwrap();
        let error = pin
            .validate_booted(&inventory, "tablet")
            .expect_err("a booted tablet does not satisfy the phone pin")
            .to_string();
        assert!(
            error.contains("tablet") && error.contains(pin.device_type),
            "{error}"
        );
    }

    #[test]
    fn selects_the_pinned_runtime_and_device_from_the_recorded_inventory() {
        let expected =
            "Simulator iOS 26.5 (23F77) on com.apple.CoreSimulator.SimDeviceType.iPhone-17-Pro";
        let pin = pin();
        assert_eq!(pin.validate(INVENTORY).unwrap(), expected);

        let list: Value = serde_json::from_str(INVENTORY).unwrap();
        let first = SimulatorPin {
            runtime: list["runtimes"][0]["identifier"].as_str().unwrap(),
            ..pin
        };
        assert_ne!(first.validate(INVENTORY).unwrap(), expected);
    }

    #[test]
    fn missing_or_unavailable_runtime_is_an_environment_refusal_by_name() {
        let pin = pin();
        for unavailable in [false, true] {
            let mut list: Value = serde_json::from_str(INVENTORY).unwrap();
            let runtimes = list["runtimes"].as_array_mut().unwrap();
            if unavailable {
                runtimes
                    .iter_mut()
                    .find(|row| row["identifier"] == pin.runtime)
                    .unwrap()["isAvailable"] = false.into();
            } else {
                runtimes.retain(|row| row["identifier"] != pin.runtime);
            }
            let error = pin.validate(&list.to_string()).unwrap_err();
            assert!(matches!(error, Failure::Environment(ref message)
                if message.contains(pin.runtime) && message.contains("install")));
        }
    }

    #[test]
    fn missing_or_unsupported_device_type_is_an_environment_refusal_by_name() {
        let pin = pin();
        for unsupported in [false, true] {
            let mut list: Value = serde_json::from_str(INVENTORY).unwrap();
            let types = if unsupported {
                let row = list["runtimes"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|row| row["identifier"] == pin.runtime)
                    .unwrap();
                &mut row["supportedDeviceTypes"]
            } else {
                &mut list["devicetypes"]
            };
            types
                .as_array_mut()
                .unwrap()
                .retain(|row| row["identifier"] != pin.device_type);
            let error = pin.validate(&list.to_string()).unwrap_err();
            assert!(matches!(error, Failure::Environment(ref message)
                if message.contains(pin.device_type) && message.contains("install")));
        }
    }

    #[test]
    fn runtime_availability_error_and_malformed_inventory_are_internal_failures() {
        let pin = pin();
        for detail in ["Input/output error", "Bad CPU type in executable"] {
            let mut list: Value = serde_json::from_str(INVENTORY).unwrap();
            let row = list["runtimes"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|row| row["identifier"] == pin.runtime)
                .unwrap();
            row["isAvailable"] = false.into();
            row["availabilityError"] = detail.into();
            let error = pin.validate(&list.to_string()).unwrap_err();
            assert!(
                matches!(error, Failure::Internal(ref message) if message.contains(detail)),
                "{error:?}"
            );
        }

        // Missing isAvailable, malformed supportedDeviceTypes, malformed devicetypes, and duplicate keys fail hard.
        let mut missing_avail: Value = serde_json::from_str(INVENTORY).unwrap();
        missing_avail["runtimes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["identifier"] == pin.runtime)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("isAvailable");
        assert!(matches!(
            pin.validate(&missing_avail.to_string()).unwrap_err(),
            Failure::Internal(_)
        ));

        let mut bad_supported: Value = serde_json::from_str(INVENTORY).unwrap();
        bad_supported["runtimes"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["identifier"] == pin.runtime)
            .unwrap()["supportedDeviceTypes"] = serde_json::json!({"bad": true});
        assert!(matches!(
            pin.validate(&bad_supported.to_string()).unwrap_err(),
            Failure::Internal(_)
        ));

        let mut bad_devicetypes: Value = serde_json::from_str(INVENTORY).unwrap();
        bad_devicetypes["devicetypes"] = serde_json::json!([{"name": "no-id"}]);
        assert!(matches!(
            pin.validate(&bad_devicetypes.to_string()).unwrap_err(),
            Failure::Internal(_)
        ));

        let dup_keys = format!(
            r#"{{"runtimes":[{{"identifier":"{rt}","isAvailable":false,"isAvailable":true,"version":"26.5","buildversion":"23F77","supportedDeviceTypes":[{{"identifier":"{dt}"}}]}}],"devicetypes":[{{"identifier":"{dt}"}}]}}"#,
            rt = pin.runtime,
            dt = pin.device_type,
        );
        assert!(matches!(
            pin.validate(&dup_keys).unwrap_err(),
            Failure::Internal(ref message) if message.contains("duplicate JSON object key")
        ));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_failed_probe_keeps_its_status_and_separate_streams() {
        let mut probe = Command::new("/bin/sh");
        probe.args(["-c", "printf ready; printf refused >&2; exit 7"]);
        let output = simctl_until(probe, "spawn probe", Duration::from_secs(5)).unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(output.stdout, b"ready");
        assert_eq!(output.stderr, b"refused");
    }

    #[test]
    fn a_stopped_simctl_wait_is_killed_and_reaped_at_the_deadline() {
        let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                "kill -STOP $$; exec /usr/bin/xcrun simctl list devices -j",
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let limit = Duration::from_millis(100);
        let before = Instant::now();
        let error = wait_for_simctl(&mut child, "bootstatus seeded-device -b", limit).unwrap_err();
        assert!(before.elapsed() < Duration::from_secs(5));
        assert!(
            error
                .to_string()
                .contains("bootstatus seeded-device -b exceeded its 100ms deadline"),
            "{error}"
        );
        assert!(child.try_wait().unwrap().is_some());
        assert!(exact_session_host::lease::process_identity(pid)
            .unwrap()
            .is_none());
    }
}

/// Delete a device this caller owns, including one whose boot failed.
pub fn dispose(id: &str) -> Result<()> {
    let shutdown = simctl(&["shutdown", id]);
    simctl(&["delete", id])
        .map(drop)
        .map_err(|delete| match shutdown {
            Ok(_) => delete,
            Err(shutdown) => format!("{shutdown}; {delete}").into(),
        })
}

/// Owns only the simulator it creates and the PIDs it launches on that device.
pub struct Simulator {
    pub id: String,
    owns_device: bool,
    pids: Vec<i32>,
    bundles: Mutex<Vec<PathBuf>>,
    name: String,
    pin: SimulatorPin<'static>,
}

impl Simulator {
    pub fn create() -> Result<Self> {
        Self::named(&format!("applier-{}", std::process::id()))
    }
    pub fn named(session: &str) -> Result<Self> {
        let mut simulator = Self::unbooted(session, true)?;
        if simulator.id.is_empty() {
            simulator.fresh_boot(2)?;
        }
        Ok(simulator)
    }

    /// Own one newly created device, with no borrowed-device or boot-retry path.
    pub fn fresh_named(session: &str) -> Result<Self> {
        let mut simulator = Self::unbooted(session, false)?;
        simulator.create_device()?;
        eprintln!("created {} ({})", simulator.name, simulator.id);
        simulator.boot()?;
        Ok(simulator)
    }

    /// UI tests can start once SpringBoard runs, while a cold device finishes migration.
    pub fn named_for_automation(session: &str) -> Result<Self> {
        let mut simulator = Self::unbooted(session, true)?;
        if !simulator.id.is_empty() {
            return Ok(simulator);
        }
        simulator.create_device()?;
        simctl(&["boot", &simulator.id])?;
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let state = simctl(&[
                "spawn",
                &simulator.id,
                "launchctl",
                "print",
                "system/com.apple.SpringBoard",
            ]);
            if state
                .as_ref()
                .is_ok_and(|output| output.lines().any(|line| line.trim() == "state = running"))
            {
                return Ok(simulator);
            }
            if Instant::now() >= deadline {
                return Err(Failure::environment(format!(
                    "SpringBoard did not start on {}; inspect CoreSimulator: {:?}",
                    simulator.id,
                    state.err()
                )));
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn unbooted(session: &str, allow_borrowed: bool) -> Result<Self> {
        let pin = pin();
        let selection = pin.validate(&simctl(INVENTORY_ARGS)?)?;
        eprintln!("{selection}");
        let id = match allow_borrowed.then(|| std::env::var("EXACT_TEST_BOOTED_SIMULATOR")) {
            Some(Ok(id)) => {
                let raw = simctl(&["list", "devices", "-j"])?;
                let inventory: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                pin.validate_booted(&inventory, &id)?;
                id
            }
            None | Some(Err(std::env::VarError::NotPresent)) => String::new(),
            Some(Err(error)) => {
                return Err(format!("EXACT_TEST_BOOTED_SIMULATOR: {error}").into());
            }
        };
        Ok(Self {
            id,
            owns_device: false,
            pids: Vec::new(),
            bundles: Mutex::new(Vec::new()),
            name: format!("exact3-{session}"),
            pin,
        })
    }

    fn create_device(&mut self) -> Result<()> {
        self.id = simctl(&["create", &self.name, self.pin.device_type, self.pin.runtime])?;
        self.owns_device = true;
        Ok(())
    }

    fn boot(&self) -> Result<()> {
        simctl(&["boot", &self.id])?;
        // The first boot of an owned device also migrates the fresh disk image.
        simctl_with_limit(&["bootstatus", &self.id, "-b"], Duration::from_secs(240))?;
        Ok(())
    }

    fn fresh_boot(&mut self, attempts: usize) -> Result<()> {
        for attempt in 1..=attempts {
            self.create_device()?;
            let Err(error) = self.boot() else {
                return Ok(());
            };
            self.discard()
                .map_err(|cleanup| format!("{error}; cleanup failed: {cleanup}"))?;
            if attempt == attempts {
                return Err(error);
            }
        }
        unreachable!("the second attempt returns")
    }

    fn discard(&mut self) -> Result<()> {
        if self.owns_device && !self.id.is_empty() {
            dispose(&self.id)?;
            eprintln!("deleted {} ({})", self.name, self.id);
            self.id.clear();
        }
        Ok(())
    }

    fn stop_all(&mut self) {
        for pid in std::mem::take(&mut self.pids) {
            let _ = crate::terminate(pid);
        }
    }
    pub fn delete(&mut self) -> Result<()> {
        self.stop_all();
        self.discard()
    }

    /// A probe can fail by design. Keep its exit status and both streams.
    pub fn run_probe(&self, binary: &std::path::Path) -> Result<Output> {
        let mut command = tool_command("xcrun");
        command.args(["simctl", "spawn", &self.id]).arg(binary);
        let stage = format!("spawn {} {}", self.id, binary.display());
        simctl_until(command, &stage, Duration::from_secs(30))
    }

    pub fn install(&self, product: &Product) -> Result<()> {
        self.install_bundle(&product.bundle)?;
        let mut bundles = self
            .bundles
            .lock()
            .map_err(|_| "simulator bundle list was interrupted")?;
        if !bundles.contains(&product.bundle) {
            bundles.push(product.bundle.clone());
        }
        Ok(())
    }

    fn install_bundle(&self, bundle: &std::path::Path) -> Result<()> {
        sdk_tool(
            "xcrun",
            &strings(&[
                "simctl",
                "install",
                &self.id,
                bundle.to_str().ok_or("bundle path is not UTF-8")?,
            ]),
        )?;
        Ok(())
    }

    /// Launches with these arguments and records the PID; it does not wait for the app.
    pub fn start(&mut self, product: &Product, arguments: &[&str]) -> Result<i32> {
        let mut args = strings(&["simctl", "launch", &self.id, &product.identifier]);
        args.extend(arguments.iter().map(|s| s.to_string()));
        let answer = run("xcrun", &args)?;
        let pid: i32 = answer
            .rsplit(':')
            .next()
            .ok_or("launch returned no PID")?
            .trim()
            .parse()
            .map_err(|_| "launch returned an invalid PID")?;
        self.pids.push(pid);
        Ok(pid)
    }

    /// The app's Documents directory, where it writes its tree documents.
    pub fn documents(&self, product: &Product) -> Result<PathBuf> {
        let directory = sdk_tool(
            "xcrun",
            &strings(&[
                "simctl",
                "get_app_container",
                &self.id,
                &product.identifier,
                "data",
            ]),
        )?;
        Ok(PathBuf::from(directory).join("Documents"))
    }

    /// Launches with a tree request and waits for the tree the app writes.
    pub fn launch(
        &mut self,
        product: &Product,
        name: &str,
        arguments: &[&str],
    ) -> Result<(Value, i32)> {
        let documents = self.documents(product)?;
        for stale in [
            name.to_string(),
            format!("after-{name}"),
            format!("{name}.free"),
        ] {
            if documents.join(&stale).exists() {
                fs::remove_file(documents.join(&stale)).map_err(|e| e.to_string())?;
            }
        }
        let pid = self.start(product, &[&["--tree", name], arguments].concat())?;
        Ok((self.tree(product, name, pid)?, pid))
    }

    /// Waits for the tree document `name` from this PID and keeps a copy as evidence.
    pub fn tree(&self, product: &Product, name: &str, pid: i32) -> Result<Value> {
        self.tree_in(&self.documents(product)?, name, pid)
    }

    /// Reads a checkpoint in a container already resolved for this launch.
    pub fn tree_in(&self, documents: &std::path::Path, name: &str, pid: i32) -> Result<Value> {
        let path = documents.join(name);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(30) {
            if let Ok(bytes) = fs::read(&path) {
                let value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                let out = root().join("target/skelios/evidence");
                fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                fs::write(out.join(name), bytes).map_err(|e| e.to_string())?;
                return Ok(value);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(Failure::finding(
            format!("PID {pid} wrote no {name} within 30 s; inspect its simulator log"),
            SUITE,
        ))
    }

    /// Lets an app holding two sessions for `name` free the first.
    pub fn free_first(&self, product: &Product, name: &str) -> Result<()> {
        let path = self.documents(product)?.join(format!("{name}.free"));
        fs::write(&path, b"").map_err(|e| format!("write {}: {e}", path.display()).into())
    }

    /// Sets the preferred content size category, which a running app receives as a trait change.
    pub fn content_size(&self, category: &str) -> Result<()> {
        sdk_tool(
            "xcrun",
            &strings(&["simctl", "ui", &self.id, "content_size", category]),
        )
        .map(|_| ())
    }

    /// Streams the app's and the system's events; returns once the stream is filtering.
    pub fn events(&self) -> Result<Events> {
        let mut child = tool_command("xcrun")
            .args([
                "simctl", "spawn", &self.id, "log", "stream", "--style", "ndjson",
            ])
            .args(["--level", "default", "--predicate", EVENTS])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| Failure::environment(format!("cannot stream the simulator log: {e}")))?;
        let stdout = child.stdout.take().ok_or("log stream has no output")?;
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let events = Events { child, lines };
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match events.lines.recv_timeout(left) {
                Ok(line) if line.starts_with("Filtering the log data") => return Ok(events),
                Ok(_) => {}
                Err(_) => {
                    return Err(Failure::environment(
                        "the simulator's log stream did not start filtering within 15 s",
                    ))
                }
            }
        }
    }

    pub fn open_url(&self, url: &str) -> Result<()> {
        run("xcrun", &strings(&["simctl", "openurl", &self.id, url]))?;
        Ok(())
    }

    /// Records a PID that a URL launch started on this simulator, so that it can be stopped.
    pub fn adopt(&mut self, pid: i32) {
        if pid > 0 && !self.pids.contains(&pid) {
            self.pids.push(pid);
        }
    }

    /// Stops recorded PIDs and reboots this simulator, dismissing any system alert.
    pub fn restart(&mut self) -> Result<()> {
        if !self.owns_device {
            return Err("restart needs a simulator this check created".into());
        }
        self.stop_all();
        simctl(&["shutdown", &self.id])?;
        let Err(error) = self.boot() else {
            return Ok(());
        };
        self.discard()
            .map_err(|cleanup| format!("{error}; cleanup failed: {cleanup}"))?;
        self.fresh_boot(1)?;
        let bundles = self
            .bundles
            .get_mut()
            .map_err(|_| "simulator bundle list was interrupted")?
            .clone();
        for bundle in bundles {
            self.install_bundle(&bundle)?;
        }
        Ok(())
    }

    pub fn stop(&mut self, pid: i32) -> Result<()> {
        let index = self
            .pids
            .iter()
            .position(|p| *p == pid)
            .ok_or("refusing to stop a PID this operation did not launch")?;
        crate::terminate(pid)?;
        self.pids.remove(index);
        Ok(())
    }

    pub fn screenshot(&self, name: &str) -> Result<PathBuf> {
        let path = root().join("target/skelios/evidence").join(name);
        sdk_tool(
            "xcrun",
            &strings(&[
                "simctl",
                "io",
                &self.id,
                "screenshot",
                &path.display().to_string(),
            ]),
        )?;
        Ok(path)
    }
}

impl Drop for Simulator {
    fn drop(&mut self) {
        self.stop_all();
        let _ = self.discard();
    }
}

/// Read leases without touching the devices they name.
pub fn leases(root: &std::path::Path) -> std::result::Result<Vec<Value>, String> {
    let mut leases = vec![];
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path().join("lease.json");
        if path.is_file() {
            leases.push(
                serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?,
            )
        }
    }
    Ok(leases)
}

pub fn leases_command() {
    let mut args = std::env::args().skip(1);
    let result = match (args.next().as_deref(), args.next(), args.next()) {
        (Some("leases"), Some(root), None) => leases(std::path::Path::new(&root)),
        _ => Err("use exact-session-ios leases <output-root>".into()),
    };
    match result {
        Ok(leases) => println!("{}", serde_json::to_string(&leases).unwrap()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}

pub fn record_lease(
    path: &std::path::Path,
    holder: &str,
    device: Option<&str>,
) -> std::result::Result<(), String> {
    let expires = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs()
        + 3600;
    fs::write(path,serde_json::json!({"holder":holder,"pid":std::process::id(),"expires":expires,"device":device}).to_string()).map_err(|e|e.to_string())
}

pub fn claim_lease(path: &std::path::Path, holder: &str) -> std::result::Result<fs::File, String> {
    let file=fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|{
        let held=fs::read_to_string(path).unwrap_or_else(|_|"unreadable lease".into());
        format!("lease {}: {e}; holder and expiry: {held}; wait for its expiry or ask its holder to close",path.display())
    })?;
    if let Err(error) = record_lease(path, holder, None) {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}
