use super::*;

#[test]
fn mounted_notice_keeps_position_and_scroll_padding_after_a_window_change() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/notice-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/notice-inset.plan"
    )))
    .unwrap();
    fn check<const D: bool, const E: bool, const R: bool, const S: u32>(
        mut engine: CoreEngine<D, E, R, S>,
        preferences: u32,
    ) where
        CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
    {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.safe_area.top = 47.;
        // Reduced motion retains the raw viewport sample. Also check the compact window.
        sample.preferences = preferences;
        sample.safe_area.right = 179. / 3.;
        sample.safe_area.bottom = 34.5;
        sample.safe_area.left = 9.;
        let before = (16., 0., 0., 0.);
        let direct = if preferences == 0 {
            59.671875
        } else {
            179. / 3.
        };
        let positive = (75.671875, 18.5, direct, 18.5);
        let negative = (52.296875, 41.875, 52.296875, 34.5);
        let fractional = (66.953125, 27.1875, 59.671875, 27.1875);
        for (action, position, padding, credit, trailing) in [
            ("show", (-16., 16.), (16., 24.), (0., 0.), before),
            ("insets", (-7., 63.), (25., 71.), (9., 47.), positive),
            ("switch", (-7., 47.), (25., 47.), (9., 47.), positive),
            ("resize", (-7., 16.), (25., 16.), (9., 12.), positive),
            ("shift", (16.375, 12.), (1.625, 12.), (1.625, 12.), negative),
            (
                "switch",
                (16.375, 4.625),
                (1.625, 36.),
                (1.625, 12.),
                negative,
            ),
            (
                "refine",
                (1.6875, 19.296875),
                (16.296875, 36.),
                (9., 12.),
                fractional,
            ),
            (
                "zero",
                (9., 12.),
                (9., 36.),
                (9., 12.),
                (59.65625, 34.5, 59.65625, 34.5),
            ),
            (
                "near",
                (-7., 28.),
                (25., 36.),
                (9., 12.),
                (75.65625, 18.5, 59.671875, 18.5),
            ),
            (
                "combine",
                (-3., 24.),
                (21., 36.),
                (9., 12.),
                (75.671875, 22.5, direct, 22.5),
            ),
            (
                "cancel",
                (13., 8.),
                (5., 24.),
                (5., 12.),
                (59.65625, 38.5, 59.65625, 34.5),
            ),
        ] {
            if matches!(action, "insets" | "resize") {
                if action == "resize" {
                    sample.safe_area.top = 12.;
                }
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            } else {
                let node = find(&mut engine, action);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            }
            drain_scene(&mut engine, &mut scene);
            let notice = scene.item(find(&mut engine, "notice")).unwrap().node;
            assert_eq!((notice.x, notice.y), position, "{action}");
            if matches!(action, "show" | "insets" | "resize") {
                assert_eq!(notice.width, 269.5, "{action}");
            }
            let child = scene.item(find(&mut engine, "child")).unwrap().node;
            assert_eq!((child.x, child.y), padding, "{action}");
            if action == "insets" {
                let fallback = find(&mut engine, "fallback-port");
                let value = engine
                    .scroll_clearance(scene.header.revision, fallback)
                    .unwrap();
                assert_eq!(
                    (value.padding.right, value.credit.right),
                    (75.65625, 59.671875),
                    "fallback at {preferences}, selection {S}"
                );
            }
            let port = find(&mut engine, "port");
            let value = engine
                .scroll_clearance(scene.header.revision, port)
                .unwrap();
            let paid = value.credit;
            assert_eq!((paid.left, paid.top), credit, "{action}");
            let used = value.padding;
            assert_eq!(
                (used.right, used.bottom, paid.right, paid.bottom),
                trailing,
                "{action}"
            );
        }
    }
    for preferences in [1, 0] {
        check(CoreEngine::new(&plan, 7, measured()).unwrap(), preferences);
        check(
            CoreEngine::<
                { LINKS.data.is_some() },
                { edits(&LINKS) },
                { routes(&LINKS) },
                { LINKS.selection() },
            >::product(&plan, 7, measured(), LINKS)
            .unwrap(),
            preferences,
        );
    }
}

#[test]
fn mounted_owner_preserves_flex_shrink_and_credits_the_extended_edge() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/owner-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/owner-inset.plan"
    )))
    .unwrap();
    let mut engine = CoreEngine::<
        { LINKS.data.is_some() },
        { edits(&LINKS) },
        { routes(&LINKS) },
        { LINKS.selection() },
    >::product(&plan, 7, measured(), LINKS)
    .unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let node = find(&mut engine, "page");
    let page = ContentOwnerId {
        node,
        generation: scene.item(node).unwrap().node.generation,
    };
    let port = find(&mut engine, "port");
    let child = find(&mut engine, "child");
    let peer = find(&mut engine, "peer");
    let control = find(&mut engine, "control");
    for (top, gap) in [(47., 16.), (12., 16.), (12., 7.375), (47., 7.375)] {
        if top == 12. && gap == 7.375 {
            let node = find(&mut engine, "shift");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        } else {
            let owner = OwnerSample {
                width: VIEWPORT.width,
                height: VIEWPORT.height,
                cover: 0,
                safe_area: SafeAreaInsets {
                    top,
                    ..Default::default()
                },
            };
            assert_eq!(
                engine.update_owner_with_keyboard(page, Some(owner), 0.),
                Verdict::Accepted
            );
        }
        drain_scene(&mut engine, &mut scene);
        let frame = |id| scene.item(id).unwrap().node;
        let extended = frame(port);
        let sibling = frame(peer);
        let other = frame(control);
        assert_eq!(
            (sibling.y, sibling.height),
            (other.y, other.height),
            "top={top}, gap={gap}"
        );
        assert_eq!((extended.y, extended.height), (-top, other.y + top));
        assert_eq!(frame(child).y, top.max(gap));
        let paid = engine.scroll_padding(scene.header.revision, port).unwrap();
        assert_eq!(paid.top, top);
    }
}

#[test]
fn mounted_notice_activates_window_fallback_and_compares_sums() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/comparison-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/comparison-inset.plan"
    )))
    .unwrap();
    fn check<const D: bool, const E: bool, const R: bool, const S: u32>(
        mut engine: CoreEngine<D, E, R, S>,
    ) where
        CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
    {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.safe_area.top = 11.;
        sample.safe_area.left = 6.;
        sample.safe_area.right = 8.;
        sample.safe_area.bottom = 179. / 3.;
        assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
        for (action, used, credit) in [
            ("", (13., 16., 12.), (11., 6., 8.)),
            ("enable", (16., 16., 12.), (11., 6., 8.)),
            ("shift", (11., 16., 3.), (11., 6., 3.)),
            ("fractional", (11., 16., 3.), (11., 6., 3.)),
            ("fallback", (11., 16., 3.), (11., 6., 3.)),
            ("credit", (11., 16., 3.), (11., 6., 3.)),
            ("cancel", (11., 16., 3.), (11., 6., 3.)),
        ] {
            if !action.is_empty() {
                let node = find(&mut engine, action);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            }
            drain_scene(&mut engine, &mut scene);
            let child = scene.item(find(&mut engine, "child")).unwrap().node;
            assert_eq!((child.y, child.x), (used.0, used.1), "{action}");
            let port = find(&mut engine, "port");
            let value = engine
                .scroll_clearance(scene.header.revision, port)
                .unwrap();
            let p = value.padding;
            let c = value.credit;
            assert_eq!((p.top, p.left, p.right), used, "{action}");
            assert_eq!((c.top, c.left, c.right), credit, "{action}");
            if !action.is_empty() {
                for (id, reads_inset) in [
                    ("clamp-first", action == "fallback"),
                    ("clamp-last", action != "fallback"),
                ] {
                    let port = find(&mut engine, id);
                    let edge = engine
                        .scroll_clearance(scene.header.revision, port)
                        .unwrap();
                    let expected = if reads_inset { (used.0, 11.) } else { (0., 0.) };
                    assert_eq!(
                        (edge.padding.top, edge.credit.top),
                        expected,
                        "{id} {action}"
                    );
                    if id == "clamp-first" {
                        assert_eq!(scene.item(port).unwrap().node.x, -211.);
                    }
                }
                let sum = find(&mut engine, "sum");
                let edge = engine.scroll_clearance(scene.header.revision, sum).unwrap();
                let p = edge.padding;
                let expected = if action == "enable" {
                    (27., 5., 0.)
                } else {
                    (14., 15., 6.)
                };
                assert_eq!((p.top, p.left, p.right), expected, "{action}");
                assert_eq!(edge.credit.top, 11., "{action}");
                let mixed = find(&mut engine, "mixed");
                let edge = engine
                    .scroll_clearance(scene.header.revision, mixed)
                    .unwrap();
                assert_eq!((edge.padding.top, edge.padding.left), (0., 0.), "{action}");
                assert_eq!((edge.credit.top, edge.credit.left), (0., 0.), "{action}");
                assert_eq!(edge.padding.bottom, 33_554_432., "{action}");
                assert_eq!(edge.padding.right, edge.padding.bottom, "{action}");
                let child = find(&mut engine, "indeterminate-child");
                let frame = scene.item(child).unwrap().node;
                assert_eq!((frame.x, frame.y), (0., 0.), "{action}, selection {S}");
                let folded = find(&mut engine, "folded");
                let state = engine
                    .scroll_clearance(scene.header.revision, folded)
                    .unwrap();
                let expected = match action {
                    "enable" => (16., 11.),
                    "fallback" => (12., 0.),
                    "credit" => (43., 0.),
                    "cancel" => (0., 0.),
                    _ => (11., 11.),
                };
                assert_eq!((state.padding.top, state.credit.top), expected, "{action}");
                assert_eq!(state.padding.left, 12., "{action}");
                assert_eq!(state.padding.bottom, 33_554_432., "{action}");
            }
            let bottom = match action {
                "shift" | "cancel" => (59.65625, 59.65625),
                "fractional" | "fallback" => (61.765625, 59.671875),
                "credit" => (59., 59.),
                _ => (67.671875, 59.671875),
            };
            assert_eq!((p.bottom, c.bottom), bottom, "{action}");
        }
    }
    check(CoreEngine::new(&plan, 7, measured()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap(),
    );
}

#[test]
fn mounted_choices_keep_option_payloads_and_follow_the_host_body() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/returned-inset.with.rs"));
    const PIXELS: Links = include!(concat!(env!("OUT_DIR"), "/returned-inset.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/returned-inset.plan"
    )))
    .unwrap();
    assert!(LINKS.styles.unwrap().named.is_some());
    assert!(PIXELS.styles.unwrap().named.is_none());
    fn check<const D: bool, const E: bool, const R: bool, const S: u32>(
        mut engine: CoreEngine<D, E, R, S>,
        preferences: u32,
    ) where
        CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
    {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.preferences = preferences;
        sample.safe_area.top = 11.;
        sample.safe_area.left = 6.;
        sample.safe_area.right = 8.;
        // A hidden row can record a viewport without publishing a frame.
        assert!(matches!(
            engine.resize_with_sample(sample),
            Verdict::Accepted | Verdict::Idle
        ));
        drain_scene(&mut engine, &mut scene);
        let direct = find(&mut engine, "direct");
        let zero = find(&mut engine, "zero");
        let mut gap = 1.5;
        let mut mounted = None;
        for (action, font, expected) in [
            ("show", 17., (43., 6., 34., 25.5)),
            ("resize", 20., (43., 6., 40., 30.)),
            ("swap", 20., (12.5, 45., 8., 30.)),
            ("shift", 20., (14., 45., 8., 60.)),
            ("swap", 20., (43., 6., 40., 60.)),
            ("resize", 24., (43., 6., 48., 72.)),
        ] {
            if action == "resize" {
                sample.font = font;
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            } else {
                let node = find(&mut engine, action);
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            }
            drain_scene(&mut engine, &mut scene);
            if action == "shift" {
                gap = 3.;
            }
            let edges = engine
                .scroll_clearance(scene.header.revision, zero)
                .unwrap()
                .padding;
            assert_eq!((edges.top, edges.bottom), (gap, gap), "{action} {font}");
            let port = find(&mut engine, "port");
            assert_eq!(*mounted.get_or_insert(port), port);
            let p = engine
                .scroll_clearance(scene.header.revision, port)
                .unwrap()
                .padding;
            assert_eq!(
                (p.top, p.left, p.right, p.bottom),
                expected,
                "{action} {font}"
            );
            assert_eq!(
                scene.item(direct).unwrap().node.height,
                expected.3,
                "{action}"
            );
        }
    }
    for preferences in [0, 1] {
        check(CoreEngine::new(&plan, 7, measured()).unwrap(), preferences);
        check(
            CoreEngine::<
                { LINKS.data.is_some() },
                { edits(&LINKS) },
                { routes(&LINKS) },
                { LINKS.selection() },
            >::product(&plan, 7, measured(), LINKS)
            .unwrap(),
            preferences,
        );
    }
}

#[test]
fn an_option_field_alone_keeps_the_body_dependency_under_a_fixed_font() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/option-inset.with.rs"));
    const PIXELS: Links = include!(concat!(env!("OUT_DIR"), "/option-inset.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/option-inset.plan"
    )))
    .unwrap();
    assert!(LINKS.styles.unwrap().named.is_some());
    assert!(PIXELS.styles.unwrap().named.is_none());
    fn check<const D: bool, const E: bool, const R: bool, const S: u32>(
        mut engine: CoreEngine<D, E, R, S>,
        preferences: u32,
    ) where
        CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
    {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let port = find(&mut engine, "port");
        let node = find(&mut engine, "toggle");
        for (font, expected) in [(None, 34.), (Some(22.), 44.), (Some(27.), 54.), (None, 16.)] {
            if let Some(font) = font {
                let mut sample = ViewportSample::from_viewport(Viewport { font, ..VIEWPORT });
                sample.preferences = preferences;
                assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
            } else {
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            assert_eq!(
                engine
                    .scroll_clearance(scene.header.revision, port)
                    .unwrap()
                    .padding
                    .top,
                expected
            );
        }
    }
    for preferences in [0, 1] {
        check(CoreEngine::new(&plan, 7, measured()).unwrap(), preferences);
        check(
            CoreEngine::<
                { LINKS.data.is_some() },
                { edits(&LINKS) },
                { routes(&LINKS) },
                { LINKS.selection() },
            >::product(&plan, 7, measured(), LINKS)
            .unwrap(),
            preferences,
        );
    }
}

fn check_inset_actions<const D: bool, const E: bool, const R: bool, const S: u32>(
    mut engine: CoreEngine<D, E, R, S>,
    preferences: u32,
    expected: [(f32, f32); 3],
) where
    CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
{
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let mut sample = ViewportSample::from_viewport(VIEWPORT);
    sample.preferences = preferences;
    sample.safe_area.top = 179. / 3.;
    sample.safe_area.left = 9.;
    assert!(matches!(
        engine.resize_with_sample(sample),
        Verdict::Idle | Verdict::Accepted
    ));
    for (action, position) in [None, Some("enable"), Some("shift")]
        .into_iter()
        .zip(expected)
    {
        if let Some(action) = action {
            let node = find(&mut engine, action);
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted, "{action}");
        }
        drain_scene(&mut engine, &mut scene);
        let child = scene.item(find(&mut engine, "child")).unwrap().node;
        assert_eq!((child.x, child.y), position, "{action:?}");
    }
}

#[test]
fn a_second_action_copies_calculated_padding_from_a_record_and_list() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/copied-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/copied-inset.plan"
    )))
    .unwrap();
    let expected = [(5., 4.), (5., 4.), (21., 71.671875)];
    for preferences in [0, 1] {
        let full = CoreEngine::new(&plan, 7, measured()).unwrap();
        let product = CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap();
        check_inset_actions(full, preferences, expected);
        check_inset_actions(product, preferences, expected);
    }
}

#[test]
fn a_shared_component_keeps_the_mounted_and_live_calculated_prop() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/component-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/component-inset.plan"
    )))
    .unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.component_uses.len(), 2);
    let expected = [(8., 8.), (75.671875, 75.671875), (75.671875, 62.671875)];
    for preferences in [0, 1] {
        let full = CoreEngine::new(&plan, 7, measured()).unwrap();
        let product = CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap();
        check_inset_actions(full, preferences, expected);
        check_inset_actions(product, preferences, expected);
    }
}

#[test]
fn forwarded_inset_actions_keep_their_own_pixel_terms() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/forwarded-inset.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/forwarded-inset.plan"
    )))
    .unwrap();
    assert_eq!(plan.component_use_frames.len(), 2);
    fn check<const D: bool, const E: bool, const R: bool, const S: u32>(
        mut engine: CoreEngine<D, E, R, S>,
        preferences: u32,
    ) where
        CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
    {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let mut sample = ViewportSample::from_viewport(VIEWPORT);
        sample.preferences = preferences;
        sample.safe_area.top = 179. / 3.;
        assert!(matches!(
            engine.resize_with_sample(sample),
            Verdict::Accepted | Verdict::Idle
        ));
        let port = find(&mut engine, "port");
        let child = find(&mut engine, "child");
        for (action, expected) in [
            ("enable", 71.671875),
            ("alt", 6.),
            ("reset-alt", 73.671875),
            ("reset-enable", 4.),
            ("stage", 4.),
            ("copy", 76.671875),
        ] {
            let node = find(&mut engine, action);
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted, "{action}");
            drain_scene(&mut engine, &mut scene);
            let padding = engine
                .scroll_clearance(scene.header.revision, port)
                .unwrap()
                .padding;
            assert_eq!(padding.top, expected, "{action}");
            assert_eq!(scene.item(child).unwrap().node.y, expected, "{action}");
        }
    }
    for preferences in [0, 1] {
        check(CoreEngine::new(&plan, 7, measured()).unwrap(), preferences);
        let product = CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, measured(), LINKS)
        .unwrap();
        check(product, preferences);
    }
}
