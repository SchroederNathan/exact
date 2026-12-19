//! Image-only session and consumer exports, selected by the app's generated registry.
pub use exact_apple_inputs::captured;
pub use exact_apple_inputs::{entries as inputs, transport};
use exact_apple_session::captured_session::{read, Session};
use exact_apple_session::{CoreEngine, Measure, ParkedInput, StyledMeasure};
#[cfg(exact_native)]
use exact_apple_session::{ExactReorderRow, ExactReorderRowEmit};
pub use exact_core_scene::Target;
use exact_engine_api::*;
use exact_image_api::*;
use exact_scene as scene;
use scene::{Array, Header, Revision};
use std::{ffi::c_void, ptr, slice};
mod scene_bridge;
pub use scene_bridge::CoreImageScene as ImageScene;
pub mod snapshot {
    include!(concat!(env!("OUT_DIR"), "/snapshot.rs"));
}
pub mod revision {
    include!(concat!(env!("OUT_DIR"), "/revision.rs"));
}
mod observation {
    include!(concat!(env!("OUT_DIR"), "/observation.rs"));
}
use captured::run_captured;
use std::collections::{BTreeSet, VecDeque};

#[repr(C)]
struct ImageSession {
    // The shared exports borrow the base by its selected type.
    base: Session<CoreEngine>,
    images: ImageScene,
    shown: Option<ShownIdentity>,
    pending: VecDeque<Pending>,
    // Protect the live field until the host takes the revision containing its edit.
    unpublished_edits: BTreeSet<(Node, u32)>,
}

enum Pending {
    Engine(ParkedInput),
    Shown(Target, ParkedInput),
    #[cfg(exact_native)]
    Captured {
        target: Target,
        input: ParkedInput,
        image: Option<ImageResult>,
    },
}

impl Pending {
    fn cancel_revision(&mut self, revision: u64) {
        match self {
            Self::Shown(target, input) if target.revision == revision => input.cancel(),
            #[cfg(exact_native)]
            Self::Captured {
                target,
                input,
                image,
            } if target.revision == revision => {
                input.cancel();
                *image = None;
            }
            _ => {}
        }
    }
}

#[cfg(exact_native)]
struct ImageResult {
    node: u32,
    kind: u32,
    source: String,
}

#[cfg(exact_native)]
impl ImageResult {
    fn current(&self, snapshot: &scene::Snapshot) -> bool {
        snapshot
            .row::<scene::ImageSource>(self.node)
            .is_some_and(|(row, text)| row.kind == self.kind && text == &self.source)
    }
}

impl ImageSession {
    fn build<const OPEN: bool>(
        id: u64,
        engine: impl FnOnce() -> Result<CoreEngine, String>,
    ) -> Result<Self, String> {
        Self::build_with_open(id, engine, OPEN.then_some(true))
    }

    fn build_with_open(
        id: u64,
        engine: impl FnOnce() -> Result<CoreEngine, String>,
        open: Option<bool>,
    ) -> Result<Self, String> {
        let base = match engine().and_then(|engine| Session::prepare(engine, open == Some(true))) {
            Err(error) if open.is_some() => Session::failed(error),
            result => result?,
        };
        Ok(Self {
            base,
            images: ImageScene::new(id)?,
            shown: None,
            pending: VecDeque::new(),
            unpublished_edits: BTreeSet::new(),
        })
    }

    fn into_raw(self) -> *mut c_void {
        Box::into_raw(Box::new(self)).cast()
    }

    fn post_shown<const SKIP_TARGET: bool>(
        &mut self,
        shown: ShownIdentity,
        target: Target,
        event: Event,
        #[cfg(exact_native)] field: bool,
        queued: &mut bool,
    ) -> bool {
        *queued = false;
        if self.shown != Some(shown) || (!SKIP_TARGET && !self.accepts_shown_target(target)) {
            return true;
        }
        #[cfg(exact_native)]
        let secure = field && self.shown_field_secure(target);
        *queued = self.post_pending(event, |event| {
            Pending::Shown(
                shown,
                target,
                event,
                #[cfg(exact_native)]
                secure,
            )
        });
        *queued
    }

    #[cfg(exact_native)]
    fn shown_field_secure(&self, target: Target) -> bool {
        let shown = self.images.producer.snapshot();
        shown
            .item(target.node)
            .is_some_and(|item| item.node.generation == target.generation)
            && shown
                .row::<scene::FieldHints>(target.node)
                .is_some_and(|(field, _)| field.secure != 0)
    }

    fn accepts_shown_target(&mut self, target: Target) -> bool {
        let held = scene::Target::new(target.revision, target.node, target.generation);
        self.images.producer.snapshot().resolve(&held).is_ok()
            && self.base.engine().is_ok_and(|engine| {
                engine.engine.node_generation(target.node) == Some(target.generation)
            })
    }

    fn enqueue(
        &mut self,
        post: impl FnOnce(&mut CoreEngine) -> Verdict,
        pending: impl FnOnce(ParkedInput) -> Pending,
    ) -> bool {
        let engine = match self.base.engine() {
            Ok(loaded) => &mut loaded.engine,
            Err(error) => return self.base.record(Err(error)),
        };
        if !engine.can_park_next_post() {
            return self.base.record(Err(post_error(Verdict::QueueFull)));
        }
        let verdict = post(engine);
        if verdict != Verdict::Queued {
            return self.base.record(Err(post_error(verdict)));
        }
        // A synchronous engine query may drain its queue. Keep the original admitted records
        // in host order until UIKit runs their posted turns.
        while engine.posted_len() > 1 {
            self.pending
                .push_back(Pending::Engine(engine.park_input().unwrap()));
        }
        self.pending.push_back(pending(
            engine.park_input().expect("queued input was appended"),
        ));
        true
    }

    fn run_next<const SEED: u8>(
        &mut self,
        delivered: &mut bool,
    ) -> Result<(Verdict, bool), String> {
        let Some(mut pending) = self.pending.pop_front() else {
            return run_captured(&mut self.base, |loaded| {
                loaded.engine.run_with_delivery(delivered)
            });
        };
        #[cfg(test)]
        if SEED == DUPLICATE_INPUT {
            if let Pending::Shown(target, _) = &pending {
                let engine = &mut self.base.engine()?.engine;
                let later = engine.take_posted().unwrap();
                assert_eq!(
                    engine.post(Event::Press { node: target.node }),
                    Verdict::Queued
                );
                self.pending
                    .push_front(Pending::Engine(engine.park_input().unwrap()));
                engine.restore_posted(later).unwrap();
            }
        }
        if let Pending::Shown(target, input) = &mut pending {
            if !self.accepts_shown_target(*target) {
                input.retire_target();
            }
        }
        let edited = match &pending {
            Pending::Shown(target, input) if input.edits(*target) => Some(*target),
            #[cfg(exact_native)]
            Pending::Captured { target, input, .. } if input.edits(*target) => Some(*target),
            _ => None,
        };
        let result = match pending {
            #[cfg(exact_native)]
            Pending::Captured { input, image, .. } => run_captured(&mut self.base, |loaded| {
                loaded.engine.run_parked_with_delivery(
                    input,
                    delivered,
                    image.as_ref().map(|i| (i.kind, i.source.as_str())),
                )
            }),
            #[cfg(test)]
            Pending::Shown(target, _) if SEED == POP_THEN_POST => {
                let verdict = self.base.engine()?.post(Event::Press { node: target.node });
                if verdict != Verdict::Queued {
                    return Err(post_error(verdict));
                }
                run_captured(&mut self.base, |loaded| {
                    loaded.engine.run_with_delivery(delivered)
                })
            }
            Pending::Engine(input) | Pending::Shown(_, input) => {
                run_captured(&mut self.base, |loaded| {
                    loaded.engine.run_parked_with_delivery(
                        input,
                        delivered,
                        #[cfg(exact_native)]
                        None,
                    )
                })
            }
        };
        if let Some(mut later) = later {
            let extra = self.base.engine()?.engine.take_posted_events();
            later.extend(extra);
            self.base.engine()?.engine.restore_posted_events(later);
        }
        if let Ok((verdict, _)) = result {
            if let (Verdict::Accepted, Pending::Shown(_, target, Event::Text { .. }, ..)) =
                (verdict, pending)
            {
                self.unpublished_edits
                    .insert((target.node, target.generation));
            }
            if verdict != Verdict::OutOfOrder {
                self.pending.pop_front();
            }
        }
        Ok(result)
    }

    fn run<const SEED: u8>(
        &mut self,
        ran: &mut bool,
        delivered: &mut bool,
    ) -> Result<Verdict, String> {
        let (verdict, recorded) = self.run_next::<SEED>(delivered)?;
        *ran |= recorded;
        match verdict {
            Verdict::Accepted
            | Verdict::Idle
            | Verdict::Dropped
            | Verdict::WrongSession
            | Verdict::StaleGeneration => Ok(verdict),
            v => Err(format!("turn {v:?}; inspect the image input and queue")),
        }
    }

    #[cfg(any(not(feature = "shown-archive"), feature = "reports", test))]
    fn drain<const SEED: u8>(&mut self, ran: &mut bool) -> Result<(), String> {
        while !self.pending.is_empty() || self.base.engine()?.engine.posted_len() != 0 {
            let mapped = matches!(self.pending.front(), Some(Pending::Shown(..)));
            let mut delivered = false;
            let result = self.run::<SEED>(ran, &mut delivered);
            self.base
                .engine()?
                .engine
                .retain_drained_activation(delivered, mapped);
            result?;
        }
        Ok(())
    }

    fn take(&mut self, accessible: bool) -> *mut c_void {
        let result = self
            .base
            .engine()
            .and_then(|e| self.images.take_with_access(&mut e.engine, accessible));
        self.finish_take(result)
    }

    #[cfg(feature = "reports")]
    fn take_paired(&mut self, accessible: bool) -> *mut c_void {
        let result = self.base.engine().and_then(|e| {
            self.images
                .take_paired_with_access(&mut e.engine, accessible)
        });
        self.finish_take(result)
    }

    fn finish_take(&mut self, result: Result<Option<scene::Revision>, String>) -> *mut c_void {
        match result {
            Ok(r) => {
                if r.is_some() || !self.images.producer.taken {
                    self.unpublished_edits.clear();
                }
                r.map_or(ptr::null_mut(), |r| {
                    // Returning to an earlier source starts a new load, even on the same node.
                    #[cfg(exact_native)]
                    for pending in &mut self.pending {
                        if let Pending::Captured { input, image, .. } = pending {
                            if image
                                .as_ref()
                                .is_some_and(|i| !i.current(self.images.producer.snapshot()))
                            {
                                input.cancel();
                                *image = None;
                            }
                        }
                    }
                    Box::into_raw(Box::new(r)).cast()
                })
            }
            Err(error) => {
                self.base.record(Err(error));
                ptr::null_mut()
            }
        }
    }
}

fn post_error(verdict: Verdict) -> String {
    format!("post {verdict:?}; retry input when the queue has room")
}

/// Construct the development resident and its image publication as one owner.
pub fn resident_image_session(
    id: u64,
    engine: impl FnOnce() -> Result<CoreEngine, String>,
) -> Result<*mut c_void, String> {
    let mut session = ImageSession::build::<false>(id, engine)?;
    session.base.keep_turns();
    Ok(session.into_raw())
}

unsafe fn capture(s: &mut ImageSession) -> *mut ShownIdentity {
    let raw = captured::capture_shown(&mut s.base);
    if !raw.is_null() {
        s.shown = Some(*raw);
    }
    raw
}

/// # Safety
/// Records and arena are readable; the session is exclusive. Called on a posted host turn.
unsafe fn sizes(
    s: &mut ImageSession,
    records: *const scene::NaturalImageSize,
    n: usize,
    arena: *const u8,
    len: usize,
) -> bool {
    if n == 0 {
        return true;
    }
    // A batch of cleared sources has an empty arena, which may be null.
    if records.is_null() || (arena.is_null() && len != 0) {
        return s.base.record(Err(
            "image size records and source arena must be present; report the shown source".into(),
        ));
    }
    let bytes: &[u8] = if len == 0 {
        &[]
    } else {
        slice::from_raw_parts(arena, len)
    };
    let mut sizes = Vec::with_capacity(n);
    for r in slice::from_raw_parts(records, n) {
        let text = bytes
            .get(r.source_offset as usize..)
            .and_then(|b| b.get(..r.source_count as usize))
            .and_then(|b| std::str::from_utf8(b).ok());
        let Some(source) = text else {
            return s.base.record(Err(
                "image size source is outside its UTF-8 arena; report the shown source".into(),
            ));
        };
        sizes.push(ImageSize {
            session: r.session,
            revision: r.revision,
            node: r.node,
            generation: r.generation,
            source: source.into(),
            width: r.width,
            height: r.height,
        });
    }
    let v = s.base.engine().ok().map_or(Verdict::Ended, |e| {
        s.images.sizes::<0>(&mut e.engine, &sizes)
    });
    s.base.record(match v {
        Verdict::Accepted | Verdict::Idle | Verdict::Dropped => Ok(()),
        v => Err(format!(
            "image size {v:?}; report positive finite dimensions for the shown source, or zero for a cleared one"
        )),
    })
}
/// # Safety
/// A live exclusive image session and readable shown target on its owning thread.
/// Copy the borrowed UTF-8 during each callback without re-entering the session.
#[no_mangle]
pub unsafe extern "C" fn exact_images_ahead(
    raw: *mut c_void,
    list: u32,
    picture: *const Target,
    forward: bool,
    context: *mut c_void,
    emit: extern "C" fn(*mut c_void, *const u8, usize),
) {
    let s = &mut *raw.cast::<ImageSession>();
    let target = *picture;
    let shown = s.images.producer.snapshot();
    let Some(port) = shown.item(list) else { return };
    if shown.header.revision != target.revision
        || shown.inert(target.node)
        || !shown
            .item(target.node)
            .is_some_and(|p| p.node.generation == target.generation)
        || port.node.flags & scene::flag::SCROLLS == 0
    {
        return;
    }
    let Ok(owner) = s.base.engine() else { return };
    if !owner
        .engine
        .image_scroll_visible(list, port.node.generation)
        || owner.engine.node_generation(target.node) != Some(target.generation)
    {
        return;
    }
    if let Some(urls) = owner.engine.next_image_sources(list, target.node, forward) {
        for url in urls {
            emit(context, url.as_ptr(), url.len());
        }
    }
}

/// # Safety
/// Image consumer and count are live; bytes last until its next apply.
#[no_mangle]
pub unsafe extern "C" fn exact_images_snapshot_source(
    raw: *const c_void,
    node: u32,
    count: *mut usize,
) -> *const u8 {
    let value = (*raw.cast::<snapshot::Held>())
        .scene
        .row::<scene::ImageSource>(node)
        .map_or("", |(_, s)| s.as_str());
    *count = value.len();
    value.as_ptr()
}

#[cfg(any(feature = "reports", test))]
const SKIP_EARLIER_INPUT: u8 = 1;
#[cfg(any(feature = "reports", test))]
const KERNEL_SLOT_ONLY: u8 = 2;
#[cfg(any(feature = "reports", test))]
const REFUSE_DROPPED_SCROLL: u8 = 3;
#[cfg(any(feature = "reports", test))]
const ALLOW_OLD_SCROLL: u8 = 4;
#[cfg(test)]
const POP_THEN_POST: u8 = 5;
#[cfg(test)]
const DUPLICATE_INPUT: u8 = 6;

#[cfg(any(feature = "reports", test))]
unsafe fn scroll_input<const SEED: u8>(
    s: &mut ImageSession,
    session: u64,
    target: *const Target,
    offset: f64,
    maximum: f64,
    completed: bool,
) -> bool {
    let t = *target;
    let header = s.images.producer.snapshot().header;
    if session != header.session || !offset.is_finite() || !maximum.is_finite() || maximum < 0. {
        return s.base.record(Err(
            "invalid image scroll; report a finite offset and valid range from the current session"
                .into(),
        ));
    }
    if SEED != SKIP_EARLIER_INPUT {
        if let Err(error) = s.drain::<SEED>(&mut false) {
            return s.base.record(Err(error));
        }
    }
    let result = s.base.engine().and_then(|e| {
        let resolved = if SEED == KERNEL_SLOT_ONLY {
            e.engine.node_generation(t.node) == Some(t.generation)
        } else if SEED == ALLOW_OLD_SCROLL {
            s.images.scroll_target::<true>(&e.engine, t)?
        } else {
            s.images.scroll_target::<false>(&e.engine, t)?
        };
        let (record, value) = exact_engine_api::scroll_observation(
            session,
            header.generation,
            t,
            offset,
            maximum,
            completed,
        );
        Ok(e.engine.image_scroll(record, value, resolved))
    });
    match result {
        Ok(Verdict::Accepted | Verdict::Idle) => s.base.run(),
        Ok(Verdict::Dropped) if SEED != REFUSE_DROPPED_SCROLL => true,
        Ok(v) => s
            .base
            .record(Err(format!("scroll {v:?}; inspect the engine record"))),
        Err(error) => s.base.record(Err(error)),
    }
}

#[cfg(test)]
#[path = "../export.rs"]
mod export;

#[cfg(not(exact_apple_canvas))]
mod entries;
#[cfg(not(exact_apple_canvas))]
pub use entries::selected::*;
#[cfg(all(test, not(feature = "shown-archive")))]
#[path = "../tests/scroll/check.rs"]
mod scroll_tests;

#[cfg(exact_native)]
impl ImageSession {
    fn post_native(
        &mut self,
        shown: ShownIdentity,
        target: Target,
        event: Event,
        queued: &mut bool,
    ) -> bool {
        *queued = false;
        if self.shown != Some(shown) {
            return true;
        }
        let Event::Native { kind, value, .. } = &event else {
            return self
                .base
                .record(Err("native queue requires a native input".into()));
        };
        let engine = match self.base.engine() {
            Ok(engine) => engine,
            Err(error) => return self.base.record(Err(error)),
        };
        if let Some(bound) = engine.engine.key_payload_bound() {
            if let Err(error) = bound(*kind, value.len()) {
                return self.base.record(Err(error.into()));
            }
        }
    }

    fn post_captured(
        &mut self,
        shown: ShownIdentity,
        target: Target,
        event: Event,
        secure: bool,
        queued: &mut bool,
    ) -> bool {
        use exact_core_scene::NativeEvent;
        // A later acknowledgement can replace the image-to-core revision mapping before run.
        let Some(revision) = self.images.callback_revision(target.revision, &event) else {
            return true;
        };
        // Replacing an image source can keep both the node and its generation.
        let image = match event {
            Event::Native {
                kind: kind @ (NativeEvent::Load | NativeEvent::ImageError),
                ..
            } => {
                let producer = &self.images.producer;
                match producer.image_source(target) {
                    Some((row, text)) => {
                        let result = ImageResult {
                            node: target.node,
                            kind: row.kind,
                            source: text.clone(),
                        };
                        if !result.current(producer.snapshot())
                            || !self.base.engine().is_ok_and(|loaded| {
                                loaded.engine.image_source_matches(target, row.kind, text)
                            })
                        {
                            return true;
                        }
                        Some(result)
                    }
                    None if kind == NativeEvent::Load
                        && producer.snapshot().item(target.node).is_some_and(|item| {
                            item.node.kind == scene::Kind::NativeView as u32
                        }) =>
                    {
                        None
                    }
                    None => return true,
                }
            }
            _ => None,
        };
        let native = matches!(event, Event::Native { .. });
        let core = Target { revision, ..target };
        *queued = self.enqueue(
            |engine| ImageScene::post_mapped(engine, shown, core, event, secure),
            |input| Pending::Captured {
                target,
                input,
                image,
            },
        );
        // Posting a native callback preserves the last host error until a turn runs.
        *queued && (native || self.base.record(Ok(())))
    }
}

#[cfg(all(test, exact_native, not(feature = "reports")))]
mod input_order_tests;

impl ImageSession {
    fn field_edit_queued(&mut self, target: Target) -> bool {
        self.pending.iter().any(|pending| match pending {
            Pending::Shown(_, shown, Event::Text { .. }, ..) => {
                shown.node == target.node && shown.generation == target.generation
            }
            Pending::Engine(Event::Text { node, .. }) if *node == target.node => {
                self.base.engine().is_ok_and(|loaded| {
                    loaded
                        .engine
                        .node_generation(*node)
                        .is_none_or(|generation| generation == target.generation)
                })
            }
            Pending::Engine(Event::Shown {
                generation, input, ..
            }) => {
                *generation == target.generation
                    && matches!(input.as_ref(), Event::Text { node, .. } if *node == target.node)
            }
            Pending::Engine(Event::Observed { record, .. }) => {
                record.session == self.images.producer.snapshot().header.session
                    && record.node == target.node
                    && record.node_generation == target.generation
                    && matches!(
                        (Observed::of(record.kind), Phase::of(record.phase)),
                        (
                            Some(Observed::Value),
                            Some(Phase::Began | Phase::Changed | Phase::Completed)
                        ) | (Some(Observed::Composition), Some(Phase::Completed))
                    )
            }
            _ => false,
        }) || self
            .unpublished_edits
            .contains(&(target.node, target.generation))
            || self.base.field_edit_queued(target)
    }
}

#[cfg(all(test, not(exact_apple_canvas)))]
mod report_identity_tests;
