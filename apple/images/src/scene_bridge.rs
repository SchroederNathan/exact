//! CoreEngine-backed companion image/vector scene publisher for Apple image archives.
use exact_apple_session::CoreEngine;
#[cfg(exact_native)]
use exact_core_scene::Target;
use exact_engine_api::*;
use exact_image_api::ImageSize;
use exact_scene as scene;
use std::collections::BTreeMap;

/// Thin wrapper around `exact_scene_images::Producer` exposing `snapshot()`.
pub struct ImageProducer {
    inner: scene::Producer,
    generation: u32,
    pub(super) taken: bool,
    refused: Vec<u64>,
    #[cfg(exact_native)]
    secure_through: BTreeMap<u32, u64>,
}

impl ImageProducer {
    pub fn new(session: u64) -> Result<Self, String> {
        Ok(Self {
            inner: scene::Producer::new(session, 1)?,
            generation: 1,
            taken: false,
            refused: Vec::new(),
            #[cfg(exact_native)]
            secure_through: BTreeMap::new(),
        })
    }

    // Older callbacks can still address the same mount, but a refused image revision
    // never grants input authority, even after a successful recovery.
    pub(super) fn accepts_input(&self, revision: u64) -> bool {
        (self.taken || self.inner.based())
            && revision != 0
            && self.refused.binary_search(&revision).is_err()
    }

    #[cfg(exact_native)]
    pub(super) fn secure_field(&self, target: Target) -> bool {
        // After a reveal, an older text callback can outlive the acknowledged field hints.
        self.secure_through
            .get(&target.node)
            .is_some_and(|last| target.revision <= *last)
    }

    #[cfg(exact_native)]
    pub(super) fn image_source(&self, target: Target) -> Option<&(scene::ImageSource, String)> {
        self.inner.row_at(target.revision, target.node)
    }

    pub fn snapshot(&self) -> &scene::Snapshot {
        self.inner.snapshot()
    }
}

/// Companion image/vector publisher synchronized with [`CoreEngine`].
pub struct CoreImageScene {
    pub producer: ImageProducer,
    inner_flight: Option<Acknowledgement>,
    inner_shown: Option<(u64, u64)>,
    #[cfg(exact_native)]
    previous: Option<(u64, u64)>,
    applied_sizes: BTreeMap<u32, (f32, f32)>,
}

impl CoreImageScene {
    pub fn new(session: u64) -> Result<Self, String> {
        Ok(Self {
            producer: ImageProducer::new(session)?,
            inner_flight: None,
            inner_shown: None,
            #[cfg(exact_native)]
            previous: None,
            applied_sizes: BTreeMap::new(),
        })
    }

    #[cfg(test)]
    pub fn applied_size(&self, node: u32) -> Option<(f32, f32)> {
        self.applied_sizes.get(&node).copied()
    }

    fn session(&self) -> u64 {
        self.producer.inner.session()
    }

    // Unlike input observations, commands belong only to an accepted image frame.
    pub(super) fn command_receipt(&self, mut ack: Acknowledgement) -> Option<Acknowledgement> {
        let h = self.producer.snapshot().header;
        if self.producer.taken
            || !self.producer.inner.based()
            || ack != Acknowledgement::new(h.session, h.revision, h.generation)
        {
            return None;
        }
        ack.revision = self.inner_revision(ack.revision)?;
        Some(ack)
    }

    pub(super) fn inner_revision(&self, outer: u64) -> Option<u64> {
        self.inner_shown
            .filter(|&(shown_outer, _)| shown_outer == outer)
            .map(|(_, inner)| inner)
            .or_else(|| {
                self.inner_flight
                    .filter(|_| self.producer.snapshot().header.revision == outer)
                    .map(|ack| ack.revision)
            })
    }

    fn presented(&mut self, outer: u64, inner: u64) {
        #[cfg(exact_native)]
        {
            self.previous = self.inner_shown;
        }
        self.inner_shown = Some((outer, inner));
    }

    #[cfg(exact_native)]
    pub(super) fn callback_revision(&self, outer: u64, event: &Event) -> Option<u64> {
        use exact_core_scene::NativeEvent;
        if !self.producer.accepts_input(outer) {
            return None;
        }
        self.inner_revision(outer).or_else(|| {
            // Swift retargets retained dialogs and pickers. A navigation or presentation
            // delegate can finish against the preceding acknowledgement.
            let Event::Native {
                kind:
                    NativeEvent::Navigate
                    | NativeEvent::Activate
                    | NativeEvent::Close
                    | NativeEvent::RequestClose,
                ..
            } = event
            else {
                return None;
            };
            self.previous
                .filter(|&(revision, _)| revision == outer)
                .map(|(_, inner)| inner)
        })
    }

    pub fn take(&mut self, engine: &mut CoreEngine) -> Result<Option<scene::Revision>, String> {
        self.take_with_access(engine, false)
    }

    pub fn project_live(&self, engine: &CoreEngine) -> Result<Option<scene::Tables>, String> {
        let Some(core_tables) = engine.project_tables()? else {
            return Ok(None);
        };
        let (images, vectors) = engine.image_and_vector_rows()?;
        convert_tables(core_tables, &images, &vectors, true).map(Some)
    }

    pub fn take_with_access(
        &mut self,
        engine: &mut CoreEngine,
        accessible: bool,
    ) -> Result<Option<scene::Revision>, String> {
        self.take_inner(engine, accessible, false)
    }

    #[cfg(feature = "reports")]
    pub fn take_paired_with_access(
        &mut self,
        engine: &mut CoreEngine,
        accessible: bool,
    ) -> Result<Option<scene::Revision>, String> {
        self.take_inner(engine, accessible, true)
    }

    fn take_inner(
        &mut self,
        engine: &mut CoreEngine,
        accessible: bool,
        paired: bool,
    ) -> Result<Option<scene::Revision>, String> {
        if self.producer.taken {
            return Ok(None);
        }
        let inner = engine.take_revision()?.map(|rev| {
            let h = rev.header;
            Acknowledgement::new(h.session, h.revision, h.generation)
        });
        if let Some(ack) = inner {
            if self.producer.generation != ack.generation {
                self.producer.inner = scene::Producer::new(ack.session, ack.generation)?;
                self.producer.generation = ack.generation;
                self.producer.refused.clear();
                self.inner_shown = None;
                #[cfg(exact_native)]
                {
                    self.previous = None;
                    self.producer.secure_through.clear();
                }
            }
        } else if self.producer.snapshot().header.revision != 0 {
            return Ok(None);
        }
        let Some((core_tables, images, vectors, list_parents)) =
            engine.project_companion_snapshot()?
        else {
            return Ok(None);
        };
        let tables = convert_tables(core_tables, &images, &vectors, accessible)?;
        #[allow(unused_mut)]
        let mut rev = match self.producer.inner.walked(tables)? {
            Some(rev) => rev,
            #[cfg(exact_native)]
            None if engine.has_in_flight_commands() => self.producer.inner.effect_revision()?,
            None => {
                if let Some(ack) = inner {
                    let _ = engine.acknowledge(ack);
                    // No new image presentation displaced the previous one.
                    self.inner_shown =
                        Some((self.producer.snapshot().header.revision, ack.revision));
                }
                return Ok(None);
            }
        };
        #[cfg(feature = "reports")]
        if paired && rev.header.whole == 0 && !rev.removals.is_empty() && !list_parents.is_empty() {
            if let Some(held) = self.producer.inner.acknowledged_tables() {
                rev.replaces =
                    scene::row_pairs::collect_from_revision(held, &rev, &list_parents, None);
            }
        }
        #[cfg(not(feature = "reports"))]
        let _ = (paired, list_parents);
        self.inner_flight = inner;
        #[cfg(exact_native)]
        {
            let snapshot = self.producer.inner.snapshot();
            let secure = &mut self.producer.secure_through;
            secure.retain(|node, _| snapshot.item(*node).is_some());
            for (field, _) in snapshot.rows::<scene::FieldHints>().values() {
                if field.secure != 0 {
                    secure.insert(field.node, rev.header.revision);
                }
            }
        }
        self.producer.taken = true;
        Ok(Some(rev))
    }

    fn check_flight(&self, a: Acknowledgement) -> Result<(), Verdict> {
        if a.session != self.session() {
            return Err(Verdict::WrongSession);
        }
        let h = self.producer.snapshot().header;
        let generation = self
            .inner_flight
            .map_or(h.generation, |inner| inner.generation);
        if !self.producer.taken || a.revision != h.revision || a.generation != generation {
            return Err(Verdict::OutOfOrder);
        }
        Ok(())
    }

    fn acknowledge_with<T: Default>(
        &mut self,
        a: Acknowledgement,
        apply: impl FnOnce(Acknowledgement) -> Result<T, Verdict>,
    ) -> Result<T, Verdict> {
        self.check_flight(a)?;
        let scene_ack = scene::Acknowledgement::new(a.session, a.revision, a.generation);
        self.producer
            .inner
            .acknowledge(&scene_ack)
            .map_err(|_| Verdict::OutOfOrder)?;
        let value = if let Some(inner) = self.inner_flight {
            let value = apply(inner)?;
            self.presented(a.revision, inner.revision);
            self.inner_flight = None;
            value
        } else {
            T::default()
        };
        self.producer.taken = false;
        Ok(value)
    }

    pub fn acknowledge(&mut self, engine: &mut CoreEngine, a: Acknowledgement) -> Verdict {
        self.acknowledge_with(a, |inner| match engine.acknowledge(inner) {
            Verdict::Accepted => Ok(()),
            other => Err(other),
        })
        .err()
        .unwrap_or(Verdict::Accepted)
    }

    #[cfg(exact_native)]
    pub fn acknowledge_dialogs(
        &mut self,
        engine: &mut CoreEngine,
        a: Acknowledgement,
    ) -> Result<Vec<DialogCommand>, Verdict> {
        self.acknowledge_with(a, |inner| engine.acknowledge_dialogs(inner))
    }

    #[cfg(exact_native)]
    pub fn set_presented_dialogs(&mut self, engine: &mut CoreEngine, open: &[Node]) {
        engine.set_presented_dialogs(open);
    }

    pub fn refuse(&mut self, engine: &mut CoreEngine, a: Acknowledgement) -> Verdict {
        if let Err(v) = self.check_flight(a) {
            return v;
        }
        if let Some(inner) = self.inner_flight {
            let v = engine.refuse(inner);
            if v != Verdict::Accepted {
                return v;
            }
            self.inner_flight = None;
        }
        self.producer.inner.refused();
        self.producer.refused.push(a.revision);
        self.producer.taken = false;
        Verdict::Accepted
    }

    pub fn sizes<const SEED: u8>(
        &mut self,
        engine: &mut CoreEngine,
        sizes: &[ImageSize],
    ) -> Verdict {
        if sizes.is_empty() {
            return Verdict::Idle;
        }
        let header = self.producer.snapshot().header;
        if sizes.iter().any(|s| s.session != header.session) {
            return Verdict::WrongSession;
        }
        let verdict =
            engine.image_sizes_for_scene(header.session, header.revision, header.generation, sizes);
        if verdict == Verdict::Accepted {
            for size in sizes {
                if size.source.is_empty() {
                    self.applied_sizes.remove(&size.node);
                } else {
                    self.applied_sizes
                        .insert(size.node, (size.width, size.height));
                }
            }
        }
        verdict
    }

    #[cfg(all(exact_native, not(feature = "shown-archive")))]
    pub(super) fn dispatch_shown(
        &self,
        engine: &mut CoreEngine,
        shown: ShownIdentity,
        mut target: Target,
        event: Event,
    ) -> Verdict {
        if shown.construction.session != self.session() {
            return Verdict::WrongSession;
        }
        let Some(revision) = self.callback_revision(target.revision, &event) else {
            return Verdict::Dropped;
        };
        target.revision = revision;
        match Self::post_mapped(engine, shown, target, event, false) {
            Verdict::Queued => engine.run(),
            other => other,
        }
    }

    #[cfg(exact_native)]
    pub(super) fn post_mapped(
        engine: &mut CoreEngine,
        shown: ShownIdentity,
        target: Target,
        mut event: Event,
        secure: bool,
    ) -> Verdict {
        if let Event::Native { target: inner, .. } | Event::Submit { target: inner } = &mut event {
            inner.revision = target.revision;
        }
        let input: ShownInput = match event {
            Event::Text { node, text } => ShownInput::text(node, text, secure),
            Event::Native {
                target: inner_target,
                kind: exact_core_scene::NativeEvent::Key,
                value,
                ..
            } => ShownInput::key(inner_target, value, secure),
            other => ShownInput::from(other),
        };
        engine.post_shown(shown, target.revision, target.generation, input)
    }

    #[cfg(any(feature = "reports", test))]
    pub fn scroll_target<const ALLOW_OLD: bool>(
        &self,
        engine: &CoreEngine,
        t: exact_core_scene::Target,
    ) -> Result<bool, String> {
        let shown = self.producer.snapshot();
        if !(t.revision == shown.header.revision
            || ALLOW_OLD && t.revision != 0 && t.revision < shown.header.revision)
            || shown.inert(t.node)
            || !shown.item(t.node).is_some_and(|item| {
                item.node.generation == t.generation && item.node.flags & scene::flag::SCROLLS != 0
            })
        {
            return Ok(false);
        }
        let Some(core_tables) = engine.project_tables()? else {
            return Ok(false);
        };
        if ALLOW_OLD {
            return Ok(true);
        }
        if !engine.image_scroll_visible(t.node, t.generation) {
            return Ok(false);
        }
        // Earlier actions in this flush can change an unrelated label. Check
        // the scroller and its rows in preorder without rebuilding image tables.
        let mut items = core_tables
            .items
            .iter()
            .skip_while(|item| item.node.node != t.node);
        let mut remaining = 1;
        while remaining != 0 {
            let Some(item) = items.next() else {
                return Ok(false);
            };
            let Some(presented) = shown.item(item.node.node) else {
                return Ok(false);
            };
            if item.node.generation != presented.node.generation
                || item.children != presented.children
                || item.node.width != presented.node.width
                || item.node.height != presented.node.height
                || core_tables
                    .sides
                    .scroll_extents
                    .get(&u64::from(item.node.node))
                    .map(|(r, _)| (r.width, r.height))
                    != shown
                        .row::<scene::ScrollExtent>(item.node.node)
                        .map(|(r, _)| (r.width, r.height))
            {
                return Ok(false);
            }
            remaining = remaining - 1 + item.children.len();
        }
        Ok(true)
    }
}

impl exact_apple_session::LifecyclePublisher<CoreEngine> for CoreImageScene {
    type Publication = scene::Revision;
    const SCOPED_INPUT: bool = false;

    fn run(&mut self, engine: &mut CoreEngine) -> Verdict {
        engine.run()
    }

    fn take(&mut self, engine: &mut CoreEngine) -> Result<Option<Self::Publication>, String> {
        self.take_with_access(engine, false)
    }

    fn acknowledge(&mut self, engine: &mut CoreEngine, shown: Acknowledgement) -> Verdict {
        CoreImageScene::acknowledge(self, engine, shown)
    }

    fn refuse(&mut self, engine: &mut CoreEngine, shown: Acknowledgement) -> Verdict {
        CoreImageScene::refuse(self, engine, shown)
    }
}

fn map_kind(kind: u32) -> u32 {
    exact_core_scene::Kind::of(kind)
        .and_then(|k| scene::Kind::named(k.name()))
        .map_or(kind, |k| k as u32)
}

fn convert_tables(
    core: exact_core_scene::Tables,
    images: &[exact_apple_session::ImageNodeRow],
    vectors: &[exact_apple_session::VectorNodeRow],
    accessible: bool,
) -> Result<scene::Tables, String> {
    let mut base = serde_json::to_value(scene::Sides::default()).map_err(|e| e.to_string())?;
    let src = serde_json::to_value(&core.sides).map_err(|e| e.to_string())?;
    if let (Some(dst_map), Some(src_map)) = (base.as_object_mut(), src.as_object()) {
        for (k, v) in src_map {
            if dst_map.contains_key(k) {
                dst_map.insert(k.clone(), v.clone());
            }
        }
    }
    let mut sides: scene::Sides = serde_json::from_value(base).map_err(|e| e.to_string())?;
    if !accessible {
        for (authored, _) in sides.roles.values_mut() {
            authored.state = 0;
            authored.value = 0;
        }
    }
    let image_nodes: BTreeMap<u32, &exact_apple_session::ImageNodeRow> =
        images.iter().map(|row| (row.node, row)).collect();
    let mut items = Vec::with_capacity(core.items.len());
    for item in core.items {
        let mut node: scene::Node =
            serde_json::from_value(serde_json::to_value(item.node).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if let Some(img) = image_nodes.get(&node.node) {
            node.kind = scene::Kind::Image as u32;
            node.flags |= scene::Kind::Image.flags();
            if img.lazy {
                node.flags |= scene::flag::IMAGELAZY;
            }
        } else {
            node.kind = map_kind(node.kind);
        }
        items.push(scene::Item {
            node,
            children: item.children,
        });
    }
    for row in images {
        sides.images.insert(
            u64::from(row.node),
            (
                scene::ImageSource::new(row.node, row.kind),
                row.source.clone(),
            ),
        );
        if let Some(style) = scene::ImageStyle::for_image(
            row.node,
            row.fit,
            row.extend,
            row.tint,
            if row.kind == 2 {
                row.tint_role.unwrap_or(0).into()
            } else {
                0
            },
            row.symbol_rendering,
            row.palette.as_deref().unwrap_or_default(),
        ) {
            sides
                .imagery
                .insert(u64::from(row.node), (style, String::new()));
        }
    }
    #[cfg(exact_vectors)]
    for row in vectors {
        // Keep the parsed path from the same core revision as the projected paint.
        let path = sides
            .vectors
            .remove(&u64::from(row.node))
            .map(|(_, path)| path)
            .unwrap_or_default();
        sides.vectors.insert(
            u64::from(row.node),
            (
                scene::VectorPaint::new(
                    row.node,
                    row.site,
                    row.current.0,
                    row.current.1,
                    row.current.2,
                    row.fill.0,
                    row.fill.1,
                    row.fill.2,
                    row.stroke.0,
                    row.stroke.1,
                    row.stroke.2,
                    f32::from_bits(row.metrics[0]),
                    f32::from_bits(row.metrics[1]),
                    f32::from_bits(row.metrics[2]),
                ),
                path,
            ),
        );
    }
    #[cfg(not(exact_vectors))]
    let _ = vectors;
    Ok(scene::Tables {
        roots: core.roots,
        items,
        sides,
    })
}

#[cfg(all(test, feature = "reports"))]
mod row_pairs_tests {
    use super::*;

    struct Fixed;
    impl Platform for Fixed {
        fn measure(&self, text: &str, size: f32, _: f32) -> Metrics {
            Metrics::new((text.len() as f32) * (size / 2.), size, size * 0.75)
        }
    }

    #[test]
    fn take_paired_emits_image_list_pairs_while_take_with_access_emits_none_and_fields_stay_unpaired(
    ) {
        let cards_src = include_str!("../../tool/tests/list/row_recycle/cards.contract");
        let cards_plan = contract::compile(cards_src).unwrap().encode();
        let viewport = Viewport {
            width: 390.,
            height: 844.,
            font: 17.,
        };
        let mut engine =
            exact_apple_session::core_engine(&cards_plan, 77, Box::new(Fixed), viewport).unwrap();
        assert_eq!(engine.open("/").unwrap(), "/");
        let mut companion = CoreImageScene::new(77).unwrap();

        // First revision is whole: 0 pairs.
        let whole = companion
            .take_paired_with_access(&mut engine, false)
            .unwrap()
            .expect("initial image scene");
        assert_eq!(whole.header.whole, 1);
        assert!(whole.replaces.is_empty());
        let h = whole.header;
        assert_eq!(
            companion.acknowledge(
                &mut engine,
                Acknowledgement::new(h.session, h.revision, h.generation)
            ),
            Verdict::Accepted
        );

        // Scroll to swap rows: `take_paired_with_access` must emit pairs over `Kind::Image` subtrees.
        let list_id = companion
            .producer
            .snapshot()
            .tables()
            .items
            .iter()
            .find(|i| i.node.flags & scene::flag::SCROLLS != 0)
            .expect("list scroller")
            .node
            .node;
        let list_gen = companion
            .producer
            .snapshot()
            .item(list_id)
            .unwrap()
            .node
            .generation;
        let value = "640".as_bytes().to_vec();
        let record = exact_core_scene::Observation {
            session: h.session,
            revision: h.revision,
            generation: h.generation,
            node: list_id,
            node_generation: list_gen,
            interaction: 0,
            kind: exact_core_scene::Observed::Scroll as u32,
            phase: exact_core_scene::Phase::Changed as u32,
            value_offset: 0,
            value_count: value.len() as u32,
        };
        assert_eq!(
            engine.post(Event::Observed { record, value }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);

        let delta = companion
            .take_paired_with_access(&mut engine, false)
            .unwrap()
            .expect("paired image delta");
        assert_eq!(delta.header.whole, 0);
        assert!(
            !delta.replaces.is_empty(),
            "CoreImageScene::take_paired_with_access must emit row pairs for cards.contract"
        );
        assert!(
            delta
                .nodes
                .iter()
                .any(|n| n.kind == scene::Kind::Image as u32),
            "companion revision must carry Kind::Image nodes"
        );
        let dh = delta.header;
        assert_eq!(
            companion.acknowledge(
                &mut engine,
                Acknowledgement::new(dh.session, dh.revision, dh.generation)
            ),
            Verdict::Accepted
        );

        // Unpaired `take_with_access` must emit 0 pairs on the next scroll.
        let list_gen2 = companion
            .producer
            .snapshot()
            .item(list_id)
            .unwrap()
            .node
            .generation;
        let value2 = "1280".as_bytes().to_vec();
        let record2 = exact_core_scene::Observation {
            session: dh.session,
            revision: dh.revision,
            generation: dh.generation,
            node: list_id,
            node_generation: list_gen2,
            interaction: 0,
            kind: exact_core_scene::Observed::Scroll as u32,
            phase: exact_core_scene::Phase::Changed as u32,
            value_offset: 0,
            value_count: value2.len() as u32,
        };
        assert_eq!(
            engine.post(Event::Observed {
                record: record2,
                value: value2,
            }),
            Verdict::Queued
        );
        assert_eq!(engine.run(), Verdict::Accepted);
        let unpaired = companion
            .take_with_access(&mut engine, false)
            .unwrap()
            .expect("unpaired image delta");
        assert_eq!(unpaired.header.whole, 0);
        assert!(
            unpaired.replaces.is_empty(),
            "unpaired take_with_access must emit 0 pairs"
        );
    }
}
