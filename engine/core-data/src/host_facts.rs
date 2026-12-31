//! Synchronous host-owned fact resources (`exactTime`, `exactDelivery`, `exactActivities`,
//! `exactFrames` and `exactSurface(name)`). Linked via `SourceLinks::with_host_facts()` so products that
//! declare none pay zero bytes.
use super::{viewport::project_record, *};
use alloc::borrow::Cow;
use exact_core_eval::native_props::json_string;
use exact_plan::{page::Page, Opcode, ResourcesRow, StrId};

pub const NAVIGATION_SURFACE: &str = "exact.navigation";

#[cfg(exact_visible_visits)]
#[derive(Clone, Debug, PartialEq)]
pub struct RouteAllocation {
    pub visit: u64,
    pub interactive: bool,
    pub width: f32,
}

const MAX_JSON_DEPTH: usize = 32;

/// Maximum surface record payload accepted on the host boundary (16 MiB, matching `MAX_HOST_WORK_BYTES`).
pub const MAX_SURFACE_BYTES: usize = 16 * 1024 * 1024;

/// Whether this row reads the surface whose record changed.
pub fn is_surface(plan: &Plan, row: &ResourcesRow, name: &str) -> bool {
    row.each.len == 0
        && plan.str(row.source) == "exactSurface"
        && surface_name(plan, row) == Some(name)
}

/// Whether `plan` declares at least one `exactSurface(name)` resource reading `name`.
pub fn plan_reads_surface(plan: &Plan, name: &str) -> bool {
    plan.resources.iter().any(|row| is_surface(plan, row, name))
}

pub const NAVIGATION_REMEDY: &str = "cannot measure panes for `exact.navigation`. Remove this resource or use a standalone iOS or macOS entry.";

/// The first reader, for product selection and target diagnostics.
pub fn navigation_reader(plan: &Plan) -> Option<exact_plan::ResourcesId> {
    let row = plan
        .resources
        .iter()
        .position(|row| is_surface(plan, row, NAVIGATION_SURFACE))?;
    Some(exact_plan::ResourcesId(row as u32))
}

pub fn reads_visible_visits(plan: &Plan) -> bool {
    plan.router.is_some() && navigation_reader(plan).is_some()
}

/// Validate a surface JSON payload against every `exactSurface(name)` resource in `plan`.
/// Refuses oversize payloads, malformed JSON, duplicate JSON object keys, and schema mismatches.
pub fn validate_surface_record(plan: &Plan, name: &str, text: &str) -> bool {
    if text.len() > MAX_SURFACE_BYTES {
        return false;
    }
    let mut last_ty = None;
    for row in &plan.resources {
        if is_surface(plan, row, name) && last_ty != Some(row.ty) {
            if plan.type_(row.ty).kind != TypeKind::Record
                || JsonReader::run(plan, Some(row.ty), text, Record::Surface, false).is_none()
            {
                return false;
            }
            last_ty = Some(row.ty);
        }
    }
    last_ty.is_some() || JsonReader::run(plan, None, text, Record::Surface, false).is_some()
}

/// Wire order for the generated Swift check status and the Contract projection.
pub const DELIVERY_CHECK_STATES: [&str; 5] = ["idle", "checking", "current", "selected", "failed"];

/// Only the installed binary can supply these fields across bundle updates.
pub fn reads_bundle_version(plan: &Plan) -> bool {
    plan.resources.iter().any(|row| {
        plan.str(row.source) == "exactDelivery"
            && ["version", "buildNumber"]
                .iter()
                .any(|name| plan.field_index(row.ty, name).is_some())
    })
}

/// Whether `row` reads the last refused update.
pub fn reads_refusal(plan: &Plan, row: &ResourcesRow) -> bool {
    plan.str(row.source) == "exactDelivery"
        && ["refusedReason", "refusedSeq"]
            .iter()
            .any(|name| plan.field_index(row.ty, name).is_some())
}

pub fn reads_delivery_refusal(plan: &Plan) -> bool {
    plan.resources.iter().any(|row| reads_refusal(plan, row))
}

/// Host-supplied delivery metadata observed by `exactDelivery()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryFacts {
    pub stream: String,
    pub seq: u64,
    pub embedded_seq: u64,
    pub staged: bool,
    /// Only a host with a known binary flavor can supply this fact (LLP 1172.014 E8).
    pub production: Option<bool>,
    pub check_status: u8,
    /// Why the device last refused an update, and that update's sequence.
    #[cfg(any(
        exact_update_refusals,
        not(any(exact_core_product, exact_android_delivery))
    ))]
    pub refused: (String, u64),
    pub sunset: String,
    pub interpreted: Vec<String>,
    pub compatibility_id: String,
    pub version: String,
    pub build_number: String,
}

/// The Apple check and its refusal arrive together, including across the worker queue.
#[cfg(all(target_vendor = "apple", exact_update_refusals))]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DeliveryStatus {
    sequence: u64,
    code: u8,
    reason: [u8; 12],
}

#[cfg(not(all(target_vendor = "apple", exact_update_refusals)))]
pub type DeliveryStatus = u8;

impl DeliveryFacts {
    pub fn checked(&mut self, status: DeliveryStatus) {
        #[cfg(all(target_vendor = "apple", exact_update_refusals))]
        {
            let name = core::str::from_utf8(&status.reason).unwrap_or_default();
            self.refused = (name.trim_end_matches('\0').into(), status.sequence);
            self.check_status = status.code;
        }
        #[cfg(not(all(target_vendor = "apple", exact_update_refusals)))]
        {
            self.check_status = status;
        }
    }
}

impl Default for DeliveryFacts {
    fn default() -> Self {
        Self {
            stream: "embedded".into(),
            seq: 0,
            embedded_seq: 0,
            staged: false,
            production: cfg!(target_os = "ios").then_some(!cfg!(exact_ios_development)),
            check_status: 0,
            #[cfg(any(
                exact_update_refusals,
                not(any(exact_core_product, exact_android_delivery))
            ))]
            refused: Default::default(),
            sunset: String::new(),
            interpreted: Vec::new(),
            compatibility_id: String::new(),
            version: String::new(),
            build_number: String::new(),
        }
    }
}

/// Whether this build can answer `exactFrames()`.
pub(crate) const LINKS_FRAMES: bool = cfg!(any(
    not(exact_core_product),
    exact_frame_counts,
    exact_zero_frames
));

/// Whether the app reads `exactFrames()`.
pub fn reads_frames(plan: &Plan) -> bool {
    let mut sources = plan.resources.iter().map(|row| plan.str(row.source));
    sources.any(|source| source == exact_plan::FRAMES)
}

/// The updates of one window, and how many of them were late. Both are 0 until a host opens the
/// counter. The host counts on a thread of its own, so one word holds both numbers and a read finds
/// a matching pair.
#[cfg(any(not(exact_core_product), exact_frame_counts))]
#[derive(Clone, Debug, Default)]
pub struct FrameCounts(Option<alloc::sync::Arc<core::sync::atomic::AtomicU64>>);

#[cfg(any(not(exact_core_product), exact_frame_counts))]
impl FrameCounts {
    pub fn open(&mut self) {
        self.0.get_or_insert_default();
    }

    /// UIKit can revise its verdict at a second commit of the same update.
    pub fn set(&self, updates: u32, late: u32) {
        let both = u64::from(updates) << 32 | u64::from(late);
        if let Some(counts) = &self.0 {
            counts.store(both, core::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn add(&self, updates: u32, late: u32) {
        let both = u64::from(updates) << 32 | u64::from(late);
        if let Some(counts) = &self.0 {
            counts.fetch_add(both, core::sync::atomic::Ordering::Relaxed);
        }
    }

    fn project(&self, plan: &Plan, ty: TypesId) -> Option<Value> {
        let counts = self.0.as_ref();
        let both = counts.map_or(0, |c| c.load(core::sync::atomic::Ordering::Relaxed));
        project_record::<16>(plan, ty, |name, _| {
            Some(Value::Number(f64::from(match name {
                "updates" => (both >> 32) as u32,
                "late" => both as u32,
                _ => return None,
            })))
        })
    }
}

/// Facts are equal while they share a counter. New counts alone do not update the app.
#[cfg(any(not(exact_core_product), exact_frame_counts))]
impl PartialEq for FrameCounts {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_ref().map(alloc::sync::Arc::as_ptr)
            == other.0.as_ref().map(alloc::sync::Arc::as_ptr)
    }
}

/// Host-supplied wall time, locale/place, delivery, activities, and surface records.
#[derive(Clone, Debug, PartialEq)]
pub struct HostFacts {
    /// Where a silent session's sequence is. `None` until one plays.
    #[cfg(not(any(exact_core_product, exact_core_no_std)))]
    pub transport: Option<Box<Transport>>,
    /// The virtual MIDI ports of an authored test whose app declares the device.
    #[cfg(not(any(exact_core_product, exact_core_no_std)))]
    pub midi: Option<Box<MidiPorts>>,
    #[cfg(exact_preview_clock)]
    pub preview_now: Option<f64>,
    pub epoch_at_zero: f64,
    pub utc_offset: f64,
    pub locale: String,
    pub format_locale: String,
    /// Device preferences in order. Hosts with one language supply only `locale`.
    #[cfg(any(not(exact_core_product), exact_localized))]
    pub preferred_languages: Vec<String>,
    pub resolved_locale: String,
    pub time_zone: String,
    pub seed: f64,
    pub delivery: DeliveryFacts,
    pub activities_linked: bool,
    /// Only a subscribed host supplies this field. A baked page has focus.
    pub window_page: Option<Page>,
    #[cfg(any(not(exact_core_product), exact_scene_capture))]
    pub screen_captured: bool,
    /// Fixed before opening the route, including the root's initial tasks.
    #[cfg(any(exact_host_appkit, not(exact_core_product)))]
    pub window_name: Option<String>,
    pub activities_json: Option<String>,
    /// Whether this device can show a video above other apps.
    #[cfg(exact_video_picture)]
    pub floats_video: bool,
    #[cfg(any(not(exact_core_product), exact_frame_counts))]
    pub frames: FrameCounts,
    #[cfg(exact_visible_visits)]
    pub navigation: Option<alloc::sync::Arc<[RouteAllocation]>>,
    pub surfaces: BTreeMap<String, String>,
}

impl HostFacts {
    /// Return the previous record so a refused turn can put it back.
    pub fn replace_surface(&mut self, name: &str, value: Option<String>) -> Option<String> {
        match value {
            Some(text) => self.surfaces.insert(name.into(), text),
            None => self.surfaces.remove(name),
        }
    }
}

impl Default for HostFacts {
    fn default() -> Self {
        Self {
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            transport: None,
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            midi: None,
            #[cfg(exact_preview_clock)]
            preview_now: None,
            epoch_at_zero: 0.0,
            utc_offset: 0.0,
            locale: "en-US".into(),
            format_locale: String::new(),
            #[cfg(any(not(exact_core_product), exact_localized))]
            preferred_languages: Vec::new(),
            resolved_locale: "en-US".into(),
            time_zone: "UTC".into(),
            seed: 0.0,
            delivery: DeliveryFacts::default(),
            activities_linked: false,
            window_page: None,
            #[cfg(any(not(exact_core_product), exact_scene_capture))]
            screen_captured: false,
            #[cfg(any(exact_host_appkit, not(exact_core_product)))]
            window_name: None,
            activities_json: None,
            #[cfg(exact_video_picture)]
            floats_video: true,
            #[cfg(any(not(exact_core_product), exact_frame_counts))]
            frames: FrameCounts::default(),
            #[cfg(exact_visible_visits)]
            navigation: None,
            surfaces: BTreeMap::new(),
        }
    }
}

impl HostFacts {
    /// The Apple scene samples both counts in the turn that changes page visibility.
    pub fn samples_frames_on_visibility(&self) -> bool {
        // Release windows on Linux and Windows are built without `exact_core_product`.
        #[cfg(any(
            all(target_vendor = "apple", not(exact_core_product)),
            all(target_os = "ios", exact_frame_counts)
        ))]
        return self.frames.0.is_some();
        #[cfg(not(any(
            all(target_vendor = "apple", not(exact_core_product)),
            all(target_os = "ios", exact_frame_counts)
        )))]
        false
    }
}

pub type Project = fn(&Plan, &ResourcesRow, &HostFacts) -> Option<Value>;

/// What `exactTransport()` answers: beat `anchor_beat` fell at `anchor_at`, at `bpm`.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transport {
    pub playing: bool,
    pub counting: bool,
    /// The app left the foreground while the sequence played.
    pub background: bool,
    /// The sequence follows a MIDI input's clock.
    pub external: bool,
    /// The clock that it follows has not started, or has stopped.
    pub waiting: bool,
    /// It waits because that clock said Stop.
    pub clock_stopped: bool,
    pub bpm: f64,
    pub anchor_at: f64,
    pub anchor_beat: f64,
}

/// What `exactMIDI()` answers: the ports by id, each with whether it is connected.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
#[derive(Clone, Debug, PartialEq)]
pub struct MidiPorts {
    pub access: &'static str,
    pub inputs: Vec<(String, bool)>,
    pub outputs: Vec<(String, bool)>,
}

#[cfg(not(any(exact_core_product, exact_core_no_std)))]
fn midi_ports(plan: &Plan, list: TypesId, ports: &[(String, bool)]) -> Option<Value> {
    let item = plan.type_(list).elem?;
    let port = |(id, connected): &(String, bool)| {
        project_record::<4>(plan, item, |name, _| {
            Some(Value::str(match name {
                "id" | "name" => id,
                "manufacturer" => "",
                "state" if *connected => "connected",
                "state" => "disconnected",
                _ => return None,
            }))
        })
    };
    Some(Value::list(ports.iter().map(port).collect::<Option<_>>()?))
}

/// As [`project_with_page`], for a session with no device: its own sequence is the transport,
/// and only an authored test has MIDI ports.
#[cfg(not(any(exact_core_product, exact_core_no_std)))]
pub fn silent(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if row.args.len != 0 || row.each.len != 0 {
        return project_with_page(plan, row, facts);
    }
    let none = Transport::default();
    let t = facts.transport.as_deref().unwrap_or(&none);
    let midi = facts.midi.as_deref();
    match plan.str(row.source) {
        "exactTransport" => project_record::<6>(plan, row.ty, |name, _| {
            Some(match name {
                "state" => Value::str(if t.waiting {
                    "waiting"
                } else if !t.playing {
                    "stopped"
                } else if t.counting {
                    "countin"
                } else {
                    "playing"
                }),
                "reason" => Value::str(if t.clock_stopped {
                    "clock"
                } else if t.waiting || t.playing || t.bpm == 0. {
                    ""
                } else if t.background {
                    "background"
                } else {
                    "gate"
                }),
                "clock" => Value::str(["internal", "midi"][usize::from(t.external)]),
                "bpm" => Value::Number(t.bpm),
                "anchorAt" => Value::Number(t.anchor_at),
                "anchorBeat" => Value::Number(t.anchor_beat),
                _ => return None,
            })
        }),
        "exactMIDI" => project_record::<3>(plan, row.ty, |name, ty| match name {
            "state" => Some(Value::str(midi.map_or("unavailable", |m| m.access))),
            "inputs" | "outputs" if plan.type_(ty).kind == TypeKind::List => {
                let ports = match midi.filter(|m| m.access == "granted") {
                    Some(m) if name == "inputs" => &m.inputs[..],
                    Some(m) => &m.outputs,
                    None => &[],
                };
                midi_ports(plan, ty, ports)
            }
            _ => None,
        }),
        _ => project_with_page(plan, row, facts),
    }
}

/// Whether `project` answers `row` from the host facts.
pub fn samples(plan: &Plan, row: &ResourcesRow, project: Project) -> bool {
    let source = plan.str(row.source);
    #[cfg(not(any(exact_core_product, exact_core_no_std)))]
    if matches!(source, "exactTransport" | "exactMIDI") {
        return project(plan, row, &HostFacts::default()).is_some();
    }
    let _ = project;
    is_host_resource(source)
}

/// Whether `source` is a host-owned resource projected by [`project`].
pub fn is_host_resource(source: &str) -> bool {
    matches!(
        source,
        "exactTime"
            | "exactDelivery"
            | "exactActivities"
            | "exactSurface"
            | "exactPage"
            | exact_plan::PLACED_WIDGETS
    ) || LINKS_FRAMES && source == exact_plan::FRAMES
}

/// The sole string-literal argument of `exactSurface("name")`.
pub use literal_target as surface_name;

/// The sole string-literal argument of a host reader.
pub fn literal_target<'a>(plan: &'a Plan, row: &ResourcesRow) -> Option<&'a str> {
    (row.args.len == 1)
        .then(|| first_string(plan, row))
        .flatten()
}

/// The first argument of a host reader, if it is a string literal.
pub fn first_string<'a>(plan: &'a Plan, row: &ResourcesRow) -> Option<&'a str> {
    let code = plan.code_at(plan.arg(row.args.iter().next()?).expr);
    if code.len() != 6 || code[0] != Opcode::Str as u8 || code[5] != Opcode::Return as u8 {
        return None;
    }
    Some(plan.str(StrId(u32::from_le_bytes(code[1..5].try_into().ok()?))))
}

/// The key in [`HostFacts::surfaces`] of the placed widgets of a `kind`. No surface has a space in
/// its name.
pub fn placed_widgets(kind: &str) -> String {
    ["widget ", kind].concat()
}

/// Project one host-owned resource row against `facts`.
pub fn project(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if row.each.len != 0 {
        return None;
    }
    match plan.str(row.source) {
        "exactTime" if row.args.len == 0 => project_time(plan, row.ty, facts),
        "exactDelivery" if row.args.len == 0 => project_delivery(plan, row.ty, &facts.delivery),
        "exactActivities" if row.args.len == 0 => project_activities(plan, row.ty, facts),
        #[cfg(any(not(exact_core_product), exact_frame_counts))]
        exact_plan::FRAMES if row.args.len == 0 => facts.frames.project(plan, row.ty),
        #[cfg(all(exact_core_product, exact_zero_frames, not(exact_frame_counts)))]
        exact_plan::FRAMES if row.args.len == 0 => zero(plan, row.ty),
        "exactSurface" => {
            let name = surface_name(plan, row)?;
            #[cfg(exact_visible_visits)]
            if name == NAVIGATION_SURFACE && plan.router.is_some() {
                let record = facts.navigation.as_deref().map(navigation_record);
                return project_surface(plan, row.ty, record.as_deref());
            }
            project_surface(plan, row.ty, facts.surfaces.get(name).map(String::as_str))
        }
        exact_plan::PLACED_WIDGETS => {
            let widgets = facts
                .surfaces
                .get(&placed_widgets(literal_target(plan, row)?));
            match widgets {
                Some(json) => JsonReader::run(plan, Some(row.ty), json, Record::Placements, true),
                None => zero(plan, row.ty),
            }
        }
        _ => None,
    }
}

fn project_time(plan: &Plan, ty: TypesId, facts: &HostFacts) -> Option<Value> {
    let format_locale = if facts.format_locale.is_empty() {
        &facts.locale
    } else {
        &facts.format_locale
    };
    project_record::<16>(plan, ty, |name, _| {
        Some(match name {
            "epochAtZero" => Value::Number(facts.epoch_at_zero),
            "utcOffset" => Value::Number(facts.utc_offset),
            "locale" => Value::str(&facts.locale),
            "formatLocale" => Value::str(format_locale),
            "firstDayOfWeek" if cfg!(exact_first_day) => {
                Value::Number(exact_plan::strings::first_day_of_week(format_locale).into())
            }
            "resolvedLocale" => Value::str(&facts.resolved_locale),
            "direction" => Value::str(plan.direction_in(&facts.resolved_locale)),
            "timeZone" => Value::str(&facts.time_zone),
            "seed" => Value::Number(facts.seed),
            _ => return None,
        })
    })
}

/// A foreground event needs visibility even when the app never reads exactPage().
pub fn foreground_events(plan: &Plan) -> bool {
    plan.module_events
        .iter()
        .any(|event| plan.str(event.raised) == "emit")
}

/// Select the observer when a window changes what the app reads or receives.
pub fn reads_window_visibility(plan: &Plan) -> bool {
    if plan.has_live_sources() || foreground_events(plan) {
        return true;
    }
    let visible = Page::default();
    let hidden = Page {
        hidden: true,
        has_focus: false,
        ..visible
    };
    plan.resources
        .iter()
        .any(|row| reads_window(plan, row, Some((visible, hidden))))
}

/// At link time select any window field. At delivery refresh only the rows
/// whose declared fields changed, without allocating the strings they project.
pub fn reads_window(plan: &Plan, row: &ResourcesRow, change: Option<(Page, Page)>) -> bool {
    plan.str(row.source) == exact_plan::page::SOURCE
        && plan
            .type_(row.ty)
            .fields
            .iter()
            .any(|i| match plan.str(plan.field(i).name) {
                "hasFocus" => change.is_none_or(|(a, b)| a.has_focus != b.has_focus),
                "visibilityState" => change.is_none_or(|(a, b)| a.hidden != b.hidden),
                "persisted" => change.is_none_or(|(a, b)| a.persisted != b.persisted),
                "restores" => change.is_none_or(|(a, b)| a.restores != b.restores),
                _ => false,
            })
}

pub fn project_with_page(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if plan.str(row.source) != exact_plan::page::SOURCE {
        return project(plan, row, facts);
    }
    project_page(plan, row, facts)
}

/// Use the same host selection for the page fact and the share command.
pub const NATIVE_SHARE: bool = cfg!(all(
    not(exact_core_no_std),
    any(exact_host_appkit, exact_android_share, target_os = "ios")
));

pub fn project_page(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if plan.str(row.source) != exact_plan::page::SOURCE || row.args.len != 0 || row.each.len != 0 {
        return None;
    }
    let page = facts.window_page.unwrap_or_default();
    let window_name = if cfg!(exact_host_appkit) { "main" } else { "" };
    #[cfg(any(exact_host_appkit, not(exact_core_product)))]
    let window_name = facts.window_name.as_deref().unwrap_or(window_name);
    project_record::<16>(plan, row.ty, |name, _| {
        Some(match name {
            "name" => Value::str(window_name),
            "canShare" if NATIVE_SHARE => Value::Bool(true),
            "canSharePictures" if NATIVE_SHARE => Value::Bool(cfg!(any(
                exact_host_appkit,
                exact_android_share_pictures,
                target_os = "ios"
            ))),
            // Apple hosts set this field themselves. The build selects both on Android.
            "canShareFiles" if cfg!(all(exact_android_share, exact_share_files)) => {
                Value::Bool(true)
            }
            #[cfg(exact_video_picture)]
            "pictureInPictureEnabled" => Value::Bool(facts.floats_video),
            #[cfg(any(not(exact_core_product), exact_scene_capture))]
            "screenCaptured" => Value::Bool(facts.screen_captured),
            "platform" => Value::str(
                plan.page_platform()
                    .unwrap_or(exact_plan::page::HOST_PLATFORM),
            ),
            _ => page.field(name)?,
        })
    })
}

pub const PRODUCTION: &str = "production";

fn project_delivery(plan: &Plan, ty: TypesId, d: &DeliveryFacts) -> Option<Value> {
    project_record::<16>(plan, ty, |name, _| {
        Some(match name {
            "stream" => Value::str(&d.stream),
            "seq" => Value::Number(d.seq as f64),
            "embeddedSeq" => Value::Number(d.embedded_seq as f64),
            "staged" => Value::Bool(d.staged),
            PRODUCTION => Value::Bool(d.production?),
            #[cfg(any(not(exact_core_product), exact_delivery_check))]
            "checkStatus" => Value::str(DELIVERY_CHECK_STATES.get(d.check_status as usize)?),
            #[cfg(any(
                exact_update_refusals,
                not(any(exact_core_product, exact_android_delivery))
            ))]
            "refusedReason" => Value::str(&d.refused.0),
            #[cfg(any(
                exact_update_refusals,
                not(any(exact_core_product, exact_android_delivery))
            ))]
            "refusedSeq" => Value::Number(d.refused.1 as f64),
            "sunset" => Value::str(&d.sunset),
            "interpreted" => Value::list(d.interpreted.iter().map(|s| Value::str(s)).collect()),
            "compatibilityId" => Value::str(&d.compatibility_id),
            "version" => Value::str(&d.version),
            "buildNumber" => Value::str(&d.build_number),
            _ => return None,
        })
    })
}

/// The answer of a host that keeps no activity. The host tells `linked` apart from it.
const NO_ACTIVITIES: &str = r#"{"activities":[],"frequentPushesEnabled":false,"pushToStartActivities":[],"pushToStartToken":null}"#;

/// Whether the JSON gives every field of `exactActivities()` or `placedWidgets(…)` that the plan
/// declares.
pub fn admits_answer(plan: &Plan, source: &str, json: &str) -> bool {
    let record = match source {
        "exactActivities" => Record::Activities(false),
        exact_plan::PLACED_WIDGETS => Record::Placements,
        _ => return false,
    };
    plan.resources
        .iter()
        .filter(|row| plan.str(row.source) == source)
        .all(|row| JsonReader::run(plan, Some(row.ty), json, record, false).is_some())
}

fn project_activities(plan: &Plan, ty: TypesId, facts: &HostFacts) -> Option<Value> {
    let text = facts.activities_json.as_deref().unwrap_or(NO_ACTIVITIES);
    JsonReader::run(
        plan,
        Some(ty),
        text,
        Record::Activities(facts.activities_linked),
        true,
    )
}

/// The record that a browser gives, so one shape reads the same on every host.
#[cfg(exact_visible_visits)]
fn navigation_record(entries: &[RouteAllocation]) -> String {
    let mut out = String::from("{\"entries\":[");
    for (index, e) in entries.iter().enumerate() {
        let comma = if index == 0 { "" } else { "," };
        let RouteAllocation {
            visit,
            interactive,
            width,
        } = e;
        out += &alloc::format!(
            r#"{comma}{{"id":"{visit}","interactive":{interactive},"width":{width}}}"#
        );
    }
    out + "]}"
}

fn project_surface(plan: &Plan, ty: TypesId, text: Option<&str>) -> Option<Value> {
    if plan.type_(ty).kind != TypeKind::Record {
        return None;
    }
    match text {
        None => zero(plan, ty),
        Some(text) => JsonReader::run(plan, Some(ty), text, Record::Surface, true),
    }
}

#[derive(Clone, Copy)]
enum Record {
    Surface,
    Activities(bool),
    Placements,
}

struct JsonReader<'a> {
    plan: &'a Plan,
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    record: Record,
    build: bool,
    scratch: String,
    items: Vec<Value>,
}

impl<'a> JsonReader<'a> {
    fn run(
        plan: &'a Plan,
        ty: Option<TypesId>,
        text: &'a str,
        record: Record,
        build: bool,
    ) -> Option<Value> {
        let mut r = Self {
            plan,
            text,
            bytes: text.as_bytes(),
            at: 0,
            record,
            build,
            scratch: String::new(),
            items: Vec::new(),
        };
        r.ws();
        if r.peek()? != b'{' {
            return None;
        }
        let val = r.value(ty, 0, 0)?;
        r.ws();
        (r.at == r.bytes.len()).then_some(val)
    }
    fn ws(&mut self) {
        while self.at < self.bytes.len()
            && matches!(self.bytes[self.at], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.at += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }
    fn lit(&mut self, s: &[u8]) -> Option<()> {
        self.bytes[self.at..]
            .starts_with(s)
            .then(|| self.at += s.len())
    }
    fn more(&mut self, close: u8) -> Option<bool> {
        self.ws();
        let b = self.peek()?;
        (b == b',' || b == close).then(|| {
            self.at += 1;
            b == b','
        })
    }
    fn keep(&self, f: impl FnOnce() -> Value) -> Value {
        if self.build {
            f()
        } else {
            Value::Unit
        }
    }
    fn value(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        if json_depth > MAX_JSON_DEPTH || type_depth > MAX_JSON_DEPTH {
            return None;
        }
        self.ws();
        let row = ty.map(|t| self.plan.type_(t));
        match (row.map(|r| r.kind), self.peek()?) {
            (Some(TypeKind::Option), b'n') => self.lit(b"null").map(|()| Value::NONE),
            (Some(TypeKind::Option), _) => self
                .value(Some(row?.elem?), json_depth, type_depth + 1)
                .map(|v| self.keep(|| Value::some(v))),
            (None | Some(TypeKind::Record), b'{') => self.object(ty, json_depth, type_depth),
            (None | Some(TypeKind::List), b'[') => self.array(ty, json_depth, type_depth),
            (Some(TypeKind::String), b'"') if self.build || !row?.fields.is_empty() => {
                let row = row?;
                let s = self.str_span::<true>()?.unwrap_or(&self.scratch);
                let ok = row.fields.is_empty()
                    || row
                        .fields
                        .iter()
                        .any(|f| self.plan.str(self.plan.field(f).name) == s);
                ok.then(|| self.keep(|| Value::str(s)))
            }
            (None | Some(TypeKind::String), b'"') => self.str_span::<false>().map(|_| Value::Unit),
            (None | Some(TypeKind::Number), b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            (None | Some(TypeKind::Bool), b't') => self.lit(b"true").map(|()| Value::Bool(true)),
            (None | Some(TypeKind::Bool), b'f') => self.lit(b"false").map(|()| Value::Bool(false)),
            (None | Some(TypeKind::Unit), b'n') => self.lit(b"null").map(|()| Value::Unit),
            _ => None,
        }
    }
    fn array(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        let base = self.items.len();
        let elem = match ty {
            Some(t) => Some(self.plan.type_(t).elem?),
            None => None,
        };
        self.at += 1;
        self.ws();
        let mut count = 0usize;
        if self.peek() == Some(b']') {
            self.at += 1;
        } else {
            loop {
                let v = self.value(elem, json_depth + 1, type_depth + 1)?;
                count += 1;
                if self.build && ty.is_some() {
                    self.items.push(v);
                }
                if !self.more(b']')? {
                    break;
                }
            }
        }
        let Some(ty) = ty else {
            return Some(Value::Unit);
        };
        if self.plan.list_length_violation(ty, count).is_some() {
            return None;
        }
        Some(if self.build {
            Value::List(exact_plan::Items::from(self.items.drain(base..)))
        } else {
            Value::Unit
        })
    }
    fn object(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        let base = self.items.len();
        let fields = ty.map_or(&[][..], |t| {
            let range = self.plan.type_(t).fields;
            &self.plan.fields[range.start as usize..][..range.len as usize]
        });
        if self.build && !fields.is_empty() {
            self.items.resize(base + fields.len(), Value::Unit);
        }
        let mut hint = 0usize;
        let find_field = |key: &str, hint: &mut usize| -> Option<usize> {
            let pos = match fields.get(*hint) {
                Some(f) if self.plan.str(f.name) == key => *hint,
                _ => fields.iter().position(|f| self.plan.str(f.name) == key)?,
            };
            *hint = pos + 1;
            Some(pos)
        };
        let linked = match self.record {
            Record::Activities(val) if json_depth == 0 => {
                find_field("linked", &mut 0).map(|i| (i, val))
            }
            _ => None,
        };
        if let Some((i, val)) = linked {
            if self.plan.type_(fields[i].ty).kind != TypeKind::Bool {
                return None;
            }
            if self.build {
                self.items[base + i] = Value::Bool(val);
            }
        }
        // Keep up to eight borrowed keys outside the field mask before spilling.
        let mut mask = 0u64;
        let (mut small, mut small_len) = ([""; 8], 0usize);
        let mut extras = BTreeSet::new();
        let mut seen = usize::from(linked.is_some());
        self.at += 1;
        self.ws();
        if self.peek() == Some(b'}') {
            self.at += 1;
        } else {
            loop {
                self.ws();
                let span = self.str_span::<true>()?;
                self.ws();
                self.lit(b":")?;
                let matched = find_field(span.unwrap_or(&self.scratch), &mut hint);
                if let Some(i) = matched.filter(|&i| i < 64) {
                    if mask & (1u64 << i) != 0 {
                        return None;
                    }
                    mask |= 1u64 << i;
                } else if let Some(s) =
                    span.filter(|_| extras.is_empty() && small_len < small.len())
                {
                    if small[..small_len].contains(&s) {
                        return None;
                    }
                    small[small_len] = s;
                    small_len += 1;
                } else {
                    extras.extend(small[..small_len].iter().copied().map(Cow::Borrowed));
                    small_len = 0;
                    let k = span.map_or_else(|| Cow::Owned(self.scratch.clone()), Cow::Borrowed);
                    if !extras.insert(k) {
                        return None;
                    }
                }
                if let Some(i) = matched.filter(|&i| linked.is_none_or(|(slot, _)| slot != i)) {
                    seen += 1;
                    let value = self.value(Some(fields[i].ty), json_depth + 1, type_depth + 1)?;
                    if self.build {
                        self.items[base + i] = value;
                    }
                } else {
                    self.value(None, json_depth + 1, 0)?;
                }
                if !self.more(b'}')? {
                    break;
                }
            }
        }
        if seen < fields.len()
            && (!matches!(self.record, Record::Surface) || type_depth == MAX_JSON_DEPTH)
        {
            return None;
        }
        if !self.build || ty.is_none() {
            return Some(Value::Unit);
        }
        if seen < fields.len() {
            for (i, field) in fields.iter().enumerate() {
                let set = if i < 64 {
                    mask & (1u64 << i) != 0
                } else {
                    let name = self.plan.str(field.name);
                    small[..small_len].contains(&name) || extras.contains(name)
                };
                if !set {
                    self.items[base + i] = zero(self.plan, field.ty)?;
                }
            }
        }
        Some(Value::Record(exact_plan::Items::from(
            self.items.drain(base..),
        )))
    }
    fn str_span<const COLLECT: bool>(&mut self) -> Option<Option<&'a str>> {
        json_string::<COLLECT>(self.text, &mut self.at, &mut self.scratch)
    }
    fn digits(&mut self) -> Option<()> {
        let s = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        (self.at > s).then_some(())
    }
    fn number(&mut self) -> Option<f64> {
        const POW10: [f64; 23] = [
            1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
            1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
        ];
        let start = self.at;
        let neg = self.peek() == Some(b'-');
        self.at += usize::from(neg);
        let (mut sig, mut digits) = (0u64, 0usize);
        let mut push = |c, skip_zero: bool| {
            if skip_zero && digits == 0 && c == b'0' {
                return;
            }
            if digits < 16 {
                sig = sig * 10 + u64::from(c - b'0');
            }
            digits += 1;
        };
        match self.peek()? {
            b'0' => self.at += 1,
            b'1'..=b'9' => {
                while let Some(c @ b'0'..=b'9') = self.peek() {
                    push(c, false);
                    self.at += 1;
                }
            }
            _ => return None,
        }
        let mut frac = 0usize;
        if self.peek() == Some(b'.') {
            self.at += 1;
            while let Some(c @ b'0'..=b'9') = self.peek() {
                push(c, true);
                frac += 1;
                self.at += 1;
            }
            if frac == 0 {
                return None;
            }
        }
        let has_exp = matches!(self.peek(), Some(b'e' | b'E'));
        if has_exp {
            self.at += 1;
            self.at += usize::from(matches!(self.peek(), Some(b'+' | b'-')));
            self.digits()?;
        }
        if !has_exp && digits <= 15 && frac < POW10.len() {
            let v = (sig as f64) / POW10[frac];
            return Some(if neg { -v } else { v });
        }
        let n = self.text[start..self.at].parse::<f64>().ok()?;
        n.is_finite().then_some(n)
    }
}

#[cfg(test)]
mod tests;
