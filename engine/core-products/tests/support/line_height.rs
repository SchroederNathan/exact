use super::*;

struct Leading;
impl exact_scene::text::StyledPlatform for Leading {
    fn measure(&self, request: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(24., request.runs[0].style.line_height.unwrap_or(24.), 9.)
    }
}

fn host() -> HostInputs {
    HostInputs {
        platform: Box::new(Leading),
        ..measured()
    }
}

fn check<const N: usize>(mut engine: impl Engine, initial: Option<f32>, updates: [(f32, f32); N]) {
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let mut first = None;
    if let Some(height) = initial {
        let letter = find(&mut engine, "letter");
        assert_eq!(*first.get_or_insert(letter), letter);
        assert_eq!(scene.item(letter).unwrap().node.height, height);
    } else {
        assert!(matches!(
            engine
                .sync(Question::Find {
                    test_id: "letter".into()
                })
                .unwrap(),
            Answered::Node(None)
        ));
    }
    for (height, font) in updates {
        let node = find(&mut engine, "go");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        drain_scene(&mut engine, &mut scene);
        let letter = find(&mut engine, "letter");
        assert_eq!(*first.get_or_insert(letter), letter);
        assert_eq!(scene.item(letter).unwrap().node.height, height);
        assert_eq!(scene.row::<exact_scene::Font>(letter).unwrap().0.size, font);
    }
}

#[test]
fn pixel_line_height_mounts_without_other_style_tables() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/mounted-leading.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/mounted-leading.without.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/mounted-leading.plan"
    )))
    .unwrap();
    let sizes = [(40., 20.), (40.5, 20.25)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), None, sizes);
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
        None,
        sizes,
    );
    assert_ne!(LINKS.selection() & MOUNTED_STYLE, 0);
    assert_eq!(WITHOUT.selection() & MOUNTED_STYLE, 0);
    const MISSING_READER: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            parse: WITHOUT.styles.unwrap().parse,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    const MISSING_TABLE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            baked: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    for links in [MISSING_READER, MISSING_TABLE] {
        let missing = links
            .in_column(StyleColumn::Ios)
            .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() }>(&plan)
            .unwrap()
            .missing;
        assert!(!missing.contains_key("evaluator.body-unlinked"));
        assert!(
            missing.contains_key("regions.style-binding.computed"),
            "{missing:?}"
        );
    }
    let unmounted = LINKS
        .in_column(StyleColumn::Ios)
        .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() & !MOUNTED_STYLE }>(&plan)
        .unwrap()
        .missing;
    assert!(
        unmounted.contains_key("regions.style-binding.computed"),
        "{unmounted:?}"
    );
}

#[test]
fn a_calculated_line_height_from_a_fixed_helper_mounts() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/template-leading.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/template-leading.plan"
    )))
    .unwrap();
    let sizes = [(38., 20.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), None, sizes);
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
        None,
        sizes,
    );
}

#[test]
fn cleared_pixel_line_height_inherits_until_the_next_update() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/cleared-leading.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/cleared-leading.plan"
    )))
    .unwrap();
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let ids = ["letter", "mounted"];
        let first = ids.map(|id| find(&mut engine, id));
        for (index, height) in [40., 13., 40.5, 24., 13., 18., 13.].into_iter().enumerate() {
            if index > 0 {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                drain_scene(&mut engine, &mut scene);
            }
            for (id, node) in ids.into_iter().zip(first) {
                assert_eq!(find(&mut engine, id), node);
                assert_eq!(
                    scene.item(node).unwrap().node.height,
                    height,
                    "{id} at {index}"
                );
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, 20.);
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
    );
}

#[test]
fn keyed_line_height_follows_the_numeric_factor() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/keyed-leading.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/keyed-leading.plan"
    )))
    .unwrap();
    let sizes = [(40., 20.), (50., 20.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), Some(30.), sizes);
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
        Some(30.),
        sizes,
    );
}

#[test]
fn live_rem_line_height_tracks_the_body_under_a_fixed_font() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/relative-leading.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/relative-leading.plan"
    )))
    .unwrap();
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let nodes = ["direct", "mounted"].map(|id| find(&mut engine, id));
        for (font, expected) in [
            (None, 25.5),
            (Some(24.), 36.),
            (Some(16.), 24.),
            (None, 32.),
            (Some(28.), 56.),
        ] {
            if let Some(font) = font {
                assert_eq!(
                    engine.resize(Viewport { font, ..VIEWPORT }),
                    Verdict::Accepted
                );
            } else {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            for node in nodes {
                assert_eq!(scene.item(node).unwrap().node.height, expected, "{font:?}");
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, 20.);
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
    );
}
