use super::*;

pub(super) fn run_all() {
    check_pixel_verifier_accepts_clean_and_refuses_leaks();
    check_png_decoder_and_content_crop();
    check_seed_patch_registered_and_applies();
    check_unavailable_env_error_classification();
}

fn check_unavailable_env_error_classification() {
    assert!(is_unavailable_env_error(
        &Failure::environment(
            "cannot start simctl list devicetypes runtimes -j: No such file or directory (os error 2); check Xcode"
        ),
        false,
    ));
    assert!(is_unavailable_env_error(
        &Failure::environment("cannot start xcrun --find simctl: No such file or directory"),
        false,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment(
            "cannot start simctl list devicetypes runtimes -j: Exec format error (os error 8); check Xcode"
        ),
        false,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment(
            "cannot start simctl list devicetypes runtimes -j: Bad CPU type in executable; check Xcode"
        ),
        false,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment(
            "cannot start simctl list devicetypes runtimes -j: Permission denied (os error 13); check Xcode"
        ),
        false,
    ));
    assert!(is_unavailable_env_error(
        &Failure::environment(
            "missing Xcode tool simctl: xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH"
        ),
        false,
    ));
    assert!(is_unavailable_env_error(
        &Failure::environment(
            "simulator requires com.apple.CoreSimulator.SimRuntime.iOS-26-5; install it"
        ),
        false,
    ));
    assert!(is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH",
        ""
    ));
    assert!(is_missing_xcrun_tool(
        "xcodebuild",
        "xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools)",
        ""
    ));
    assert!(is_missing_xcrun_tool(
        "xcodebuild",
        "xcode-select: error: no developer tools were found, requesting install.\nChoose an option in the dialog to download the command line developer tools.\nSee `man xcode-select` for more details.",
        ""
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\": incompatible architecture (have x86_64, need arm64)",
        ""
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\": unexpected suffix",
        ""
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH",
        " "
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\"\nInput/output error",
        ""
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "i/o error: unable to find utility \"simctl\"",
        ""
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "xcrun: error: unable to find utility \"simctl\", not a developer tool or in PATH",
        "/usr/bin/simctl"
    ));
    assert!(!is_missing_xcrun_tool(
        "simctl",
        "Agreeing to the Xcode/iOS license requires admin privileges, please run sudo xcodebuild -license",
        ""
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment(
            "missing Xcode tool simctl: Agreeing to the Xcode/iOS license requires admin privileges"
        ),
        false,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment("simctl bootstatus test -b exceeded its 240s deadline"),
        false,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment("test simulator bad-id must be a booted device"),
        true,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::environment("simulator requires iOS-26-5"),
        true,
    ));
    assert!(!is_unavailable_env_error(
        &Failure::Internal("simctl failed".into()),
        false,
    ));

    // Operational runtime diagnostics and malformed simulator inventories must fail hard (never exit 77),
    // while genuinely absent runtimes/device types classify as unavailable (exit 77).
    let pin = simulator::pin();
    let operational_io = json!({
        "runtimes": [{
            "identifier": pin.runtime,
            "isAvailable": false,
            "availabilityError": "Input/output error",
            "version": "26.5",
            "buildversion": "23F77",
            "supportedDeviceTypes": [{"identifier": pin.device_type}]
        }],
        "devicetypes": [{"identifier": pin.device_type}]
    });
    let io_err = pin.validate(&operational_io.to_string()).unwrap_err();
    assert!(!is_unavailable_env_error(&io_err, false), "{io_err:?}");
    assert!(
        io_err.to_string().contains("Input/output error"),
        "{io_err}"
    );

    let operational_arch = json!({
        "runtimes": [{
            "identifier": pin.runtime,
            "isAvailable": false,
            "availabilityError": "Bad CPU type in executable",
            "version": "26.5",
            "buildversion": "23F77",
            "supportedDeviceTypes": [{"identifier": pin.device_type}]
        }],
        "devicetypes": [{"identifier": pin.device_type}]
    });
    let arch_err = pin.validate(&operational_arch.to_string()).unwrap_err();
    assert!(!is_unavailable_env_error(&arch_err, false), "{arch_err:?}");
    assert!(
        arch_err.to_string().contains("Bad CPU type in executable"),
        "{arch_err}"
    );

    let missing_avail = json!({
        "runtimes": [{
            "identifier": pin.runtime,
            "version": "26.5",
            "buildversion": "23F77",
            "supportedDeviceTypes": [{"identifier": pin.device_type}]
        }],
        "devicetypes": [{"identifier": pin.device_type}]
    });
    assert!(!is_unavailable_env_error(
        &pin.validate(&missing_avail.to_string()).unwrap_err(),
        false
    ));

    let bad_supported = json!({
        "runtimes": [{
            "identifier": pin.runtime,
            "isAvailable": true,
            "version": "26.5",
            "buildversion": "23F77",
            "supportedDeviceTypes": "malformed"
        }],
        "devicetypes": [{"identifier": pin.device_type}]
    });
    assert!(!is_unavailable_env_error(
        &pin.validate(&bad_supported.to_string()).unwrap_err(),
        false
    ));

    let absent_runtime = json!({
        "runtimes": [],
        "devicetypes": [{"identifier": pin.device_type}]
    });
    assert!(is_unavailable_env_error(
        &pin.validate(&absent_runtime.to_string()).unwrap_err(),
        false
    ));

    let absent_device = json!({
        "runtimes": [{
            "identifier": pin.runtime,
            "isAvailable": true,
            "version": "26.5",
            "buildversion": "23F77",
            "supportedDeviceTypes": []
        }],
        "devicetypes": []
    });
    assert!(is_unavailable_env_error(
        &pin.validate(&absent_device.to_string()).unwrap_err(),
        false
    ));
}

fn check_pixel_verifier_accepts_clean_and_refuses_leaks() {
    // Exhaustively verify all 16,777,216 RGB triples match at most one predicate.
    for r in 0u8..=255 {
        for g in 0u8..=255 {
            for b in 0u8..=255 {
                let hits = usize::from(is_red_beacon(r, g, b))
                    + usize::from(is_blue_banner(r, g, b))
                    + usize::from(is_teal_banner(r, g, b))
                    + usize::from(is_green_marker(r, g, b))
                    + usize::from(is_purple_marker(r, g, b))
                    + usize::from(is_amber_marker(r, g, b));
                assert!(
                    hits <= 1,
                    "probe color predicates overlapped on RGB({r}, {g}, {b})"
                );
            }
        }
    }

    // Verify all 6 nominal probe colors match their own bucket and neutral UI colors match none.
    let samples: [([u8; 3], FrameCounts); 9] = [
        (
            [0xdc, 0x26, 0x26],
            FrameCounts {
                red_beacon: 1,
                ..Default::default()
            },
        ),
        (
            [0x1d, 0x4e, 0xd8],
            FrameCounts {
                blue_banner: 1,
                ..Default::default()
            },
        ),
        (
            [0x0d, 0x94, 0x88],
            FrameCounts {
                teal_banner: 1,
                ..Default::default()
            },
        ),
        (
            [0x16, 0xa3, 0x4a],
            FrameCounts {
                green_marker: 1,
                ..Default::default()
            },
        ),
        (
            [0x93, 0x33, 0xea],
            FrameCounts {
                purple_marker: 1,
                ..Default::default()
            },
        ),
        (
            [0xd9, 0x77, 0x06],
            FrameCounts {
                amber_marker: 1,
                ..Default::default()
            },
        ),
        ([0xf8, 0xfa, 0xfc], FrameCounts::default()),
        ([0x33, 0x41, 0x55], FrameCounts::default()),
        ([0x0f, 0x17, 0x2a], FrameCounts::default()),
    ];
    for (rgb, expected) in samples {
        assert_eq!(count_frame_pixels(&rgb, 1, 1, 3, None), expected, "{rgb:?}");
    }

    // Semi-transparent RGBA pixels (alpha < 255) must be ignored.
    let translucent = [0xdc, 0x26, 0x26, 200, 0xdc, 0x26, 0x26, 255];
    assert_eq!(
        count_frame_pixels(&translucent, 2, 1, 4, None),
        FrameCounts {
            red_beacon: 1,
            ..Default::default()
        }
    );

    let clean_home = FrameCounts {
        red_beacon: 25_000,
        green_marker: 4_000,
        ..Default::default()
    };
    let clean_detail = FrameCounts {
        blue_banner: 20_000,
        purple_marker: 4_000,
        ..Default::default()
    };
    let clean_other = FrameCounts {
        teal_banner: 20_000,
        amber_marker: 4_000,
        ..Default::default()
    };
    verify_route_pixels(ExpectedRoute::Home, clean_home, "clean home").unwrap();
    verify_route_pixels(ExpectedRoute::Detail, clean_detail, "clean detail").unwrap();
    verify_route_pixels(ExpectedRoute::Other, clean_other, "clean other").unwrap();

    // All 6 single-color inactive-route leak branches must be refused.
    for (route, counts, expected_fragment) in [
        (
            ExpectedRoute::Home,
            FrameCounts {
                blue_banner: 1,
                ..clean_home
            },
            "inactive route painted through active / route",
        ),
        (
            ExpectedRoute::Home,
            FrameCounts {
                teal_banner: 1,
                ..clean_home
            },
            "inactive route painted through active / route",
        ),
        (
            ExpectedRoute::Detail,
            FrameCounts {
                red_beacon: 1,
                ..clean_detail
            },
            "inactive route painted through active /detail route",
        ),
        (
            ExpectedRoute::Detail,
            FrameCounts {
                teal_banner: 1,
                ..clean_detail
            },
            "inactive route painted through active /detail route",
        ),
        (
            ExpectedRoute::Other,
            FrameCounts {
                red_beacon: 1,
                ..clean_other
            },
            "inactive route painted through active /other route",
        ),
        (
            ExpectedRoute::Other,
            FrameCounts {
                blue_banner: 1,
                ..clean_other
            },
            "inactive route painted through active /other route",
        ),
    ] {
        let err = verify_route_pixels(route, counts, "seeded").unwrap_err();
        assert!(err.contains(expected_fragment), "{route:?}: {err}");
    }

    // Wrong or missing active-route marker must fail even when route banners match.
    let stale_other_marker = FrameCounts {
        teal_banner: 20_000,
        green_marker: 4_000,
        ..Default::default()
    };
    assert!(
        verify_route_pixels(ExpectedRoute::Other, stale_other_marker, "stale")
            .unwrap_err()
            .contains("active-route compositor marker not settled")
    );

    let blank = FrameCounts::default();
    assert!(verify_route_pixels(ExpectedRoute::Home, blank, "blank").is_err());
    assert!(verify_route_pixels(ExpectedRoute::Detail, blank, "blank").is_err());
    assert!(verify_route_pixels(ExpectedRoute::Other, blank, "blank").is_err());

    // Two-frame walk verification must fail if either the first or confirmation frame leaks,
    // and must retain and report the failing screenshot path.
    let shot_dir = tempfile::tempdir().unwrap();
    let kept_shot = shot_dir.path().join("first.png");
    let kept_confirm = shot_dir.path().join("confirm.png");
    fs::write(&kept_shot, b"png").unwrap();
    fs::write(&kept_confirm, b"png").unwrap();
    let late_leak = [WalkFrame {
        url: "/detail".into(),
        first_counts: clean_detail,
        confirmed_counts: FrameCounts {
            red_beacon: 10,
            ..clean_detail
        },
        shot_path: kept_shot.clone(),
        confirm_path: kept_confirm.clone(),
        heading_shown: true,
        leaked_headings: Vec::new(),
    }];
    let late_err = verify_walk_frames(&late_leak, &[ExpectedRoute::Detail], "late").unwrap_err();
    assert!(
        late_err.contains(&kept_confirm.display().to_string()),
        "{late_err}"
    );
    assert!(
        kept_confirm.exists(),
        "failing confirmation screenshot must be retained"
    );

    let transient_leak = [WalkFrame {
        url: "/detail".into(),
        first_counts: FrameCounts {
            red_beacon: 10,
            ..clean_detail
        },
        confirmed_counts: clean_detail,
        shot_path: kept_shot.clone(),
        confirm_path: kept_confirm.clone(),
        heading_shown: true,
        leaked_headings: Vec::new(),
    }];
    let transient_err =
        verify_walk_frames(&transient_leak, &[ExpectedRoute::Detail], "transient").unwrap_err();
    assert!(
        transient_err.contains(&kept_shot.display().to_string()),
        "{transient_err}"
    );
    assert!(
        kept_shot.exists(),
        "failing initial screenshot must be retained"
    );

    let wrong_url = [WalkFrame {
        url: "/wrong".into(),
        first_counts: clean_detail,
        confirmed_counts: clean_detail,
        shot_path: PathBuf::new(),
        confirm_path: PathBuf::new(),
        heading_shown: true,
        leaked_headings: Vec::new(),
    }];
    assert!(verify_walk_frames(&wrong_url, &[ExpectedRoute::Detail], "url").is_err());

    let missing_heading = [WalkFrame {
        url: "/detail".into(),
        first_counts: clean_detail,
        confirmed_counts: clean_detail,
        shot_path: PathBuf::new(),
        confirm_path: PathBuf::new(),
        heading_shown: false,
        leaked_headings: Vec::new(),
    }];
    assert!(verify_walk_frames(&missing_heading, &[ExpectedRoute::Detail], "heading").is_err());

    let leaked_heading = [WalkFrame {
        url: "/detail".into(),
        first_counts: clean_detail,
        confirmed_counts: clean_detail,
        shot_path: PathBuf::new(),
        confirm_path: PathBuf::new(),
        heading_shown: true,
        leaked_headings: vec!["Home Active"],
    }];
    assert!(verify_walk_frames(&leaked_heading, &[ExpectedRoute::Detail], "leaked").is_err());
}

fn write_test_png(
    path: &Path,
    width: u32,
    height: u32,
    color_type: png::ColorType,
    bit_depth: png::BitDepth,
    data: &[u8],
) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(color_type);
    encoder.set_depth(bit_depth);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
}

fn check_png_decoder_and_content_crop() {
    let dir = tempfile::tempdir().unwrap();

    // 8-bit RGB PNG with 2x2 pixels: red, blue, teal, green.
    let rgb_path = dir.path().join("rgb.png");
    let rgb_data = [
        0xdc, 0x26, 0x26, 0x1d, 0x4e, 0xd8, 0x0d, 0x94, 0x88, 0x16, 0xa3, 0x4a,
    ];
    write_test_png(
        &rgb_path,
        2,
        2,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        &rgb_data,
    );
    assert_eq!(
        read_png_counts(&rgb_path, None).unwrap(),
        FrameCounts {
            red_beacon: 1,
            blue_banner: 1,
            teal_banner: 1,
            green_marker: 1,
            purple_marker: 0,
            amber_marker: 0,
        }
    );

    // Content crop excludes the top row (status-bar area) and keeps only the bottom row.
    let record = json!({"scale": 2.0, "contentArea": [0.0, 0.5, 1.0, 0.5]});
    let crop = ContentCrop::from_record(&record).unwrap();
    assert_eq!(
        read_png_counts(&rgb_path, Some(crop)).unwrap(),
        FrameCounts {
            red_beacon: 0,
            blue_banner: 0,
            teal_banner: 1,
            green_marker: 1,
            purple_marker: 0,
            amber_marker: 0,
        }
    );

    // 8-bit RGBA PNG: translucent purple ignored, opaque amber counted.
    let rgba_path = dir.path().join("rgba.png");
    let rgba_data = [0x93, 0x33, 0xea, 128, 0xd9, 0x77, 0x06, 255];
    write_test_png(
        &rgba_path,
        2,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &rgba_data,
    );
    assert_eq!(
        read_png_counts(&rgba_path, None).unwrap(),
        FrameCounts {
            amber_marker: 1,
            ..Default::default()
        }
    );

    // 16-bit RGB PNG decoded with full 16-bit precision before RGB reduction.
    let rgb16_path = dir.path().join("rgb16.png");
    let rgb16_data = [0x93, 0x93, 0x33, 0x33, 0xea, 0xea];
    write_test_png(
        &rgb16_path,
        1,
        1,
        png::ColorType::Rgb,
        png::BitDepth::Sixteen,
        &rgb16_data,
    );
    assert_eq!(
        read_png_counts(&rgb16_path, None).unwrap(),
        FrameCounts {
            purple_marker: 1,
            ..Default::default()
        }
    );

    // 16-bit RGBA PNG checks original 16-bit alpha before precision reduction:
    // alpha 65280 (0xFF00) and 65534 (0xFFFE) are non-opaque and ignored; only 65535 (0xFFFF) counts.
    let rgba16_path = dir.path().join("rgba16.png");
    let rgba16_data = [
        0xdc, 0xdc, 0x26, 0x26, 0x26, 0x26, 0xff, 0x00, // alpha 65280
        0xdc, 0xdc, 0x26, 0x26, 0x26, 0x26, 0xff, 0xfe, // alpha 65534
        0xdc, 0xdc, 0x26, 0x26, 0x26, 0x26, 0xff, 0xff, // alpha 65535
    ];
    write_test_png(
        &rgba16_path,
        3,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Sixteen,
        &rgba16_data,
    );
    assert_eq!(
        read_png_counts(&rgba16_path, None).unwrap(),
        FrameCounts {
            red_beacon: 1,
            ..Default::default()
        }
    );

    assert!(
        ContentCrop::from_record(&json!({"scale": 0.0, "contentArea": [0, 0, 10, 10]})).is_err()
    );
    assert!(
        ContentCrop::from_record(&json!({"scale": 2.0, "contentArea": [0, 0, 0, 10]})).is_err()
    );
}

fn check_seed_patch_registered_and_applies() {
    let reg = build::seed_patches::registry();
    assert!(
        reg.contains_seed(SEED_NAME),
        "{SEED_NAME} must be registered in apple/tests/seed_patches.json"
    );
    let source = fs::read_to_string(root().join("apple/swift/ApplierApply.swift"))
        .expect("read apple/swift/ApplierApply.swift");
    let patched = build::seed_patches::apply_to_source(
        "ApplierApply.swift",
        &source,
        build::seed_patches::SeedSelection::Only(SEED_NAME),
    )
    .expect("apply ios-inactive-route-paint-through patch to ApplierApply.swift");
    assert!(
        patched.contains(&format!("seeded(\"{SEED_NAME}\")")),
        "patched ApplierApply.swift must guard entryPlacement with {SEED_NAME}"
    );
    let all = build::seed_patches::apply_to_source(
        "ApplierApply.swift",
        &source,
        build::seed_patches::SeedSelection::All,
    )
    .expect("apply all seed patches to ApplierApply.swift");
    assert!(
        all.contains(&format!("seeded(\"{SEED_NAME}\")")),
        "SeedSelection::All must keep {SEED_NAME} in ApplierApply.swift"
    );
}

#[test]
fn pixel_verifier_accepts_clean_and_refuses_leaks() {
    check_pixel_verifier_accepts_clean_and_refuses_leaks();
}

#[test]
fn png_decoder_and_content_crop() {
    check_png_decoder_and_content_crop();
}

#[test]
fn seed_patch_registered_and_applies() {
    check_seed_patch_registered_and_applies();
}

#[test]
fn unavailable_env_error_classification() {
    check_unavailable_env_error_classification();
}
