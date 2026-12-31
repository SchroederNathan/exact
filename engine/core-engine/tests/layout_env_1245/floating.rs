use super::*;

#[test]
fn an_absolute_box_clears_the_bars_from_its_containing_block() {
    let plan = compile(
        r#"component App
  view
    main width="100%" height="100%" viewport-fit="cover" position="relative"
      column testId="plain"
        view testId="bottom" position="absolute" right=12 bottom="calc(12px + var(--exact-safe-area-inset-bottom, 0px))" width=56 height=56 padding-bottom="var(--exact-safe-area-inset-bottom, 0px)"
          view testId="inside" height="100%"
        view testId="top" position="absolute" top="var(--exact-safe-area-inset-top)" left=0 width=80 height=40
        view testId="margin" position="absolute" bottom=0 left=0 margin-bottom="var(--exact-safe-area-inset-bottom)" width=80 height=40
      view position="absolute" top=200 left=0 width=300 height=300
        view testId="clear" position="absolute" bottom="calc(12px + var(--exact-safe-area-inset-bottom, 0px))" width=56 height=56
"#,
    );
    let mut sample = sample_at(402., 874.);
    sample.safe_area.top = 62.;
    sample.safe_area.bottom = 34.;
    let mut engine = CoreEngine::new(&plan, 1, host(sample.viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    let mut top = |name: &str| node_frame(&mut engine, &scene, name).1;
    assert_eq!(top("bottom"), 874. - 34. - 12. - 56.);
    assert_eq!(top("top"), 62.);
    assert_eq!(top("margin"), 874. - 34. - 40.);
    assert_eq!(
        top("clear"),
        300. - 12. - 56.,
        "this block ends above the bar"
    );
    // The box itself is clear of the bar, so its padding is zero.
    assert_eq!(node_frame(&mut engine, &scene, "inside").3, 56.);

    sample.safe_area.bottom = 0.;
    assert_eq!(engine.resize_with_sample(sample), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(
        node_frame(&mut engine, &scene, "bottom").1,
        874. - 12. - 56.
    );
}

/// A page without a positioned box places a floating one from the viewport, however long its
/// content is. The side insets come and go as the window turns.
#[test]
fn a_floating_box_clears_the_bars_from_the_viewport() {
    use exact_core_plan::{native_tables::NativeTables, StyleColumn};
    let inset = |side: &str| format!("calc(12px + var(--exact-safe-area-inset-{side}, 0px))");
    let boxes = |position: &str| {
        let place = [("right", "bottom"), ("left", "top")].map(|(x, y)| {
            let [across, down] = [x, y].map(inset);
            format!(
                "      view testId=\"{x}\" position=\"{position}\" {x}=\"{across}\" {y}=\"{down}\" width=56 height=56\n"
            )
        });
        place.concat()
    };
    for (position, height) in [
        ("absolute", "20px"),
        ("absolute", "3000px"),
        ("fixed", "20px"),
        ("fixed", "3000px"),
    ] {
        let plan = compile(&format!(
            "component App\n  view\n    main viewport-fit=\"cover\" width=\"100%\"\n      view height=\"{height}\"\n{}",
            boxes(position)
        ));
        let open = |sample: ViewportSample| {
            let mut links = exact_core_link::dynamic(StyleColumn::Web);
            // The Linux host draws fixed boxes.
            links.native = Some(&NativeTables::GTK);
            let mut engine =
                CoreEngine::selected(&plan, 1, host(sample.viewport()), links).unwrap();
            assert_ne!(engine.resize_with_sample(sample), Verdict::CommitRefused);
            engine.open("/").unwrap();
            (engine, Snapshot::default())
        };
        let shown = |(engine, scene): &mut (CoreEngine, Snapshot)| {
            sync_snapshot(engine, scene);
            ["right", "left"].map(|id| {
                let frame = node_frame(engine, scene, id);
                (frame.0, frame.1)
            })
        };
        let mut upright = sample_at(402., 874.);
        (upright.safe_area.top, upright.safe_area.bottom) = (62., 34.);
        let mut turned = sample_at(874., 402.);
        (turned.safe_area.left, turned.safe_area.right) = (62., 62.);
        turned.safe_area.bottom = 21.;
        let expected = [
            (upright, [(402. - 68., 874. - 34. - 68.), (12., 74.)]),
            (turned, [(874. - 62. - 68., 402. - 21. - 68.), (74., 12.)]),
        ];
        let mut page = open(upright);
        for (sample, places) in expected.into_iter().chain([expected[0]]) {
            assert_ne!(page.0.resize_with_sample(sample), Verdict::CommitRefused);
            assert_eq!(shown(&mut page), places, "{position} {height}");
            assert_eq!(shown(&mut open(sample)), places, "{position} {height}");
        }
    }
}
