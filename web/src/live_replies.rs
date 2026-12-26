//! Declared, opt-in web replies (LLP 1016.000 and 1264.002 D4).
use crate::events::Template;
use crate::projection::{nodes, props};
use crate::resource::quote;
use crate::resource::sources::{keyed, shares_answers, tracks_inputs};
use crate::routes::select_template;
use crate::{census::Census, plan::Plan};
use base64::Engine;
use exact_kernel_style::PropId;
use exact_plan::{ActionsId, Code, StrId};
use exact_plan_kernel_helpers::{bridge, decorations};
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[cfg(test)]
pub(crate) const AUTHOR_OPTIONS: [&str; 6] = [
    "links",
    "paragraphs",
    "preview",
    "source",
    "source-selection",
    "tables",
];

/// The lines of a styled Markdown field. An author's sheet overrides the layer.
/// A tab needs room for its least width before a stop, which a fixed-width font leaves only after
/// a narrower space. Firefox counts the stops of a right-to-left line from its left edge, so its
/// marker is a box, in which the End key of Chromium would stop.
const LINES: &str = "@layer{\
[data-exact-editor]:empty::before{display:inline-block}\
[data-exact-line]{--exact-bars:calc(14px*var(--exact-quote,0));\
padding-inline-start:calc(var(--exact-bars) + 40px*var(--exact-level,0));\
background:var(--exact-bar,none 0)/var(--exact-bars) 100% no-repeat,\
var(--exact-rule,none) 0/100% 1px no-repeat content-box}\
[data-exact-level]{--exact-hang:1.5em;text-indent:calc(-1*var(--exact-hang))}\
[data-exact-line=ordered]{--exact-hang:2.5em}\
[data-exact-line]:not([data-exact-quote])>[data-exact-marker]{opacity:.62}\
[data-exact-marker]{word-spacing:-.5ch}\
[data-exact-marker]::after{content:'\\9';tab-size:var(--exact-hang);word-spacing:0}\
@supports(-moz-appearance:none){[data-exact-marker]{display:inline-block;min-width:var(--exact-hang);text-indent:0;word-spacing:0}\
[data-exact-marker]::after{content:none}}\
[contenteditable=plaintext-only]>:is([data-exact-line=task],[data-exact-line=done])>[data-exact-marker]{cursor:pointer}\
[data-exact-quote]{opacity:.62;--exact-bar:repeating-linear-gradient(90deg,currentColor 0 3px,transparent 3px 14px) 0}\
[data-exact-quote]:dir(rtl){--exact-bar:repeating-linear-gradient(-90deg,currentColor 0 3px,transparent 3px 14px) 100%}\
[data-exact-line=done]>:not([data-exact-marker]){text-decoration:line-through}\
[data-exact-line=fence],[data-exact-line=code]{background-color:color-mix(in srgb,currentColor 8%,transparent)}\
[data-exact-line=rule]{--exact-rule:linear-gradient(currentColor,currentColor)}\
[data-exact-line=rule]>span{color:transparent}}";

#[derive(Default, Clone)]
pub(crate) struct Replies {
    pub live: bool,
    pub editor: bool,
    styled: bool,
    pub handle_sites: BTreeSet<usize>,
    /// A field draws atoms.
    pub atoms: bool,
    /// A field has `atompress`.
    pub field_press: bool,
    /// The texts that draw atoms.
    pub atom_texts: BTreeSet<usize>,
    pub markdown_editor: bool,
    pub sites: BTreeSet<usize>,
    reader_inputs: HashSet<Code>,
    sends: bool,
    // Baking an earlier app resource can change the request index of a stream.
    streams: BTreeMap<StrId, contract::ResolvedStream>,
}
fn callbacks(stream: &contract::ResolvedStream) -> [Option<ActionsId>; 3] {
    [Some(stream.on_event), stream.on_open, stream.on_end]
}

/// Whether a source sends on the socket of a stream.
fn sends(plan: &Plan) -> bool {
    (plan.fetches.iter()).any(|f| plan.str(f.method) == contract_syntax::SourceForm::Socket.word())
}

impl Replies {
    fn handles(&self) -> bool {
        !self.handle_sites.is_empty()
    }

    /// Whether the reader in the page draws atoms.
    pub fn reads_atoms(&self) -> bool {
        !self.sites.is_disjoint(&self.atom_texts)
    }

    pub fn upgrades(&self) -> bool {
        self.atoms || self.handles()
    }

    pub fn upgrade_row(&self) -> &'static str {
        match (self.atoms, self.handles()) {
            (true, true) => "(row.atoms||row.handles)",
            (_, true) => "row.handles",
            _ => "row.atoms",
        }
    }

    // Parse only after reconciliation has identified the current keyed element.
    pub fn patch(&self, mut dom: String, cold_patch: bool) -> Result<String, String> {
        let anchor = "if(row.text!==undefined){";
        let create = "document.createElement(row.tag)";
        if self.upgrades() {
            dom.before(create, &format!("{}?styledEditor():", self.upgrade_row()))?;
        }
        for (used, project) in [
            (self.atoms, "if(row.atoms)syncAtoms(node,row);else "),
            (self.handles(), "if(row.handles)node._styled?.sync();else "),
        ] {
            if used {
                dom.before(anchor, project)?;
                if cold_patch {
                    // The editor owns its spans even during adoption by position.
                    dom.before("if(row.text===undefined", project)?;
                }
            }
        }
        if self.styled {
            dom.before(
                create,
                "row.tag==='textarea'&&'data-exact-editor' in row.attrs?styledEditor():",
            )?;
            dom.before(anchor, "if(node._styled)node._styled.sync();else ")?;
        }
        if !self.sites.is_empty() {
            dom.before(anchor, "if(row.reader)patchMarkdown(node,row);else ")?;
        }
        Ok(dom)
    }

    pub fn style(&self, css: &mut String) {
        // The label wraps with the words around it.
        css.push_if(!self.atom_texts.is_empty(), "[data-exact-atom]{border-radius:1em;padding-inline:.35em;background:color-mix(in srgb,currentColor 14%,transparent);-webkit-box-decoration-break:clone;box-decoration-break:clone}");
        css.push_if(
            !self.atom_texts.is_empty() || self.field_press,
            "[data-exact-atom-press]{cursor:pointer}",
        );
        css.push_if(self.atoms, "[data-exact-editor] [data-exact-atom]{display:inline-block;white-space:pre;border-radius:1em;padding-inline:.35em;background:color-mix(in srgb,currentColor 14%,transparent)}");
        css.push_if(self.handles(), "@media (any-hover:hover){:where([data-exact-block-handles][contenteditable=plaintext-only]){\
            box-sizing:border-box;padding-inline-start:28px;--exact-padding-inline-start:28px;\
            &:dir(ltr){--exact-padding-left:28px}&:dir(rtl){--exact-padding-right:28px}}}");
        css.push_if(self.styled || self.upgrades(), "[data-exact-editor][contenteditable]{white-space:pre-wrap;overflow-wrap:anywhere}[data-exact-editor][contenteditable]:empty::before{content:attr(placeholder);color:GrayText;pointer-events:none}");
    }

    pub fn select_reader(&mut self, site: usize, text: Code) {
        self.sites.insert(site);
        self.reader_inputs.insert(text);
    }

    pub fn reads_live_markdown(&self, codes: &[Code]) -> bool {
        !self.reader_inputs.is_empty() && codes.iter().any(|code| self.reader_inputs.contains(code))
    }

    pub fn enabled(&self) -> bool {
        self.reads() || !self.streams.is_empty()
    }
    /// Whether the page runs the live Markdown reader, whose Wasm its policy admits.
    pub fn reads(&self) -> bool {
        self.editor || !self.sites.is_empty()
    }
    pub fn streams(&self, name: StrId) -> bool {
        self.streams.contains_key(&name)
    }
    // Keyed readers and editors follow the current document. Streams still
    // require a standalone entry with a single subscription lifetime.
    pub fn has_streams(&self) -> bool {
        !self.streams.is_empty()
    }
    /// Whether a stream reads a value from each line.
    fn reads_ndjson(&self) -> bool {
        self.streams.values().any(|s| s.ndjson)
    }
    /// The first resource that follows a stream.
    pub fn stream(&self) -> Option<StrId> {
        self.streams.keys().next().copied()
    }
    /// The actions that the stream of this resource runs.
    pub fn stream_actions(&self, name: StrId) -> impl Iterator<Item = ActionsId> + '_ {
        let stream = self.streams.get(&name);
        stream.into_iter().flat_map(callbacks).flatten()
    }
    /// Keep what the nodes and the resources of one page use.
    pub fn select(&mut self, page: &Plan) {
        let areas = |prop| {
            (page.nodes.iter().enumerate())
                .any(|(i, node)| nodes::textarea(page, &node) && props::has_prop(page, i, prop))
        };
        let shown = |site: &usize| props::has_prop(page, *site, PropId::Markup);
        self.sites.retain(shown);
        if self.sites.is_empty() {
            self.reader_inputs.clear();
        }
        self.handle_sites.retain(shown);
        self.markdown_editor &= areas(PropId::Markup);
        self.atoms &= areas(PropId::Atoms);
        self.editor = self.markdown_editor || self.atoms;
        self.styled &= self.editor;
        self.streams
            .retain(|name, _| page.resources.iter().any(|row| row.name == *name));
        self.sends = sends(page);
    }
    pub fn actions(&self) -> impl Iterator<Item = ActionsId> + '_ {
        self.streams
            .values()
            .flat_map(|s| callbacks(s).into_iter().flatten())
    }
    pub fn read(
        manifest: &serde_json::Value,
        plan: &Plan,
        map: &contract::SourceMap,
        development: bool,
    ) -> Result<Self, String> {
        let mut result = Self::default();
        if let Some(value) = manifest.get("web_live_markdown") {
            result.live = value
                .as_bool()
                .ok_or("web_live_markdown must be a boolean")?;
        }
        for (i, node) in plan.nodes.iter().enumerate() {
            let area = nodes::textarea(plan, &node);
            let markdown = props::has_prop(plan, i, PropId::Markup);
            result.markdown_editor |= area && markdown;
            if area && markdown && crate::expr::dataset::block_handles(plan, i)? {
                result.handle_sites.insert(i);
            }
            let Some(kinds) = props::direct(plan, i, PropId::Atoms) else {
                continue;
            };
            if !area && crate::markup::preview_paragraph(plan, i) {
                return Err("A column with `data-markdown-source` needs the source of each paragraph as written. Remove `atoms` from the text in it.".into());
            }
            let kinds: Vec<serde_json::Value> =
                serde_json::from_str(kinds).map_err(|e| e.to_string())?;
            if !markdown && kinds.iter().any(|k| k.get("link").is_some()) {
                return Err(
                    "Link atoms need Markdown. Use a prefix atom in a plain textarea.".into(),
                );
            }
            let paint: BTreeMap<String, Vec<serde_json::Value>> =
                serde_json::from_str(props::direct(plan, i, PropId::AtomStyles).unwrap_or("{}"))
                    .map_err(|e| e.to_string())?;
            if paint.values().any(|rows| !rows.is_empty())
                || kinds.iter().any(|k| {
                    ["padding", "gap", "border", "iconSize"]
                        .iter()
                        .any(|key| k.get(key).is_some())
                })
            {
                return Err("Remove styles from the atom declaration. Set color and backgroundColor on each AtomFace.".into());
            }
            if area {
                result.atoms = true;
            } else {
                result.atom_texts.insert(i);
            }
        }
        result.field_press = crate::events::presses_field(plan);
        result.editor = result.markdown_editor || result.atoms;
        if let Some(value) = manifest.get("web_styled_markdown") {
            result.styled = value
                .as_bool()
                .ok_or("web_styled_markdown must be a boolean")?
                && result.editor;
        }
        result.sends = sends(plan);
        for (name, spec) in map.event_streams()? {
            let stream = spec.resolve(plan, name)?;
            if let Some(url) = stream.socket_url {
                let url = url::Url::parse(plan.str(url)).map_err(|e| e.to_string())?;
                let loopback = match url.host() {
                    Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                    Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                    host => host == Some(url::Host::Domain("localhost")),
                };
                if url.scheme() == "ws" && !(development && loopback) {
                    return Err(format!(
                        "{name} needs wss:// outside a loopback development build"
                    ));
                }
                let grants = crate::modules::grant_lines(manifest)
                    .filter(|g| g.split_whitespace().next() == Some("net.websocket"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if exact_data_seam::grants::admitting(&grants, None, url.as_str()).is_none() {
                    return Err(format!(
                        "Add `net.websocket {}` to grants in app.json for `{name}`",
                        url.origin().ascii_serialization()
                    ));
                }
            }
            result.streams.insert(stream.resource, stream);
        }
        Ok(result)
    }
    pub fn transport(
        &self,
        plan: &Plan,
        mut template: String,
        launch: bool,
    ) -> Result<String, String> {
        if self.streams.is_empty() {
            return Ok(template);
        }
        crate::diagnostic::reject_if(launch, "Event streams cannot start as speculative requests")?;
        if self.sends {
            template.after("number:++sequence};", "bindSocket(head);")?;
            template.before(
                "/*request.send*/",
                "if(entry.socket!==undefined){sendSocket(entry);continue;}",
            )?;
        }
        let stream = if keyed(plan) {
            "eventStreams[resources[entry.resource]?.family??entry.resource]"
        } else {
            "eventStreams[entry.resource]"
        };
        crate::active::events::replace_once(
            &template,
            "/*request.send*/",
            &format!("if({stream}){{startEvents(entry,{stream});continue;}}/*request.send*/"),
        )
    }
}
pub fn editor(plan: &Plan, site: usize, tag: &str, attrs: &mut Vec<String>) -> String {
    if tag == "textarea" {
        let atoms = props::has_prop(plan, site, PropId::Atoms);
        let markup = props::has_prop(plan, site, PropId::Markup);
        if atoms || markup {
            attrs.push("'data-exact-editor':''".into());
        }
        let replies = &plan.facts.replies;
        if markup && (replies.styled || replies.upgrades()) {
            plan.facts.part_rules.borrow_mut().insert(LINES.into());
        }
        let row = if replies.handle_sites.contains(&site) {
            ",handles:true"
        } else {
            crate::control_emission::pick(atoms && !markup, ",plain:true")
        };
        let press = crate::control_emission::pick(presses_atoms(plan, site), ",atompress:true");
        return format!("{row}{press}");
    }
    String::new()
}

/// The name of the row's field for one of the atom properties. Text that is drawn at build time
/// has its labels in the row already.
pub fn atom_field(plan: &Plan, site: usize, prop: PropId) -> Option<&'static str> {
    let replies = &plan.facts.replies;
    match (replies.atom_texts.contains(&site), prop) {
        (false, _) => Some(prop.name()),
        (true, _) if !replies.sites.contains(&site) => None,
        (true, PropId::Atoms) => Some("kinds"),
        _ => Some("faces"),
    }
}

pub fn presses_atoms(plan: &Plan, site: usize) -> bool {
    let node = plan.node(exact_plan::NodesId(site as u32));
    crate::events::handles(plan, &node, exact_plan::EventKind::Atompress)
}

pub fn content(plan: &Plan, site: usize, text: String) -> String {
    if plan.facts.replies.sites.contains(&site) {
        let mapped = !plan.facts.replies.editor && crate::markup::preview_paragraph(plan, site);
        let press = presses_atoms(plan, site);
        format!(
            "reader:true,{}{}text:{text}",
            crate::control_emission::pick(mapped, "mapped:true,"),
            crate::control_emission::pick(press, "atompress:true,")
        )
    } else {
        format!("text:{text}")
    }
}

pub fn stream_callbacks(plan: &Plan, census: &mut Census) -> String {
    let mut js = String::new();
    let replies = &plan.facts.replies;
    if !replies.streams.is_empty() {
        let ndjson = replies.reads_ndjson();
        js.push_str("const eventStreams={");
        for (index, row) in plan.resources.iter().enumerate() {
            let Some(stream) = replies.streams.get(&row.name) else {
                continue;
            };
            let [event, open, end] = callbacks(stream).map(|id| {
                id.map_or("null".into(), |id| {
                    let mut scope = crate::expr::Scope::default();
                    scope.turns = true;
                    let body = census.action_expression(
                        plan,
                        id,
                        &scope,
                        &format!("event_streams:{index}"),
                    );
                    format!("()=>{{{body}}}")
                })
            });
            js.push_str(&format!(
                "{index}:{{{}{}{}idle:{},event:{event},open:{open},end:{end}}},",
                crate::control_emission::pick(stream.socket_url.is_some(), "socket:true,"),
                crate::control_emission::pick(stream.reconnect, "reconnect:true,"),
                if ndjson && stream.socket_url.is_none() {
                    let lines = crate::control_emission::pick(stream.ndjson, "ndjson:true,");
                    format!("{lines}media:{},", quote(stream.media()))
                } else {
                    String::new()
                },
                stream.idle
            ));
        }
        js.push_str("};\n");
    }
    js
}

/// Ask again when the arguments of a stream change, and show no event of the earlier ones.
/// Constant arguments need no script.
pub(crate) fn reopen(plan: &Plan, mut runtime: String) -> Result<String, String> {
    let inputs = tracks_inputs(plan);
    if !inputs && !keyed(plan) {
        return Ok(runtime);
    }
    let mut rows = String::new();
    for (index, row) in plan.resources.iter().enumerate() {
        let fixed = |arg| crate::bindings::settled(plan, plan.arg(arg).expr, None);
        if plan.facts.replies.streams(row.name) && !row.args.iter().all(fixed) {
            let none = crate::resource::sources::resource(plan, row)?;
            rows.push_str(&format!("{index}:[()=>{none},{}],", row.context));
        }
    }
    if rows.is_empty() {
        return Ok(runtime);
    }
    runtime.before("}while(changed);", "if(streamsMoved())changed=true;")?;
    let script = sections(plan, include_str!("stream_arguments.js"));
    let script = select_template(&script, "inputs", inputs);
    runtime.push_str(&crate::events::compact_script(
        &script.replace("/*streams*/", &rows),
    ));
    Ok(runtime)
}

/// Whether the app asks if the value of a stream is current. A stream that closes before its
/// first event leaves the placeholder, which is not.
pub(crate) fn reads_current(plan: &Plan) -> bool {
    let streams = &plan.facts.replies.streams;
    let mut read = crate::resource::sources::failures(plan).current.iter();
    read.any(|&id| streams.contains_key(&plan.resources[id].name))
}

/// Choose the sections for `current` and for a stream that is the one member of a family. On a
/// page with a paginated resource, a stream is a scalar row.
fn sections(plan: &Plan, script: &str) -> String {
    let script = select_template(script, "current", reads_current(plan));
    let family = keyed(plan) && plan.resource_pages.is_empty();
    select_template(&script, "family", family)
}

/// The script that tells whether the value of a resource is current.
pub(crate) fn current(plan: &Plan) -> String {
    let source = include_str!("current.js");
    let source = select_template(source, "shared", shares_answers(plan));
    select_template(&source, "stream", reads_current(plan))
}

/// The entries of an object from the name of each theme colour to its CSS. A face that arrives in
/// the page names a colour as one in the source does.
fn theme_colors(plan: &Plan) -> String {
    use exact_kernel_style::gradient::{color_text, ColorText};
    let _theme = exact_kernel_style::style::theme::bind(&bridge::theme_table(plan));
    let mut out = String::new();
    for name in plan.theme.iter().map(|token| plan.str(token.name)) {
        if let Some(color) = decorations::face_color(name) {
            let mut css = String::new();
            color_text(&mut css, color, ColorText::Wire);
            out.push_str(&format!("{}:{},", quote(name), quote(&css)));
        }
    }
    out
}

pub fn emit(plan: &Plan, picks: bool, callbacks: &str, development: bool, js: &mut String) {
    let replies = &plan.facts.replies;
    if !callbacks.is_empty() {
        js.push_str(callbacks);
        let sockets = replies.streams.values().any(|s| s.socket_url.is_some());
        if replies.sends {
            js.push_str("const socketTargets={");
            for (i, fetch) in plan.fetches.iter().enumerate() {
                if plan.str(fetch.method) == contract_syntax::SourceForm::Socket.word() {
                    let owner = plan
                        .resources
                        .iter()
                        .position(|r| r.source == fetch.url)
                        .expect("checked socket owner");
                    js.push_str(&format!("{i}:{owner},"));
                }
            }
            js.push_str("};\n");
        }
        // These sections lie inside the others, so they are chosen first.
        let reconnects = replies.streams.values().any(|s| s.reconnect);
        let select = |script| select_template(&sections(plan, script), "reconnect", reconnects);
        if sockets {
            let socket = select(include_str!("socket.js"));
            js.push_str(&select_template(&socket, "send", replies.sends));
        }
        let events = select(include_str!("event_stream.js"));
        let events = select_template(&events, "socket", sockets);
        let events = select_template(&events, "ndjson", replies.reads_ndjson());
        // `exact test web` holds requests, and only this mark tells it which ones stay open.
        let events = select_template(&events, "development", development);
        js.push_str(&select_template(
            &events,
            "sse",
            replies.streams.values().any(|s| s.socket_url.is_none()),
        ));
    }
    if replies.reads() {
        let preview = replies
            .sites
            .iter()
            .any(|&site| crate::markup::preview_paragraph(plan, site));
        let read = replies.reads_atoms();
        let mapped = preview && !replies.editor;
        let module: &[u8] = if replies.editor {
            let select = |source: &str| select_template(source, "atoms", replies.atoms);
            if replies.styled || replies.upgrades() {
                let proposes = plan
                    .handlers
                    .iter()
                    .any(|h| h.event == exact_plan::EventKind::Beforeinput);
                let editor =
                    select_template(include_str!("styled_editor.js"), "beforeinput", proposes);
                let editor = select_template(&editor, "press", replies.field_press);
                // It contains the `beforeinput` section, so it is chosen after it.
                let editor = select_template(&editor, "task", replies.markdown_editor);
                js.push_str(&select_template(
                    &select(&editor),
                    "upgrade",
                    replies.upgrades(),
                ));
            }
            js.push_str(&crate::routes::select_template(
                &select(include_str!("editor.js")),
                "format",
                replies.markdown_editor,
            ));
            let moves = crate::commands::selected(plan).block_moves.get();
            if moves || replies.handles() {
                js.push_str(&select_template(
                    &select(include_str!("block-move.js")),
                    "commands",
                    moves,
                ));
                js.push_if(replies.handles(), include_str!("block-handles.js"));
            }
            if !replies.markdown_editor && replies.sites.is_empty() {
                include_bytes!(concat!(env!("OUT_DIR"), "/plain.wasm"))
            } else if read && replies.handles() {
                include_bytes!(concat!(env!("OUT_DIR"), "/handles-read.wasm"))
            } else if read && moves {
                include_bytes!(concat!(env!("OUT_DIR"), "/moves-read.wasm"))
            } else if read {
                include_bytes!(concat!(env!("OUT_DIR"), "/editor-read.wasm"))
            } else if replies.atoms && replies.handles() {
                include_bytes!(concat!(env!("OUT_DIR"), "/atom-handles.wasm"))
            } else if replies.handles() {
                include_bytes!(concat!(env!("OUT_DIR"), "/handles.wasm"))
            } else if replies.atoms && moves {
                include_bytes!(concat!(env!("OUT_DIR"), "/atom-moves.wasm"))
            } else if replies.atoms {
                include_bytes!(concat!(env!("OUT_DIR"), "/atoms.wasm"))
            } else if moves {
                include_bytes!(concat!(env!("OUT_DIR"), "/moves.wasm"))
            } else {
                include_bytes!(concat!(env!("OUT_DIR"), "/editor.wasm"))
            }
        } else if read {
            include_bytes!(concat!(env!("OUT_DIR"), "/read-atoms.wasm"))
        } else if mapped {
            include_bytes!(concat!(env!("OUT_DIR"), "/mapped.wasm"))
        } else {
            include_bytes!(concat!(env!("OUT_DIR"), "/reader.wasm"))
        };
        // The sections of `theme` lie inside those of `atoms`, which lie inside the others.
        let ink = if read {
            theme_colors(plan)
        } else {
            String::new()
        };
        let reader = select_template(include_str!("live_markdown.js"), "theme", !ink.is_empty());
        let reader = select_template(&reader.replace("/*ink*/", &ink), "atoms", read);
        let reader = select_template(&reader, "editor", replies.editor);
        let reader = select_template(&reader, "preview", preview);
        let reader = select_template(&reader, "mapped", mapped);
        let reader = select_template(&reader, "ranges", mapped || replies.editor);
        js.push_str(&reader.replace(
            "/*reader*/",
            &base64::engine::general_purpose::STANDARD.encode(module),
        ));
        if replies.upgrades() {
            let selector = match (replies.atoms, replies.handles()) {
                (true, true) => "textarea[data-exact-atoms],textarea[data-exact-block-handles]",
                (_, true) => "textarea[data-exact-block-handles]",
                _ => "textarea[data-exact-atoms]",
            };
            let upgrade = select_template(include_str!("upgrade-editor.js"), "picks", picks);
            js.push_str(&upgrade.replace("/*fields*/", selector));
        }
        if replies.atoms {
            js.push_str(&select_template(
                include_str!("atoms.js"),
                "press",
                replies.field_press,
            ));
        }
    }
}

#[cfg(test)]
#[path = "live_replies_tests.rs"]
mod tests;
