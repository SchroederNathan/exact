use super::*;

const SOURCE: &str = r#"
type Rect = { x: number, y: number, width: number, height: number }
type Insets = { left: number, right: number }
type Region = { id: number, kind: string, frame: Rect?, margins: Insets, active: bool }
type Box = { regions: Region[]? }
fn describe(r: Region) -> string = match r.frame { case some(f) => `${r.id} ${r.kind} ${r.active} ${f.x} ${f.y} ${f.width} ${f.height} ${r.margins.left} ${r.margins.right}`, case none => "missing" }
fn textOf(b: Box) -> string = match b.regions { case some(all) => all.length == 0 ? "empty" : all.map(r => describe(r)).join(";"), case none => "absent" }
routes nav
  home "/"
component App
  resource box = exactGeometry("target") as shape Box
  view
    main width="100%" height="100%"
      for page in stack(nav) key=page.id
        column position="absolute" inset=0 testId="owner" navigationKey=`${page.id}`
          column id="target" position="absolute" top=60 height=12 width=20
          text textOf(box) testId="result"
"#;

#[test]
fn reserved_regions_require_a_native_sample() {
    let plan = compile(SOURCE);
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(951., 669.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_text(&mut engine, &scene, "result"), "absent");
}
use exact_core_plan::{NativeBand, NativeReport, ReservedRegion};

#[test]
fn reserved_regions_follow_the_nearest_allocation() {
    let plan = compile(SOURCE);
    let sample = sample_at(951., 669.);
    let mut engine = CoreEngine::new(&plan, 1, host(sample.viewport())).unwrap();
    let band = NativeBand {
        available: 1,
        ..Default::default()
    };
    let mut hinge = ReservedRegion {
        id: 1,
        frame: [455.5, 0., 40., 669.],
        margins: [0., 20., 0., 20.],
        ..Default::default()
    };
    let corner = ReservedRegion {
        id: 2,
        kind: 1,
        active: 1,
        frame: [867., 0., 84., 124.],
        ..Default::default()
    };
    let bands = &[band];
    let document = NativeReport {
        bands,
        reserved: Some(&[hinge, corner]),
    };
    assert_eq!(
        engine.resize_native(sample, 0., document),
        Verdict::Accepted
    );
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let page = "1 division false 455.5 0 40 669 20 20;2 occlusion true 867 0 84 124 0 0";
    assert_eq!(node_text(&mut engine, &scene, "result"), page);
    let owner = mounted(&mut engine, &scene, "owner");
    let sheet = OwnerSample {
        width: 935.,
        height: 300.,
        cover: 1,
        safe_area: sample.safe_area,
    };
    let empty = NativeReport {
        bands,
        reserved: Some(&[]),
    };
    assert_eq!(
        engine.update_controller_native(owner, sheet, None, [0.; 2], Default::default(), empty),
        Verdict::Accepted
    );
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_text(&mut engine, &scene, "result"), "empty");
    hinge.frame = [447.5, -327., 40., 669.];
    for active in [0, 1] {
        hinge.active = active;
        let local = NativeReport {
            bands,
            reserved: Some(&[hinge]),
        };
        for expected in [Verdict::Accepted, Verdict::Idle] {
            let pass = engine.viewport_layout_pass();
            assert_eq!(
                engine.update_controller_native(
                    owner,
                    sheet,
                    None,
                    [0.; 2],
                    Default::default(),
                    local
                ),
                expected
            );
            assert_eq!(engine.viewport_layout_pass(), pass);
            sync_snapshot(&mut engine, &mut scene);
            assert_eq!(
                node_text(&mut engine, &scene, "result"),
                format!("1 division {} 447.5 -327 40 669 20 20", active != 0)
            );
        }
    }
    assert_eq!(
        engine.update_controller_chain(owner, sheet, None, [0.; 2], Default::default(), bands),
        Verdict::Accepted
    );
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_text(&mut engine, &scene, "result"), "absent");
    assert_eq!(engine.update_owner(owner, None), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_text(&mut engine, &scene, "result"), page);
    for bad in [
        ReservedRegion { id: 0, ..corner },
        ReservedRegion { id: 1, ..corner },
        ReservedRegion { kind: 2, ..corner },
        ReservedRegion {
            active: 2,
            ..corner
        },
        ReservedRegion {
            frame: [f32::NAN; 4],
            ..corner
        },
        ReservedRegion {
            frame: [0., 0., -1., 0.],
            ..corner
        },
        ReservedRegion {
            margins: [-1.; 4],
            ..corner
        },
    ] {
        let invalid = NativeReport {
            bands,
            reserved: Some(&[hinge, bad]),
        };
        assert_eq!(
            engine.resize_native(sample_at(466., 900.), 0., invalid),
            Verdict::AppRefused
        );
        assert_eq!(engine.viewport_sample().width, 951.);
        assert!(engine.take_revision().unwrap().is_none());
    }
}

#[test]
fn regions_require_an_optional_typed_list() {
    for (key, invalid) in [
        ("Region[]?", "Region[]"),
        ("active: bool", "active: number"),
        ("kind: string", "kind: bool"),
        ("frame: Rect?", "frame: Rect"),
    ] {
        let plan = compile(
            &SOURCE
                .replace(key, invalid)
                .replace("text textOf(box)", "text `test`")
                .lines()
                .filter(|line| !line.starts_with("fn "))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let refused = CoreEngine::new(&plan, 1, host(sample_at(951., 669.).viewport()))
            .err()
            .expect("refused");
        assert!(refused.contains("resources.geometry-fields"), "{refused}");
    }
}

fn duo_page(
    name: &str,
    sample: ViewportSample,
) -> (
    CoreEngine,
    Snapshot,
    ContentOwnerId,
    OwnerSample,
    NativeBand,
) {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/duo-lab/app.contract");
    let plan = contract::compile_path(&path).unwrap();
    let mut engine = grouped::uikit(&plan, host(sample.viewport()));
    engine.open(&format!("/safe-areas/{name}")).unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let owner = mounted(&mut engine, &scene, &format!("{name}-page"));
    let area = sample.safe_area;
    let page = OwnerSample {
        width: sample.width,
        height: sample.height,
        cover: 1,
        safe_area: area,
    };
    let band = NativeBand {
        available: 1,
        frame: [0., 0., sample.width, sample.height],
        insets: [area.top, area.right, area.bottom, area.left],
        ..Default::default()
    };
    (engine, scene, owner, page, band)
}

#[test]
fn duo_uses_the_routes_own_regions_through_fixed_size_folds() {
    let (book, laptop) = duo_poses();
    for (sample, across) in [(book, true), (laptop, false)] {
        let (mut engine, mut scene, owner, mut local, mut band) = duo_page("segments", sample);
        let mut document = sample;
        let mut hinge = ReservedRegion {
            id: 1,
            frame: if across {
                [455.5, 0., 40., 669.]
            } else {
                [0., 455.5, 669., 40.]
            },
            ..Default::default()
        };
        let camera = ReservedRegion {
            id: 2,
            kind: 1,
            active: 1,
            frame: [70., 0., 44., 90.],
            ..Default::default()
        };
        for (active, local_active, origin, span, expected) in [
            (false, false, 0., 951., [7., 7.]),
            (true, true, 0., 951., [455.5, 495.5]),
            // A stale controller report must fail the comparison with the document.
            (true, false, 0., 951., [7., 7.]),
            (true, true, 20., 931., [435.5, 475.5]),
            (true, true, 495.5, 455.5, [7., 7.]),
            (true, true, 0., 951., [455.5, 495.5]),
            (false, false, 0., 951., [7., 7.]),
        ] {
            document.fold = if active {
                sample.fold
            } else {
                ViewportFold::continuous()
            };
            assert!(matches!(
                engine.resize_with_sample(document),
                Verdict::Accepted | Verdict::Idle
            ));
            let axis = usize::from(!across);
            hinge.active = u8::from(local_active);
            hinge.frame[axis] = 455.5 - origin;
            band.frame[axis] = origin;
            band.frame[axis + 2] = span;
            if across {
                local.width = span;
            } else {
                local.height = span;
            }
            let report = NativeReport {
                bands: &[band],
                reserved: Some(&[camera, hinge]),
            };
            assert!(matches!(
                engine.update_controller_native(
                    owner,
                    local,
                    None,
                    [0.; 2],
                    Default::default(),
                    report
                ),
                Verdict::Accepted | Verdict::Idle
            ));
            sync_snapshot(&mut engine, &mut scene);
            for (edge, value) in ["first-end", "second-start"].into_iter().zip(expected) {
                assert_eq!(
                    node_frame(&mut engine, &scene, &format!("segments-{edge}-probe")).2,
                    value,
                    "{edge} {active} {origin}"
                );
                assert_eq!(
                    node_text(&mut engine, &scene, &format!("segments-{edge}-verdict")),
                    if active == local_active {
                        "holds"
                    } else {
                        "differs"
                    }
                );
            }
        }
    }
}

#[test]
fn duo_camera_keeps_activity_separate_from_clearance() {
    let (mut engine, mut scene, owner, page, band) = duo_page("camera", duo_poses().0);
    let bands = [band];
    let mut sensor = ReservedRegion {
        id: 3,
        kind: 1,
        frame: [-3., 21., 42., 45.],
        margins: [1., 2., 3., 4.],
        ..Default::default()
    };
    let mut resting = None;
    for active in [None, Some(0), Some(1), Some(0), None] {
        sensor.active = active.unwrap_or_default();
        let reserved = if active.is_some() {
            std::slice::from_ref(&sensor)
        } else {
            &[]
        };
        let report = NativeReport {
            bands: &bands,
            reserved: Some(reserved),
        };
        assert_eq!(
            engine.update_controller_native(owner, page, None, [0.; 2], Default::default(), report),
            Verdict::Accepted
        );
        sync_snapshot(&mut engine, &mut scene);
        let frame = node_frame(&mut engine, &scene, "camera-scroll");
        assert_eq!(frame, *resting.get_or_insert(frame));
        assert_eq!(
            node_text(&mut engine, &scene, "camera-occlusion-value"),
            if active.is_some() {
                "listed"
            } else {
                "not listed"
            }
        );
        if let Some(value) = active {
            assert_eq!(
                node_text(&mut engine, &scene, "camera-region-3"),
                if value == 1 {
                    "occlusion 3  active"
                } else {
                    "occlusion 3  inactive"
                }
            );
            assert_eq!(
                node_text(&mut engine, &scene, "camera-frame-3"),
                "42 × 45 at -3, 21"
            );
            assert_eq!(
                node_text(&mut engine, &scene, "camera-margins-3"),
                "Margins  1  2  3  4"
            );
        }
    }
}
