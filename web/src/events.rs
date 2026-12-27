//! Every generated event has a web disposition. Only reached attachment mechanisms ship.
use crate::control_emission::{
    choose, disabled_guard, optional, pick, select, select_template, RowHooks,
};
use exact_plan::{BindingsRow, EventKind, HandlersRow, NodesId, NodesRow, Plan};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Carried {
    /// Fixed arguments need no specialization for controls, windows or data flow.
    Fixed(&'static [&'static str]),
    Focus,
    None,
    Text,
    Composition,
    Control,
    Selection,
    Checked,
    Files,
    /// The values of a `select multiple`, read before the state sets the selection again.
    Choices,
    Number,
    Key,
    Scroll,
    Location,
    ImageError,
    /// A drop, and whether its target takes only files, only text or both.
    Drag(DropTokens),
    /// The `ClipboardEvent` of a paste, with its HTML only where the app reads it.
    Paste(bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Attachment {
    Listener,
    /// A listener of what an image, a frame, a video or a sound reports. It can report before the page's script runs.
    Media,
    Capture,
    Hover,
    Pointer,
    Frame,
    Resize,
    Edge,
    Intersection,
    Navigation,
    Form,
    HeightDrag,
    LayoutPan,
    Gesture,
    Reorder,
    Window,
    /// `copy` and `paste` of the focused element, which the document hears.
    Clipboard,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lowered {
    pub dom: &'static str,
    pub inline: bool,
    pub carried: Carried,
    pub attachment: Attachment,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    Lowered(Lowered),
    Refused(&'static str),
}

/// As in a browser, a copy has no data until the action writes the clipboard.
const COPY_ARGS: &[&str] = &["['',[]]"];
const COPY_HTML_ARGS: &[&str] = &["['',[],null]"];
const IMAGE_LOAD_ARGS: &[&str] = &["[e.target.naturalWidth,e.target.naturalHeight]"];
const POINTER_ARGS: &[&str] = &["pointerPayload(e)"];
const TEXT_POINTER_ARGS: &[&str] = &["pointerPayload(e,true)"];
const INTERSECTION_ARGS: &[&str] = &["[e.isIntersecting,e.intersectionRatio]"];
macro_rules! picked {
    () => {
        "e.picked.map(f=>[f.path,f.name,f.type,f.size,f.width??null,f.height??null,f.duration??null])"
    };
}
macro_rules! dragged {
    ($items:literal) => {
        concat!(
            "[e.offsetX,e.offsetY,",
            picked!(),
            ",e.shiftKey,e.ctrlKey,e.altKey,e.metaKey,e.clientX,e.clientY,e.types,",
            $items,
            ",e.dropEffect]"
        )
    };
}
const DRAG_ARGS: &[&str] = &[dragged!("[]")];
const DROP_TEXT_ARGS: &[&str] = &[dragged!("e.items")];
const TRANSFORM_RELEASE_ARGS: &[&str] = &[
    "e.detail[0]",
    "e.detail[1]",
    "e.detail[2]",
    "e.detail[3]",
    "e.detail[4]",
    "e.detail[5]",
];
const TRANSFORM_GEOMETRY_ARGS: &[&str] =
    &["e.detail[0]", "e.detail[1]", "e.detail[2]", "e.detail[3]"];
const PAN_RELEASE_ARGS: &[&str] = &["e.detail[0]", "e.detail[1]", "e.detail.slice(2,5)"];
const MEDIA_TIME_ARGS: &[&str] = &["Number.isFinite(e.target?.currentTime)?e.target.currentTime:0"];
const MEDIA_DURATION_ARGS: &[&str] = &["Number.isFinite(e.target?.duration)?e.target.duration:0"];
const MEDIA_ERROR_ARGS: &[&str] = &["e.message??e.mediaError??mediaErrorCode(e.target)"];
// Dispatch on the handler so the browser inverts the entire transform chain,
// even when a descendant received the click.
macro_rules! press_point {
    ($target:literal) => {
        concat!(
            "((t,m)=>(t.dispatchEvent(m),[m.offsetX,m.offsetY]))(",
            $target,
            ",new MouseEvent('exactoffset',{clientX:e.clientX,clientY:e.clientY}))"
        )
    };
}

const MOUSE_ARGS: &[&str] =
    &["[!!e.shiftKey,!!e.ctrlKey,!!e.altKey,!!e.metaKey,e.clientX??0,e.clientY??0,e.detail??0]"];
pub(crate) const WITHIN: &str = "FocusEvent.within";
const FOCUS_IDS: &str = "[e.target.id??'',e.relatedTarget?.id||null]";

#[rustfmt::skip]
#[deny(unreachable_patterns)]
pub(crate) const fn disposition(kind: EventKind) -> Disposition {
    use EventKind as E;
    match kind {
        E::Press => Disposition::Lowered(Lowered { dom: "click", inline: true, carried: Carried::Fixed(MOUSE_ARGS), attachment: Attachment::Listener }),
        E::Change => Disposition::Lowered(Lowered { dom: "change", inline: false, carried: Carried::Control, attachment: Attachment::Listener }),
        E::Hover => Disposition::Lowered(Lowered { dom: "pointerenter", inline: false, carried: Carried::Fixed(&["e.type==='pointerenter'", "hoverBox(e)"]), attachment: Attachment::Hover }),
        E::Focus => Disposition::Lowered(Lowered { dom: "focus", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Blur => Disposition::Lowered(Lowered { dom: "blur", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Key => Disposition::Lowered(Lowered { dom: "keydown", inline: false, carried: Carried::Key, attachment: Attachment::Listener }),
        E::Submit => Disposition::Lowered(Lowered { dom: "submit", inline: false, carried: Carried::None, attachment: Attachment::Form }),
        E::Load => Disposition::Lowered(Lowered { dom: "load", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Message => Disposition::Lowered(Lowered { dom: "message", inline: false, carried: Carried::Fixed(&["e.data==null?'':String(e.data)"]), attachment: Attachment::Listener }),
        E::Contextmenu => Disposition::Lowered(Lowered { dom: "contextmenu", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Listener }),
        E::Dblclick => Disposition::Lowered(Lowered { dom: "dblclick", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Gesture }),
        E::Swiperight => Disposition::Lowered(Lowered { dom: "swiperight", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
        E::Scroll => Disposition::Lowered(Lowered { dom: "scroll", inline: false, carried: Carried::Scroll, attachment: Attachment::Frame }),
        E::Navigate => Disposition::Lowered(Lowered { dom: "navigate", inline: false, carried: Carried::Location, attachment: Attachment::Navigation }),
        E::Heightrelease => Disposition::Lowered(Lowered { dom: "heightrelease", inline: false, carried: Carried::Fixed(&["e.height", "e.velocity"]), attachment: Attachment::HeightDrag }),
        E::Transformgeometry => Disposition::Lowered(Lowered { dom: "transformgeometry", inline: false, carried: Carried::Fixed(TRANSFORM_GEOMETRY_ARGS), attachment: Attachment::Gesture }),
        E::Transformrelease => Disposition::Lowered(Lowered { dom: "transformrelease", inline: false, carried: Carried::Fixed(TRANSFORM_RELEASE_ARGS), attachment: Attachment::Gesture }),
        E::Reorderdrop => Disposition::Lowered(Lowered { dom: "reorderdrop", inline: false, carried: Carried::Fixed(&["e.item", "e.before", "[e.from,e.to]"]), attachment: Attachment::Reorder }),
        E::Reachstart => Disposition::Lowered(Lowered { dom: "reachstart", inline: false, carried: Carried::None, attachment: Attachment::Edge }),
        E::Delete => Disposition::Refused("delete needs its own web delivery mechanism"),
        E::Reachend => Disposition::Lowered(Lowered { dom: "reachend", inline: false, carried: Carried::None, attachment: Attachment::Edge }),
        E::Loadedmetadata => Disposition::Lowered(Lowered { dom: "loadedmetadata", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Durationchange => Disposition::Lowered(Lowered { dom: "durationchange", inline: false, carried: Carried::Fixed(MEDIA_DURATION_ARGS), attachment: Attachment::Media }),
        E::Timeupdate => Disposition::Lowered(Lowered { dom: "timeupdate", inline: false, carried: Carried::Fixed(MEDIA_TIME_ARGS), attachment: Attachment::Media }),
        E::Play => Disposition::Lowered(Lowered { dom: "play", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Playing => Disposition::Lowered(Lowered { dom: "playing", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Pause => Disposition::Lowered(Lowered { dom: "pause", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Ended => Disposition::Lowered(Lowered { dom: "ended", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Waiting => Disposition::Lowered(Lowered { dom: "waiting", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Seeking => Disposition::Lowered(Lowered { dom: "seeking", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Seeked => Disposition::Lowered(Lowered { dom: "seeked", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Ratechange => Disposition::Lowered(Lowered { dom: "ratechange", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Volumechange => Disposition::Lowered(Lowered { dom: "volumechange", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Error => Disposition::Lowered(Lowered { dom: "error", inline: false, carried: Carried::Fixed(MEDIA_ERROR_ARGS), attachment: Attachment::Media }),
        E::Canplay => Disposition::Lowered(Lowered { dom: "canplay", inline: false, carried: Carried::None, attachment: Attachment::Media }),
        E::Pancancel => Disposition::Lowered(Lowered { dom: "pancancel", inline: false, carried: Carried::None, attachment: Attachment::LayoutPan }),
        E::Pan => Disposition::Lowered(Lowered { dom: "pan", inline: false, carried: Carried::Fixed(&["e.detail[0]", "e.detail[1]"]), attachment: Attachment::LayoutPan }),
        E::Select => Disposition::Lowered(Lowered { dom: "select", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Refresh => Disposition::Lowered(Lowered { dom: "refresh", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Input => Disposition::Lowered(Lowered { dom: "input", inline: true, carried: Carried::Text, attachment: Attachment::Listener }),
        E::Cancel => Disposition::Lowered(Lowered { dom: "cancel", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Panrelease => Disposition::Lowered(Lowered { dom: "panrelease", inline: false, carried: Carried::Fixed(PAN_RELEASE_ARGS), attachment: Attachment::LayoutPan }),
        E::Pointerdown => Disposition::Lowered(Lowered { dom: "pointerdown", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointerup => Disposition::Lowered(Lowered { dom: "pointerup", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointercancel => Disposition::Lowered(Lowered { dom: "pointercancel", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Pointermove => Disposition::Lowered(Lowered { dom: "pointermove", inline: false, carried: Carried::Fixed(POINTER_ARGS), attachment: Attachment::Pointer }),
        E::Copy => Disposition::Lowered(Lowered { dom: "copy", inline: false, carried: Carried::Fixed(COPY_ARGS), attachment: Attachment::Clipboard }),
        E::Cut => Disposition::Refused("cut needs its own web delivery mechanism"),
        E::Paste => Disposition::Lowered(Lowered { dom: "paste", inline: false, carried: Carried::Paste(false), attachment: Attachment::Listener }),
        E::Selectionchange => Disposition::Lowered(Lowered { dom: "selectionchange", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Beforeunload => Disposition::Lowered(Lowered { dom: "beforeunload", inline: false, carried: Carried::None, attachment: Attachment::Window }),
        E::Wheel => Disposition::Lowered(Lowered { dom: "wheel", inline: false, carried: Carried::Fixed(&["wheelPayload(e)"]), attachment: Attachment::Listener }),
        E::Drop => Disposition::Lowered(Lowered { dom: "drop", inline: false, carried: Carried::Drag(DropTokens::FILES), attachment: Attachment::Listener }),
        E::Resize => Disposition::Lowered(Lowered { dom: "resize", inline: false, carried: Carried::Fixed(&["e.width", "e.height"]), attachment: Attachment::Resize }),
        E::Seekbackward => Disposition::Refused("seekbackward needs its own web delivery mechanism"),
        E::Seekforward => Disposition::Refused("seekforward needs its own web delivery mechanism"),
        E::Seekto => Disposition::Refused("seekto needs its own web delivery mechanism"),
        E::Previoustrack => Disposition::Refused("previoustrack needs its own web delivery mechanism"),
        E::Nexttrack => Disposition::Refused("nexttrack needs its own web delivery mechanism"),
        E::Stop => Disposition::Refused("stop needs its own web delivery mechanism"),
        E::Fullscreenchange => Disposition::Lowered(Lowered { dom: "fullscreenchange", inline: false, carried: Carried::Fixed(&["e.target.getRootNode().fullscreenElement===e.target"]), attachment: Attachment::Listener }),
        E::Keyup => Disposition::Lowered(Lowered { dom: "keyup", inline: false, carried: Carried::Key, attachment: Attachment::Listener }),
        E::Keycapture => Disposition::Lowered(Lowered { dom: "keydown", inline: false, carried: Carried::Key, attachment: Attachment::Capture }),
        E::Intersect => Disposition::Lowered(Lowered { dom: "intersect", inline: false, carried: Carried::Fixed(INTERSECTION_ARGS), attachment: Attachment::Intersection }),
        E::Focusin => Disposition::Lowered(Lowered { dom: "focusin", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Focusout => Disposition::Lowered(Lowered { dom: "focusout", inline: false, carried: Carried::Focus, attachment: Attachment::Listener }),
        E::Close => Disposition::Lowered(Lowered { dom: "close", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Toggle => Disposition::Lowered(Lowered { dom: "toggle", inline: false, carried: Carried::Fixed(&["[e.oldState,e.newState]"]), attachment: Attachment::Listener }),
        E::Keyboardgeometrychange => Disposition::Refused("keyboardgeometrychange requires a host keyboard geometry source"),
        E::Scrollend => Disposition::Lowered(Lowered { dom: "scrollend", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Scrollsnapchange => Disposition::Lowered(Lowered { dom: "scrollsnapchange", inline: false, carried: Carried::Fixed(&["e.snapped"]), attachment: Attachment::Listener }),
        E::Beforeinput => Disposition::Lowered(Lowered { dom: "beforeinput", inline: false, carried: Carried::Selection, attachment: Attachment::Listener }),
        E::Midimessage => Disposition::Refused("midimessage needs its own web delivery mechanism"),
        E::Dragstart | E::Dragend => Disposition::Refused("dragstart and dragend need a web transfer source"),
        E::Dragenter => Disposition::Lowered(Lowered { dom: "dragenter", inline: false, carried: Carried::Fixed(DRAG_ARGS), attachment: Attachment::Listener }),
        E::Dragover => Disposition::Refused("the web does not send dragover. Use dragenter and dragleave to show where a file can be dropped"),
        E::Dragleave => Disposition::Lowered(Lowered { dom: "dragleave", inline: false, carried: Carried::Fixed(DRAG_ARGS), attachment: Attachment::Listener }),
        E::Currententrychange => Disposition::Refused("currententrychange needs its own web delivery mechanism"),
        E::Navigatesuccess => Disposition::Refused("navigatesuccess needs its own web delivery mechanism"),
        E::Navigateerror => Disposition::Refused("navigateerror needs its own web delivery mechanism"),
        E::Atompress => Disposition::Lowered(Lowered { dom: "atompress", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Listener }),
        E::Newwindow => Disposition::Refused("newwindow needs its own web delivery mechanism"),
        E::Download => Disposition::Refused("download needs its own web delivery mechanism"),
        E::Capture => Disposition::Refused("capture needs its own web delivery mechanism"),
        E::Userpromptopened => Disposition::Refused("userpromptopened needs its own web delivery mechanism"),
        E::Enterpictureinpicture => Disposition::Lowered(Lowered { dom: "enterpictureinpicture", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Leavepictureinpicture => Disposition::Lowered(Lowered { dom: "leavepictureinpicture", inline: false, carried: Carried::None, attachment: Attachment::Listener }),
        E::Pictureinpictureerror => Disposition::Lowered(Lowered { dom: "pictureinpictureerror", inline: false, carried: Carried::Fixed(&["e.detail"]), attachment: Attachment::Listener }),
        E::Historyswipe => Disposition::Refused("historyswipe needs its own web delivery mechanism"),
        E::Swipeleft => Disposition::Lowered(Lowered { dom: "swipeleft", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
        E::Compositionstart => Disposition::Lowered(Lowered { dom: "compositionstart", inline: false, carried: Carried::Composition, attachment: Attachment::Listener }),
        E::Compositionend => Disposition::Lowered(Lowered { dom: "compositionend", inline: false, carried: Carried::Composition, attachment: Attachment::Listener }),
        E::Scrolldragstart => Disposition::Refused("The web does not send `scrolldragstart`. Use `scroll` and `scrollend` here: they run while the content moves and once it has come to rest. Only Android and a standalone iOS app report the start of a drag."),
        E::Scrolldragend => Disposition::Refused("The web does not send `scrolldragend`. Use `scrollend` here: it runs once the content has come to rest, momentum included. Only Android reports that a finger let go or lost the touch."),
        E::Detentrelease => Disposition::Lowered(Lowered { dom: "detentrelease", inline: false, carried: Carried::Fixed(&["e.target", "e.velocity"]), attachment: Attachment::Gesture }),
        E::Longpress => Disposition::Lowered(Lowered { dom: "longpress", inline: false, carried: Carried::None, attachment: Attachment::Gesture }),
    }
}
pub(crate) fn admit(kind: EventKind) -> Result<Lowered, String> {
    admit_for(kind, false)
}
pub(crate) fn admit_for(kind: EventKind, window: bool) -> Result<Lowered, String> {
    if kind == EventKind::Reachstart && !window {
        return Err("reachstart needs an admitted windowed list with keyed rows".into());
    }
    match disposition(kind) {
        Disposition::Lowered(row) => Ok(row),
        Disposition::Refused(reason) => Err(reason.into()),
    }
}
pub(crate) fn on_control(mut row: Lowered, kind: &str) -> Lowered {
    if matches!(row.carried, Carried::Text | Carried::Control) {
        row.carried = match kind {
            "checkbox" => Carried::Checked,
            "file" => Carried::Files,
            "select multiple" => Carried::Choices,
            "range" => Carried::Number,
            _ => Carried::Text,
        };
    }
    row
}
pub(crate) fn on_text(plan: &Plan, mut row: Lowered) -> Lowered {
    if row.carried == Carried::Fixed(POINTER_ARGS) && plan.names_character() {
        row.carried = Carried::Fixed(TEXT_POINTER_ARGS);
    }
    row
}
/// Whether a file over the element can be over an element with `drop`.
fn meets_drop(plan: &Plan, id: NodesId) -> bool {
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    let around = mounts.ancestors(&plan.node(id));
    plan.nodes.iter().enumerate().any(|(site, node)| {
        let target = NodesId(site as u32);
        node.handlers
            .iter()
            .any(|h| plan.handler(h).event == EventKind::Drop)
            && (target == id || around.contains(&target) || mounts.ancestors(&node).contains(&id))
    })
}

fn is_field(node: &NodesRow) -> bool {
    node.node_type == exact_kernel_style::NodeType::TextInput as u8
}

/// Whether the focus can be on the element, or inside it outside a field, which keeps the
/// clipboard for itself.
fn takes_focus(plan: &Plan, id: NodesId) -> bool {
    use exact_kernel_style::NodeType::{Control, Pressable};
    let stops = |node: &NodesRow| {
        !is_field(node)
            && ([Control as u8, Pressable as u8].contains(&node.node_type)
                || exact_core_plan::binds_focus_or_link(plan, node))
    };
    if is_field(&plan.node(id)) {
        return false;
    }
    let mut index = exact_core_plan::ComponentCache::default();
    let mounts = exact_core_plan::Mounts::new(plan, &mut index);
    stops(&plan.node(id))
        || (plan.nodes.iter()).any(|node| stops(&node) && mounts.ancestors(&node).contains(&id))
}

/// Whether the document hears `paste` for an element that is no field.
pub(crate) fn pastes_outside(plan: &Plan) -> bool {
    (plan.handlers.iter()).any(|h| h.event == EventKind::Paste)
        && (plan.nodes.iter())
            .any(|node| !is_field(&node) && handles(plan, &node, EventKind::Paste))
}

/// An event that only some elements can hear, or whose record depends on the plan.
pub(crate) fn on_node(
    plan: &Plan,
    id: NodesId,
    kind: EventKind,
    mut row: Lowered,
) -> Result<Lowered, String> {
    let node = plan.node(id);
    let html = || exact_core_plan::paste_html_required(plan);
    if kind == EventKind::Paste {
        row.carried = Carried::Paste(html());
        if !exact_core_plan::hears_paste(plan, &node) {
            if !takes_focus(plan, id) {
                return Err("paste needs a `textarea`, a one-line text `input` or an element that takes the focus. Add `tabindex=0` to a grid or a canvas. Password, search and `multiple` inputs keep the browser's paste".into());
            }
            row.attachment = Attachment::Clipboard;
        }
    }
    if kind == EventKind::Copy {
        if !is_field(&node) && !takes_focus(plan, id) {
            return Err(
                "copy needs a text field or an element that takes the focus. Add `tabindex=0`"
                    .into(),
            );
        }
        if html() {
            row.carried = Carried::Fixed(COPY_HTML_ARGS);
        }
    }
    if kind == EventKind::Toggle && exact_core_plan::presentation::has_swipe(plan, &node) {
        return Err("the web has no swipe actions, so it reports no `toggle` for them. Remove `toggle` here and use explicit buttons".into());
    }
    if kind == EventKind::Error && exact_core_plan::file_input(plan, &node) {
        return Err("the web copies no files for a file input, so it reports no `error` for one. Remove `error` here, and report a failed read where the app's web module reads the files".into());
    }
    if kind == EventKind::Load && node.node_type == exact_kernel_style::NodeType::Image as u8 {
        row.carried = Carried::Fixed(IMAGE_LOAD_ARGS);
    }
    if kind == EventKind::Drop {
        row.carried = Carried::Drag(DropTokens::on(plan, &node));
        if let Some(why) = drops::refused(plan, &node) {
            return Err(why);
        }
    }
    if drags(&[kind]) && !meets_drop(plan, id) {
        return Err(format!(
            "{} needs a `drop` action on this element, around it or inside it",
            row.dom
        ));
    }
    Ok(row)
}
pub(crate) fn extended(kind: EventKind) -> bool {
    matches!(
        disposition(kind),
        Disposition::Lowered(Lowered { inline: false, .. })
    )
}
pub(crate) fn replace_once(
    source: &str,
    anchor: &str,
    replacement: &str,
) -> Result<String, String> {
    let hook = unique_hook(source, anchor)?;
    Ok([&source[..hook.start], replacement, &source[hook.end..]].concat())
}

pub(crate) fn unique_hook(source: &str, anchor: &str) -> Result<std::ops::Range<usize>, String> {
    let mut matches = source.match_indices(anchor);
    let (Some((at, _)), None) = (matches.next(), matches.next()) else {
        return Err(format!(
            "event attachment needs exactly one {anchor:?} hook; restore the DOM attachment seam"
        ));
    };
    Ok(at..at + anchor.len())
}

/// For scripts whose full-line comments are for the publisher alone.
pub(crate) fn compact_script(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    out.extend(
        source
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("//")),
    );
    out
}

pub(crate) trait Template {
    fn push_if(&mut self, enabled: bool, fragment: &str);
    fn push_script(&mut self, script: &str);
    fn patch(&mut self, anchor: &str, replacement: &str) -> Result<(), String>;
    fn patch_all(&mut self, rows: &[(&str, &str)]) -> Result<(), String>;
    fn before(&mut self, anchor: &str, code: &str) -> Result<(), String>;
    fn after(&mut self, anchor: &str, code: &str) -> Result<(), String>;
}

impl Template for String {
    fn push_script(&mut self, script: &str) {
        self.extend(script.lines().map(str::trim));
    }

    fn push_if(&mut self, enabled: bool, fragment: &str) {
        self.push_str(pick(enabled, fragment));
    }

    fn before(&mut self, anchor: &str, code: &str) -> Result<(), String> {
        self.insert_str(unique_hook(self, anchor)?.start, code);
        Ok(())
    }

    fn after(&mut self, anchor: &str, code: &str) -> Result<(), String> {
        self.insert_str(unique_hook(self, anchor)?.end, code);
        Ok(())
    }

    fn patch(&mut self, anchor: &str, replacement: &str) -> Result<(), String> {
        self.replace_range(unique_hook(self, anchor)?, replacement);
        Ok(())
    }

    fn patch_all(&mut self, rows: &[(&str, &str)]) -> Result<(), String> {
        for &(anchor, replacement) in rows {
            self.patch(anchor, replacement)?;
        }
        Ok(())
    }
}

/// Return the declarations for the turn and those needed during DOM dispatch.
pub(crate) fn parameters(
    plan: &Plan,
    h: &HandlersRow,
    row: Lowered,
    window: bool,
    within: Option<&str>,
) -> Result<(String, String), String> {
    let authored = h.args.len as usize;
    let count = (plan.action(h.action).params.len as usize)
        .checked_sub(authored)
        .ok_or("event arguments exceed action parameters")?;
    // The browser clears currentTarget after dispatch. A patch can defer the turn.
    if let Some(test) = within.filter(|_| row.carried == Carried::Focus && count == 1) {
        let value = "e.relatedTarget!=null&&e.currentTarget.contains(e.relatedTarget)";
        let capture = if test == "true" {
            format!("const p{authored}=[e.target.id??'',e.relatedTarget?.id||null,{value}];")
        } else {
            format!("const p{authored}={FOCUS_IDS};if({test})p{authored}[2]={value};")
        };
        return Ok((String::new(), capture));
    }
    let offsets = count > 0 && plan.reads_mouse_offsets(h);
    let prefix = arguments(row, count, window, offsets)?
        .iter()
        .enumerate()
        .map(|(i, v)| format!("const p{}={v};", authored + i))
        .collect();
    Ok((prefix, String::new()))
}

/// The runner appends carried values after authored arguments. Scroll always
/// carries two offsets, followed by its record only when the action declares it.
pub(crate) fn arguments(
    row: Lowered,
    count: usize,
    window: bool,
    offsets: bool,
) -> Result<Vec<&'static str>, String> {
    const INPUT_DETAIL: &str = "e.selection??((v,t)=>[e.target.value??t.value,!!(e.target.checked??t.checked),t.selectionStart??0,t.selectionEnd??0,t.selectionDirection??'none',v.inputType??'',v.data??null,!!v.cancelable,!!(v.isComposing||t.composing||t._eventComposing)])(e.raw??e,e.field??e.target)";
    let values: &[&str] = match row.carried {
        // A turn that loads another route can retry after currentTarget clears.
        Carried::Fixed(_) if offsets => &[concat!(
            "[!!e.shiftKey,!!e.ctrlKey,!!e.altKey,!!e.metaKey,e.clientX??0,e.clientY??0,e.detail??0,...(e.detail?e._point??=",
            press_point!("e.currentTarget??e.target"),
            ":[0,0])]"
        )],
        Carried::Fixed(values) => values,
        Carried::Focus => &[FOCUS_IDS],
        Carried::Composition => &[crate::control_emission::PAYLOAD, "[e.data]"],
        Carried::Selection => &[INPUT_DETAIL],
        Carried::None => &[],
        Carried::Location => &["e.location"],
        Carried::Text => &[crate::control_emission::PAYLOAD, INPUT_DETAIL],
        Carried::Files => &[picked!()],
        Carried::Choices => &["e.values", INPUT_DETAIL],
        Carried::Checked => &[crate::control_emission::CHECKED, INPUT_DETAIL],
        Carried::Number => &[crate::control_emission::NUMBER, INPUT_DETAIL],
        Carried::Control => &[crate::control_emission::CONTROL, INPUT_DETAIL],
        Carried::Key => &[
            "e.key",
            "[e.key,e.shiftKey,e.ctrlKey,e.altKey,e.metaKey,e.code,e.repeat,!!(e.isComposing||e.keyCode===229)]",
        ],
        Carried::ImageError => &["'error'"],
        Carried::Drag(tokens) if tokens.text => DROP_TEXT_ARGS,
        Carried::Drag(_) => DRAG_ARGS,
        Carried::Paste(false) => &["[e.text,e.picked.map(f=>f.path)]"],
        Carried::Paste(true) => &["[e.text,e.picked.map(f=>f.path),e.html]"],
        Carried::Scroll if window && count == 3 => &[
            "e.target.scrollLeft",
            "e.target.scrollTop",
            "[e.target.scrollLeft,e.target.scrollTop,e.target.scrollWidth,e.target.scrollHeight,e.target.clientWidth,e.target.clientHeight,e.firstVisibleKey,e.firstVisibleOffset]",
        ],
        Carried::Scroll => &[
            "e.target.scrollLeft",
            "e.target.scrollTop",
            "[e.target.scrollLeft,e.target.scrollTop,e.target.scrollWidth,e.target.scrollHeight,e.target.clientWidth,e.target.clientHeight,null,0]",
        ],
    };
    if count > values.len() {
        return Err(
            "event parameters need the carried value or record supported by their kind".into(),
        );
    }
    Ok(values[..count].to_vec())
}

pub(crate) fn event_field(kind: EventKind) -> String {
    attached_field(admit_for(kind, true).expect("admission checked the event row"))
}

/// The field of a handler on this element, which can decide how the event is heard.
pub(crate) fn node_field(plan: &Plan, id: NodesId, kind: EventKind) -> String {
    let row = admit_for(kind, true).expect("admission checked the event row");
    attached_field(on_node(plan, id, kind, row).unwrap_or(row))
}

fn attached_field(row: Lowered) -> String {
    format!(
        ",event:{}",
        serde_json::json!([row.dom, format!("{:?}", row.attachment)])
    )
}
#[path = "drops.rs"]
pub(crate) mod drops;
#[path = "reach.rs"]
pub(crate) mod reach;
use drops::DropTokens;
/// Keeps an event from the elements around its handler. They hear a press and its end too, unless
/// the action calls `stopPropagation()`.
pub(crate) fn stop(kind: EventKind) -> &'static str {
    let passes = matches!(
        kind,
        EventKind::Pointerdown | EventKind::Pointerup | EventKind::Pointercancel
    );
    pick(!passes, "e.stopPropagation();")
}
pub(crate) fn handles(plan: &Plan, node: &NodesRow, kind: EventKind) -> bool {
    node.handlers
        .iter()
        .any(|id| plan.handler(id).event == kind)
}
pub(crate) fn form(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == exact_kernel_style::NodeType::TextInput as u8
        && handles(plan, node, EventKind::Submit)
}
pub(crate) fn extended_events(
    mut nodes: impl Iterator<Item = NodesRow>,
    mut events: impl Iterator<Item = EventKind>,
) -> bool {
    const EXTENDED: &[EventKind] = &[
        EventKind::Dblclick,
        EventKind::Submit,
        EventKind::Select,
        EventKind::Selectionchange,
        EventKind::Compositionstart,
        EventKind::Compositionend,
        EventKind::Beforeinput,
        EventKind::Copy,
        EventKind::Paste,
        EventKind::Dragenter,
        EventKind::Dragleave,
        EventKind::Fullscreenchange,
        EventKind::Wheel,
        EventKind::Resize,
        EventKind::Intersect,
        EventKind::Pointerdown,
        EventKind::Pointermove,
        EventKind::Pointerup,
        EventKind::Pointercancel,
    ];
    nodes.any(|n| n.handlers.len > 1) || events.any(|event| EXTENDED.contains(&event))
}
pub(crate) fn kinds(plan: &Plan) -> Vec<EventKind> {
    plan.handlers.iter().map(|handler| handler.event).collect()
}
/// The names of the media events that the document sends to `node`. The events of a native view
/// and of a canvas come from their modules.
pub(crate) fn media(plan: &Plan, node: &NodesRow) -> Vec<&'static str> {
    use exact_kernel_style::NodeType::{Canvas, NativeView};
    if [NativeView as u8, Canvas as u8].contains(&node.node_type) {
        return vec![];
    }
    node.handlers
        .iter()
        .filter_map(|id| admit_for(plan.handler(id).event, true).ok())
        .filter(|row| row.attachment == Attachment::Media)
        .map(|row| row.dom)
        .collect()
}

/// Whether a field sends the presses on its atoms. The compiler admits them on a `text` and a
/// `textarea`.
pub(crate) fn presses_field(plan: &Plan) -> bool {
    let input = exact_kernel_style::NodeType::TextInput as u8;
    let press = EventKind::Atompress;
    plan.handlers.iter().any(|h| h.event == press)
        && (plan.nodes.iter()).any(|node| node.node_type == input && handles(plan, &node, press))
}

pub(crate) fn source_selection(plan: &Plan, node: &NodesRow) -> bool {
    use exact_kernel_style::NodeType;
    node.node_type != NodeType::Text as u8
        && node.node_type != NodeType::TextInput as u8
        && handles(plan, node, EventKind::Selectionchange)
        && node
            .bindings
            .iter()
            .any(|id| dataset_mentions(plan, &plan.binding(id), "markdown-source"))
}

pub(crate) fn selects_source(plan: &Plan) -> bool {
    plan.handlers
        .iter()
        .any(|h| h.event == EventKind::Selectionchange)
        && plan.nodes.iter().any(|node| source_selection(plan, &node))
}

/// Whether the plan has a `select multiple`. One on another route counts: a page can open that
/// route in place, with the event runtime it has.
pub(crate) fn chooses_several(plan: &Plan) -> bool {
    use exact_kernel_style::PropId;
    let holds = |node: &NodesRow, id: PropId, word: Option<&str>| {
        node.bindings.iter().map(|b| plan.binding(b)).any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == id as u16
                && word.is_none_or(|word| mentions(plan, &b, word))
        })
    };
    plan.nodes.iter().any(|node| {
        holds(&node, PropId::Multiple, None) && holds(&node, PropId::Type, Some("select"))
    })
}

pub(crate) fn dataset(binding: &BindingsRow) -> bool {
    binding.kind == exact_plan::BindingKind::Prop
        && binding.id == exact_kernel_style::PropId::Dataset as u16
}

pub(crate) fn dataset_mentions(plan: &Plan, binding: &BindingsRow, word: &str) -> bool {
    dataset(binding) && mentions(plan, binding, word)
}

pub(crate) fn mentions(plan: &Plan, binding: &BindingsRow, word: &str) -> bool {
    exact_plan::bytecode::instructions(plan.code(binding.expr)).any(|ins| {
        ins.is_ok_and(|i| {
            i.op == exact_plan::Opcode::Str && plan.str(exact_plan::StrId(i.args[0] as u32)) == word
        })
    })
}

pub(crate) fn layout_pan(plan: &Plan) -> bool {
    let has = |kind| plan.handlers.iter().any(|h| h.event == kind);
    has(EventKind::Pan)
        || (has(EventKind::Panrelease)
            && plan.nodes.iter().any(|node| {
                handles(plan, &node, EventKind::Panrelease)
                    && !exact_core_plan::presentation::has_gesture(plan, &node)
            }))
}

/// Whether a condition turns a layout pan on and off.
pub(crate) fn pan_switch(plan: &Plan) -> bool {
    (plan.strings.iter()).any(|s| s == contract_lower::dataset::PAN_KEY)
}

/// Whether a layout pan starts only near one side of its box.
pub(crate) fn pan_start(plan: &Plan) -> bool {
    (plan.strings.iter()).any(|s| s == contract_lower::dataset::PAN_START_KEY)
}

pub(crate) fn drags(kinds: &[EventKind]) -> bool {
    kinds.contains(&EventKind::Dragenter) || kinds.contains(&EventKind::Dragleave)
}

/// Whether an action takes the record of a file drag or its drop.
pub(crate) fn drag_record(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| {
        (h.event == EventKind::Drop || drags(&[h.event]))
            && plan.action(h.action).params.len > h.args.len
    })
}

/// Whether an action takes the box under the pointer.
pub(crate) fn hover_record(plan: &Plan) -> bool {
    plan.takes_event_record(EventKind::Hover, 1)
}

pub(crate) fn keyboard(kind: EventKind) -> bool {
    matches!(
        kind,
        EventKind::Key | EventKind::Keyup | EventKind::Keycapture
    )
}

/// Capture before activation can move the handler. A child may have its own role.
pub(crate) fn hold_point(offsets: bool) -> String {
    optional(offsets, || {
        let point = press_point!("h");
        format!(
            "if(e.detail){{const h=e.target.closest?.('[data-exact-point]');if(h)e._point={point};}}"
        )
    })
}

pub(crate) fn replay_click(mouse: bool, offsets: bool) -> &'static str {
    if offsets {
        return "dispatchEvent(Object.assign(new MouseEvent('click',e),{_point:e._point}))";
    }
    choose(mouse, "dispatchEvent(new MouseEvent('click',e))", "click()")
}

pub(crate) fn menu_record(plan: &Plan, handler: &HandlersRow) -> bool {
    handler.event == EventKind::Contextmenu
        && plan.action(handler.action).params.len > handler.args.len
}

pub(crate) fn key_record(plan: &Plan, handler: &HandlersRow) -> bool {
    keyboard(handler.event) && plan.action(handler.action).params.len > handler.args.len + 1
}

pub(crate) fn modal_keys(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| keyboard(h.event))
        && plan.bindings.iter().any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_kernel_style::PropId::SemanticTag as u16
                && mentions(plan, &b, "dialog")
        })
}

pub(crate) fn root_capture(plan: &Plan) -> bool {
    let capture = EventKind::Keycapture;
    plan.handlers.iter().any(|h| h.event == capture)
        && plan
            .nodes
            .iter()
            .any(|n| n.parent.is_none() && handles(plan, &n, capture))
}

pub(crate) const ROOT_CAPTURE: &str = "if(row.event[1]==='Capture')n._keyCapture=run;";

pub(crate) fn hover(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| h.event == EventKind::Hover)
}
pub(crate) fn refresh_style(plan: &Plan, css: &mut String) {
    css.push_if(plan.handlers.iter().any(|h| h.event == EventKind::Refresh), "[data-exact-pull]{overscroll-behavior-y:contain}[data-exact-pull=ready],[data-exact-refreshing=true]{box-shadow:inset 0 3px currentColor}");
}
pub(crate) fn direct_form_runtime() -> String {
    runtime_for(
        &[EventKind::Submit],
        false,
        false,
        false,
        false,
        &RowHooks::plain(),
    )
}
pub(crate) fn runtime_for_plan(
    plan: &Plan,
    multi: bool,
    input: bool,
    early: String,
    press_keys: bool,
    fieldset: bool,
) -> String {
    runtime_for(
        &kinds(plan),
        multi,
        input,
        false,
        false,
        &RowHooks {
            retired_events: hover(plan),
            root_capture: root_capture(plan),
            modal_keys: modal_keys(plan),
            bound_dialog: contract::binds_dialog(plan),
            press_keys,
            layout_pan: layout_pan(plan),
            pan_start: pan_start(plan),
            pan_switch: pan_switch(plan),
            fieldset,
            source_selection: selects_source(plan),
            choices: chooses_several(plan),
            field_press: presses_field(plan),
            menu_pointer: plan.handlers.iter().any(|h| menu_record(plan, &h)),
            character: plan.names_character(),
            primary: plan.names_primary(),
            paste_outside: pastes_outside(plan),
            drag_record: drag_record(plan),
            drop_tokens: DropTokens::of(plan),
            hover_record: hover_record(plan),
            paste_html: exact_core_plan::paste_html_required(plan),
            early_media: early,
            page_events: crate::page_scroll::events(plan),
            settle_cancelled_input: plan.router.is_none(),
            ..RowHooks::plain()
        },
    )
}
const DIALOG_CLOSE: &str = "n.addEventListener('close',e=>{if(e.target===n&&!n.open)run(e)});";
const INPUT_START: &str = "if(row.event[0]==='input'){n.onbeforeinput=()=>{n._eventEnding=false};n.addEventListener('compositionstart',()=>{n._eventEnding=false;n._eventComposing=true";
const INPUT_COMMIT: &str = "});n.addEventListener('compositionend',e=>{n._eventComposing=false;";
const INPUT_END: &str = "});n.addEventListener('input',e=>{if(e.isComposing||n._eventComposing)return;if(n._eventEnding){n._eventEnding=false;return}run(e)});return;}";
fn runtime_for(
    kinds: &[EventKind],
    multi: bool,
    input: bool,
    owned: bool,
    routed: bool,
    hooks: &RowHooks,
) -> String {
    let controls = hooks.control_dispatch;
    let retire = hooks.retired_events;
    let attachments: Vec<_> = kinds
        .iter()
        .copied()
        .filter(|k| {
            multi
                || extended(*k)
                || ((input || hooks.file_input) && *k == EventKind::Input)
                || (hooks.native_views && *k == EventKind::Press)
        })
        .filter_map(|k| admit_for(k, true).ok().map(|row| row.attachment))
        .collect();
    let has = |kind| attachments.contains(&kind);
    let hover = has(Attachment::Hover);
    let pointers = has(Attachment::Pointer);
    let window = has(Attachment::Window);
    let blur = retire && focus_loss(kinds);
    let focusout = retire && kinds.contains(&EventKind::Focusout);
    let mut removal = String::new();
    removal.push_if(kinds.contains(&EventKind::Wheel), include_str!("wheel.js"));
    let resize = kinds.contains(&EventKind::Resize);
    removal.push_if(resize, include_str!("resize.js"));
    let intersect = kinds.contains(&EventKind::Intersect);
    if intersect {
        removal.push_str(&compact_script(include_str!("intersect.js")));
    }
    if pointers || (hooks.menu_pointer && kinds.contains(&EventKind::Contextmenu)) {
        let owner = pick(pointers, "pointerOwner??");
        let payload = include_str!("pointer-payload.js").replace("/*pointer.owner*/", owner);
        let payload = select_template(&payload, "character", hooks.character);
        removal.push_str(&select_template(&payload, "primary", hooks.primary));
        removal.push_if(hooks.character, include_str!("character-range.js"));
    }
    if pointers {
        removal.push_str(&compact_script(include_str!("pointer.js")));
    }
    let ownership = retire && (routed || owned);
    if ownership {
        removal.push_str(if routed {
            "function retireOwner(){const visit=published?.stack.at(-1)?.[0];return()=>routeTop()[0]===visit;}"
        } else {
            "const retireOwner=()=>()=>!hidden;"
        });
    }
    removal.push_if(blur, "let retiredBlur;function releaseBlur(){const blur=retiredBlur;retiredBlur=undefined;if(blur)queueMicrotask(blur);}");
    if retire {
        let focus = optional(blur, || {
            let (owner, guard) = if ownership {
                (",owns=retireOwner()", "owns()&&")
            } else {
                ("", "")
            };
            if focusout {
                // Retirement walks parents first. Replay only listeners that could not
                // receive the native event on this branch, after the turn commits.
                let save = choose(
                    hooks.focus_path,
                    "out.push(e=>{e.currentTarget=p;p._retireOut(e)})",
                    "out.push(p._retireOut.bind(p))",
                );
                let kind = pick(hooks.focus_path, "type:'focusout',");
                format!(
                    r#"if(node===document.activeElement){{
                    const out=[];
                    for(let p=node;p?._retired;p=p.parentElement)
                        if(p._retireOut){save};
                    const blur=node._retireBlur{owner};
                    if(blur||out.length)retiredBlur=()=>{{
                        {guard}blur?.call(node,{{target:node,stopPropagation(){{}}}});
                        const e={{{kind}target:node,relatedTarget:null,stopPropagation(){{this.cancelBubble=true}}}};
                        for(const run of out)if({guard}!e.cancelBubble)run(e);
                    }};
                }}"#
                )
            } else {
                format!("if(node._retireBlur&&document.activeElement===node){{const blur=node._retireBlur{owner};retiredBlur=()=>{guard}blur.call(node,{{target:node,stopPropagation(){{}}}});}}")
            }
        });
        let release = if pointers { "retirePointer(node);" } else { "" };
        let pointer = match (hover, ownership) {
            (true, true) => "retireHover(node,retireOwner);",
            (true, false) => "retireHover(node);",
            _ => "",
        };
        let unobserve = pick(resize, "retireResize(node);");
        let unseen = pick(intersect, "retireIntersection(node);");
        let unlisten = if window { "node._offWindow?.();" } else { "" };
        let clear_end = pick(
            kinds.contains(&EventKind::Compositionend),
            "node._composition=null;",
        );
        let picture = pick(
            ownership && picture_lifecycle(kinds),
            "if(node.localName==='video')node._pictureOwner=retireOwner();",
        );
        removal.push_str(&format!("function retireEvents(node){{node._retired=true;{clear_end}{picture}{focus}{release}{pointer}{unobserve}{unseen}{unlisten}for(const child of node.children??node._slots.values())retireEvents(child);}}"));
    }
    if attachments.is_empty() {
        return removal;
    }
    removal.push_if(
        hooks.focus_path,
        r#"function stopFocus(e){
        for(let p=e.currentTarget.parentElement;p&&p!==r;p=p.parentElement)
            if(p['_within'+e.type])return;
        e.stopPropagation();
    }"#,
    );
    let mut out = String::from("function attachEvent(n,row){");
    out.push_if(
        hooks.focus_path,
        "if('within'in row)n['_within'+row.event[0]]=row.within;",
    );
    out.push_if(
        hooks.text_input,
        "if(n._control&&row.event[0]==='input')return;",
    );
    out.push_str(if multi {
        "const id=row.event.join(':');(n._events??={})[id]=row.press;"
    } else {
        "n._eventRun=row.press;"
    });
    let live = if retire { "!n._retired&&" } else { "" };
    if has(Attachment::Form) {
        let form_live = if retire { "&&!n._retired" } else { "" };
        let submit = if routed && hooks.ordered {
            "const run=n._submitRun;if(run){e.preventDefault();run.call(n,e)}"
        } else {
            "e.preventDefault();n._submitRun(e)"
        };
        let owner = if owned { "regionState.submit=" } else { "" };
        out=format!("r.addEventListener('submit',{owner}e=>{{const n=e.target.matches('[data-submit]')?e.target:e.target.querySelector('[data-submit]');if(n&&r.isConnected&&r.contains(n){form_live}){{{submit}}}}});")+&out;
        out.push_str("if(row.event[1]==='Form'){n._submitRun=row.press;n.setAttribute('data-submit','');return;}");
    }
    if has(Attachment::Navigation) {
        let mark = choose(
            hooks.retain_events,
            "if(n.dataset.routeNavigate!=='')n.dataset.routeNavigate='';",
            "n.setAttribute('data-route-navigate','');",
        );
        out.push_str("if(row.event[1]==='Navigation'){n._navigateRun=row.press;");
        out.push_str(mark);
        out.push_str("return;}");
    }
    if has(Attachment::Edge) {
        let edge = reach::runtime(
            hooks.window_reach,
            hooks.contained_reach,
            retire,
            hooks.window_measured_reach,
            kinds.contains(&EventKind::Reachstart),
            hooks.window_margin.0,
            hooks.window_margin.1,
            hooks.exits,
        );
        out = edge + &out;
        out.push_str("if(row.event[1]==='Edge'){");
        out.push_if(multi, "n._eventRun=row.press;");
        out.push_str("listEdge(n,row);return;}");
    }
    let attach = choose(
        multi,
        "if((n._eventAttached??=new Set()).has(id))return;n._eventAttached.add(id);",
        "if(n._eventAttached)return;n._eventAttached=true;",
    );
    // A window scroll callback belongs to the list state the continuation replaces.
    let attach = if owned && hooks.window_scroll {
        format!("if(row.event[1]!=='Frame'||!windowLists.get(n)?.scrollRecord){{{attach}}}")
    } else {
        attach.to_owned()
    };
    let call = choose(multi, "n._events[id]", "n._eventRun");
    let mut guard = String::new();
    // A video's event bubbles to the player even when only the video fills the screen.
    guard.push_if(
        kinds.contains(&EventKind::Fullscreenchange),
        "(e.type!=='fullscreenchange'||e.target===n)&&",
    );
    // Keep the modal boundary for this event even if a handler closes the dialog.
    if hooks.modal_keys {
        // WebKit can release a key on the button that closed the dialog.
        let selector = choose(
            kinds.contains(&EventKind::Keyup),
            "e.type==='keyup'?'dialog:is(:modal,:not([open],:popover-open))':'dialog:modal'",
            "'dialog:modal'",
        );
        guard.push_str(&format!(
            "(e.type!=='keydown'&&e.type!=='keyup'||(e._keyModal??=e.target?.closest?.({selector}))?.contains(n)!==false)&&"
        ));
    }
    // Autofill sends a keydown and a keyup that are plain events and name no key.
    guard.push_if(
        kinds.iter().any(|kind| keyboard(*kind)),
        "!(/^key/.test(e.type)&&e.key==null)&&",
    );
    // A consumed key can unmount its sheet before bubbling to the next route.
    guard.push_if(
        routed && kinds.contains(&EventKind::Key),
        "!(e.type==='keydown'&&e.defaultPrevented&&e.target?.isConnected===false)&&",
    );
    let dispatch = match (controls, hooks.text_input) {
        (Some(true), true) => format!("controlRun(n,e,{call})"),
        (Some(true), false) => format!("controlRun(n,e,e=>{call}(e))"),
        _ => format!("{call}(e)"),
    };
    out.push_if(
        kinds.contains(&EventKind::Blur) && (retire || hooks.route_blur && !multi),
        "if(row.event[0]==='blur')n._retireBlur=row.press;",
    );
    out.push_if(
        focusout,
        "if(row.event[0]==='focusout')n._retireOut=row.press;",
    );
    out.push_if(
        kinds.contains(&EventKind::Error),
        "if(row.event[0]==='error')n._mediaError=row.press;",
    );
    use EventKind::{Blur, Change, Focus, Hover, Key, Load, Message, Press, Submit};
    const MODULE_EVENTS: &[EventKind] = &[
        Press, Change, Hover, Focus, Blur, Key, Submit, Load, Message,
    ];
    out.push_if(hooks.native_views && kinds.iter().any(|kind| MODULE_EVENTS.contains(kind)), "const mv=row.press.moduleEvent?'exact:event:'+row.press.moduleEvent:{click:'press',change:'change',pointerenter:'hover',focus:'focus',blur:'blur',keydown:'key',submit:'submit',load:'load',message:'message'}[row.event[0]];if(mv)(n._modEvents??={})[mv]=row.press;");
    if hooks.text_input && controls == Some(true) {
        out.push_str(&format!("{attach}const run=e=>{guard}{dispatch};"));
    } else {
        out.push_str(&format!(
            "{attach}const run=e=>{{if(r.isConnected&&r.contains(n)&&{live}{call}){guard}{dispatch}}};"
        ));
    }
    if retire && picture_lifecycle(kinds) {
        // A pending operation can settle after removal. Keep its failure on the
        // original player and accept only trusted browser events for entry and exit.
        let owns = pick(ownership, "&&n._pictureOwner?.()");
        out.push_str(&format!(
            r#"
            if(row.event[0]==='pictureinpictureerror')n._pictureError=e=>{{
                if(r.isConnected{owns}){call}(e);
            }};
            if(row.event[0]==='enterpictureinpicture'||row.event[0]==='leavepictureinpicture'){{
                n.addEventListener(row.event[0],e=>{{
                    if(!n._retired)run(e);
                    else if(e.isTrusted&&r.isConnected{owns}){call}(e);
                }});
                return;
            }}"#
        ));
    }
    if controls.is_some() && !hooks.text_input {
        out.push_str("if(n._control&&(row.event[0]==='input'||row.event[0]==='change'))return;");
    } else if controls.is_none() && (input || multi) && kinds.contains(&EventKind::Input) {
        let selection_edit = hooks.settle_cancelled_input && multi;
        out.push_str(INPUT_START);
        if selection_edit && hooks.unbound_multi_input {
            out.push_str(&crate::control_emission::owned(";n._eventBefore=n.value"));
        }
        out.push_str(INPUT_COMMIT);
        if selection_edit {
            out.push_str(&crate::control_emission::owned(if hooks.unbound_multi_input {
                "n._eventEnding=true;const prior=n._eventBefore;delete n._eventBefore;if(e.data!==''||n.value!==(n.model??prior))run(e)"
            } else {
                "n._eventEnding=true;if(e.data!==''||n.value!==n.model)run(e)"
            }));
        } else if hooks.settle_cancelled_input {
            out.push_str(&crate::control_emission::owned(
                "n._eventEnding=true;if(e.data!=='')run(e);else if(n.model!=null&&n.value!==n.model)n.value=n.model",
            ));
        } else {
            out.push_str("run(e);n._eventEnding=true");
        }
        out.push_str(INPUT_END);
    }
    out.push_if(hooks.route_blur && kinds.contains(&EventKind::Blur), "if(row.event[0]==='blur'){n.addEventListener('blur',e=>e.isTrusted?routeFieldEvent(e,run):run(e),row.event[1]==='Capture');return;}");
    let starts = kinds.contains(&EventKind::Compositionstart);
    if kinds.contains(&EventKind::Compositionend) {
        // Managed fields can deliver inside finish, before releasing a held write.
        // An app that hears the start always hears the end.
        let lost = choose(
            starts,
            crate::control_emission::LOST_END,
            "n._composition=null",
        );
        // `run` drops the events of a field that the app has disabled since the start.
        let deliver = if starts {
            format!(
                "(n._starts?e=>{{if(r.isConnected&&r.contains(n)&&!n._retired){call}?.(e)}}:run)"
            )
        } else {
            "run".to_owned()
        };
        out.push_str(&crate::control_emission::owned(&format!(
            "if(row.event[0]==='compositionend'){{\
             const end=e=>{{if(!n._composition)return;\
             n._composition=null;{deliver}({{target:{{value:n.value}},data:e.data,stopPropagation:()=>e.stopPropagation()}});}};\
             {early}n.addEventListener('compositionstart',()=>{{n._composition={{end}}}});\
             n.addEventListener('focusout',()=>{{if(!document.hidden){lost};}});\
             n.addEventListener('compositionend',end);return;}}",
            early = pick(starts, "if(n._began)n._composition={end};"),
        )));
    }
    if starts {
        out.push_str(&crate::control_emission::owned(&compact_script(
            include_str!("composition-start.js"),
        )));
    }
    if hooks.choices {
        removal.push_str(&compact_script(include_str!("choices.js")));
        out.push_str(
            "if(row.event[0]==='change'&&n.type==='select-multiple'){attachChoices(n,run);return;}",
        );
    }
    let selects = kinds.contains(&EventKind::Selectionchange) || kinds.contains(&EventKind::Select);
    if selects {
        removal.push_if(hooks.source_selection, include_str!("source-selection.js"));
        removal.push_str(&select_template(
            include_str!("selection.js"),
            "source",
            hooks.source_selection,
        ));
        out.push_str("if(row.event[0]==='selectionchange'||row.event[0]==='select'){attachSelection(n,row.event[0],run);return;}");
    }
    removal.push_if(
        selects || hooks.character,
        include_str!("reader-selection.js"),
    );
    out.push_if(
        resize,
        "if(row.event[1]==='Resize'){observeElement(n,run);return;}",
    );
    if kinds.contains(&EventKind::Close) {
        out.push_str("if(row.event[0]==='close'){");
        if hooks.bound_dialog {
            out.push_str(&compact_script(include_str!("dialog-close.js")));
        } else {
            out.push_str(DIALOG_CLOSE);
        }
        out.push_str("return;}");
    }
    if !hooks.page_events.is_empty() {
        removal.push_str(&hooks.page_events);
        out.push_str("if((row.event[0]==='scroll'||row.event[0]==='scrollend')&&n.hasAttribute('data-exact-scroll-document'))attachPage(n,row.event[0],run);");
    }
    if kinds.contains(&EventKind::Scrollend) {
        // Deliver the last coalesced scroll offset before the end event.
        out.push_str("if(row.event[0]==='scrollend'){n.addEventListener('scrollend',e=>requestAnimationFrame(()=>run(e)));return;}");
    }
    if kinds.contains(&EventKind::Scrollsnapchange) {
        removal.push_str(&compact_script(include_str!("snap-change.js")));
        out.push_str("if(row.event[0]==='scrollsnapchange'){attachSnap(n,run);return;}");
    }
    if kinds.contains(&EventKind::Refresh) {
        removal.push_str(include_str!("refresh.js"));
        out.push_str("if(row.event[0]==='refresh'){attachRefresh(n,run);return;}");
    }
    if kinds.contains(&EventKind::Atompress) {
        removal.push_str(&compact_script(&select_template(
            include_str!("atom-press.js"),
            "field",
            hooks.field_press,
        )));
        out.push_str("if(row.event[0]==='atompress'){attachAtomPress(n,run);return;}");
    }
    if has(Attachment::Frame) {
        out.push_str("if(row.event[1]==='Frame'){");
        out.push_if(hooks.window_scroll, "const state=windowLists.get(n);if(state?.scrollRecord){state.reportScroll=run;return;}");
        out.push_str("let pending=false;n.addEventListener('scroll',()=>{if(pending)return;pending=true;requestAnimationFrame(()=>{pending=false;run({target:n,stopPropagation(){}})})");
        out.push_if(hooks.after_scroll, ";viewportAfterScroll()");
        out.push_str("},{passive:true});return;}");
    }
    out.push_if(
        pointers,
        "if(row.event[1]==='Pointer'){attachPointer(n,row.event[0],run);return;}",
    );
    if window {
        // A detached document can miss the row retirement walk.
        out.push_str("if(row.event[1]==='Window'){const type=row.event[0],h=e=>n.isConnected?run(e):n._offWindow();n._offWindow=()=>removeEventListener(type,h);addEventListener(type,h);return;}");
    }
    // Capture runs before the listener of the Markdown editor, which still needs the event.
    out.push_if(
        kinds.contains(&EventKind::Beforeinput),
        "if(row.event[0]==='beforeinput'){n.addEventListener('beforeinput',raw=>run({target:n,raw,preventDefault:()=>raw.preventDefault(),stopPropagation(){}}),true);return;}",
    );
    let pastes = kinds.contains(&EventKind::Paste);
    let outside = pastes && hooks.paste_outside;
    let copies = kinds.contains(&EventKind::Copy);
    if outside || copies {
        let script = select_template(include_str!("clipboard.js"), "paste", outside);
        removal.push_str(&compact_script(&select_template(&script, "copy", copies)));
        let read = choose(
            outside,
            "row.event[0]==='paste'?readPaste(n,run):run",
            "run",
        );
        out.push_str(&format!(
            "if(row.event[1]==='Clipboard'){{(n._clipboard??={{}})[row.event[0]]={read};return;}}"
        ));
    }
    if pastes {
        let script = select_template(include_str!("paste.js"), "clipboard", outside);
        removal.push_str(&compact_script(&select_template(
            &script,
            "html",
            hooks.paste_html,
        )));
        out.push_str("if(row.event[0]==='paste'){attachPaste(n,run);return;}");
    }
    let drag = drags(kinds);
    removal.push_str(&hooks.drop_tokens.scripts(hooks.drag_record, drag));
    if drag {
        out.push_str("if(row.event[0]==='dragenter'||row.event[0]==='dragleave'){(n._drag??={})[row.event[0]]=run;return;}");
    }
    if kinds.contains(&EventKind::Drop) {
        // During dragover the browser exposes the types but protects the files.
        out.push_str("if(row.event[0]==='drop'){");
        out.push_if(drag, "(n._drag??={}).drop=true;");
        out.push_str(if hooks.drop_tokens.listed {
            "const takes=e=>(e._drop??=n)===n&&e.dataTransfer&&dropFits(e,n);n.addEventListener('dragover',e=>{if(takes(e))e.preventDefault()});n.addEventListener('drop',e=>{if(takes(e)){e.preventDefault();run(e)}});return;}"
        } else {
            "n.addEventListener('dragover',e=>{if(e.dataTransfer?.types.includes('Files'))e.preventDefault()});n.addEventListener('drop',e=>{if(e.dataTransfer?.files.length){e.preventDefault();run(e)}});return;}"
        });
    }
    out.push_if(
        intersect,
        "if(row.event[1]==='Intersection'){observeIntersection(n,run);return;}",
    );
    if hover {
        removal.push_str(include_str!("hover.js"));
        removal.push_if(hooks.hover_record, include_str!("hover-box.js"));
        out.push_str(&format!("if(row.event[1]==='Hover'){{const deliver=e=>{call}?.call(n,e),sample=e=>queueHover(n,deliver,e);n.addEventListener(row.event[0],sample);n.addEventListener('pointerleave',sample);return;}}"));
    }
    removal.push_if(
        hooks.layout_pan || kinds.contains(&EventKind::Heightrelease),
        include_str!("drag-velocity.js"),
    );
    if hooks.layout_pan {
        if hooks.pan_start {
            removal.push_str(&compact_script(include_str!("pan-start.js")));
        }
        let pan = disabled_guard(include_str!("layout-pan.js"), hooks.fieldset);
        let parts = [("start", hooks.pan_start), ("switch", hooks.pan_switch)];
        removal.push_str(&select(&pan, &parts));
        out.push_str("if(row.event[1]==='LayoutPan'){const type=row.event[0];if(type==='panrelease'&&n.dataset.exactGesture!==undefined)n.$panrelease=(...detail)=>run({detail,stopPropagation(){}});else attachLayoutPan(n,type,run);return;}");
    } else if kinds.contains(&EventKind::Panrelease) {
        out.push_str("if(row.event[1]==='LayoutPan'){n.$panrelease=(...detail)=>run({detail,stopPropagation(){}});return;}");
    }
    if kinds.contains(&EventKind::Heightrelease) {
        removal.push_str(&disabled_guard(
            include_str!("height-drag.js"),
            hooks.fieldset,
        ));
        out.push_str("if(row.event[1]==='HeightDrag'){if(n.dataset.exactGesture!==undefined){n.$heightrelease=(h,v)=>run({stopPropagation(){},height:h,velocity:v});return;}attachHeightDrag(n,run);return;}");
    }
    out.push_if(has(Attachment::Gesture) || has(Attachment::Reorder), "if(row.event[1]==='Gesture'){const k=row.event[0];const h=(...a)=>run({stopPropagation(){},detail:a,target:a[0],velocity:a[1],height:a[0]});if(k==='swiperight')n.$swipe=h;else if(k==='swipeleft')n.$swipeleft=h;else if(k==='detentrelease')n.$detentrelease=h;else if(k==='transformrelease')n.$trelease=h;else if(k==='transformgeometry')n.$tgeometry=h;else if(k==='dblclick')n.$dblclick=h;else if(k==='longpress')n.$longpress=h;else if(k==='heightrelease')n.$heightrelease=h;return;}if(row.event[1]==='Reorder'){n.$reorderdrop=(item,before,ev)=>run({stopPropagation(){},item,before,from:ev?.from??'',to:ev?.to??''});return;}");
    if hooks.root_capture && has(Attachment::Capture) {
        // Rows can attach before insertion. Check the current children at dispatch
        // so a removed row never leaves a listener on the document.
        // route-keys.js already delivers body keys to the active navigation host.
        let route = pick(hooks.client_shell, "if(e.target!==r||!n._navigateRun)");
        removal.push_str(&format!(
            "if(r===document.body)document.addEventListener('keydown',e=>{{\
             if((e.target===r||e.target===document.documentElement)&&r.isConnected&&!r.querySelector('dialog:modal'))\
             for(const n of [...r.children]){route}n._keyCapture?.(e)}},true);"
        ));
        out.push_str(ROOT_CAPTURE);
    }
    // The attachments finish first.
    out.push_str(&hooks.early_media);
    out.push_str("n.addEventListener(row.event[0],");
    // A short key handler stops propagation implicitly. A stopped key still
    // gets its default action unless the handler canceled it.
    if hooks.press_keys && (kinds.contains(&Key) || kinds.contains(&EventKind::Keycapture)) {
        out.push_str("e=>{run(e);if(e.cancelBubble&&e.type==='keydown')(n.closest('[data-exact-tabs],[data-exact-inst]')??n.getRootNode())._exactPress?.(e)}");
    } else {
        out.push_str(choose(hooks.text_input, "run", "e=>{run(e)}"));
    }
    out.push_str(",row.event[1]==='Capture');}");
    removal + &out
}
pub(crate) fn picture_lifecycle(kinds: &[EventKind]) -> bool {
    kinds.contains(&EventKind::Enterpictureinpicture)
        || kinds.contains(&EventKind::Leavepictureinpicture)
        || kinds.contains(&EventKind::Pictureinpictureerror)
}

pub(crate) fn focus_loss(kinds: &[EventKind]) -> bool {
    kinds.contains(&EventKind::Blur) || kinds.contains(&EventKind::Focusout)
}

pub(crate) fn guard_patch(dom: &str) -> Result<String, String> {
    // Enter once per patch, including a list's own patch outside the root turn.
    // Descending into an ordinary child stays inside the same guard.
    replace_once(
        &dom.replace("patch(node,row.children)", "patchRows(node,row.children)"),
        "function patch(",
        concat!(
            "let patching=0;function patch(...args){patching++;",
            "try{patchRows(...args)}finally{patching--}}function patchRows(",
        ),
    )
}

pub(crate) fn retirement_turn(
    mut runtime: String,
    hover: bool,
    blur: bool,
    dialog: bool,
) -> Result<String, String> {
    let reset = format!(
        "{}{}",
        if blur { "retiredBlur=undefined;" } else { "" },
        if hover { "retiredHover=undefined;" } else { "" }
    );
    let blur = if blur { "releaseBlur();" } else { "" };
    // The staged focus actions must be queued before a removed node's blur.
    let (before, after) = if dialog { ("", blur) } else { (blur, "") };
    let release = format!("{before}{}", if hover { "releaseHover();" } else { "" });
    runtime.patch_all(&[
        ("/*events.begin*/", reset.as_str()),
        ("/*events.commit*/", release.as_str()),
        ("/*events.after-dialog*/", after),
        ("/*events.refuse*/", reset.as_str()),
    ])?;
    Ok(runtime)
}

/// Keep press/input output byte-identical when a plan reaches no new mechanism.
pub(crate) fn wire(
    plan: &Plan,
    multi: bool,
    runtime: &str,
    anchor: &str,
    early: String,
    press_keys: bool,
    fieldset: bool,
) -> Result<String, String> {
    let helper = runtime_for_plan(plan, multi, true, early, press_keys, fieldset);
    if helper.is_empty() {
        return Ok(runtime.into());
    }
    Ok(helper + &replace_once(runtime, anchor, &attachment(multi, anchor, false, false))?)
}

fn attachment(multi: bool, click: &str, retain_events: bool, native_views: bool) -> String {
    let clear = match (native_views, retain_events) {
        (true, _) => "if(!row.nativeView&&node.onclick)",
        (_, true) => "if(node.onclick)",
        _ => "",
    };
    let events = optional(multi, || {
        format!("if(row.events){{for(const event of row.events)attachEvent(node,event);{clear}node.onclick=null;node._press=null;}}else ")
    });
    format!("{events}if(row.event)attachEvent(node,row);else{{{click}}}")
}

pub(crate) fn row_wire(
    kinds: &[EventKind],
    cold: bool,
    multi: bool,
    _input: bool,
    rows: &RowHooks,
    inert: &str,
    routed: bool,
) -> Result<(String, String), String> {
    let helper = runtime_for(kinds, multi, false, cold, routed, rows);
    let mut click = rows.click.to_owned();
    click.push_if(
        rows.retain_events,
        "if(node.onclick!==(row.press?node._door:null))",
    );
    click.push_if(rows.native_views, "if(!row.nativeView)");
    click.push_str("node.onclick=row.press?node._door:null;");
    if rows.native_views || rows.file_input || kinds.iter().any(|kind| multi || extended(*kind)) {
        click = attachment(multi, &click, rows.retain_events, rows.native_views);
    }
    Ok((helper, rows.runtime("", &click, inert)?))
}
