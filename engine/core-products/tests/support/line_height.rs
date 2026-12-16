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
    if let Some(height) = initial {
        let letter = find(&mut engine, "letter");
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
}

#[test]
fn cleared_pixel_line_height_inherits_until_the_next_update() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/cleared-leading.with.rs"));
    let plan = Plan::decode(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/cleared-leading.plan"
    )))
    .unwrap();
    let sizes = [(13., 20.), (40.5, 20.), (24., 20.), (13., 20.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), Some(40.), sizes);
    check(
        CoreEngine::<
            { LINKS.data.is_some() },
            { edits(&LINKS) },
            { routes(&LINKS) },
            { LINKS.selection() },
        >::product(&plan, 7, host(), LINKS)
        .unwrap(),
        Some(40.),
        sizes,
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
