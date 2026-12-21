use super::*;

#[test]
fn seeded_module_link_publishes_signing_inputs_with_the_binary_and_ipa() {
    use exact_apple_stamp::stamp::{assemble, Tools};
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.scan","name":"Scan"},"packages":["local/barcode"],
            "grants":["signin.apple"],
            "host":{"ios":{"associatedDomains":["applinks:example.org"]}},
            "protocol_handlers":[{"protocol":"scan","url":"/open?source=%s"}]}),
    );
    let module = app.path().join("modules/barcode");
    fs::create_dir_all(module.join("ios")).unwrap();
    fs::write(module.join("ios/Barcode.swift"), "// provider").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  requires signin.apple\n  async read() -> string\n",
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"use read from "local/barcode"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Start" press=start
"#,
    )
    .unwrap();
    build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    let req = StampRequest {
        app_dir: app.path(),
        out_dir: out.path(),
        host_pack_dir: pack.path(),
        sdk: SdkTarget::Device,
        host_target: Target::MacArm64,
        host_env: HostEnvironment::default(),
        expected_commit: Some(COMMIT_A),
        allow_unpinned_host_pack: false,
        bundle_id_override: Some("org.example.override"),
        version_override: None,
        build_number_override: None,
        part_pin: None,
    };
    assert_eq!(stamp(&req, |_| {}).unwrap_err().code, "stamp.not-stampable");
    let run = || {
        assemble(
            &req,
            |_| {},
            Tools {
                link: Some(&|input| {
                    assert_eq!(input.plan.modules.len(), 1);
                    assert!(!input.bundle.join("Hello").exists());
                    fs::write(input.bundle.join(&input.plist.executable_name), b"linked").unwrap();
                    fs::write(input.bundle.join("ExactModules.json"), b"receipt").unwrap();
                    for name in ["Z", "A"] {
                        fs::create_dir_all(
                            input.bundle.join(format!("Frameworks/{name}.framework")),
                        )
                        .unwrap();
                    }
                    Ok(())
                }),
                prepare_signer: None,
                archive: Some(&|bundle, dest| {
                    assert_eq!(
                        fs::read(bundle.join("vectors.bin")).unwrap(),
                        0u32.to_le_bytes()
                    );
                    assert!(bundle.join("exact-cohort.json").exists());
                    fs::write(dest, fs::read(bundle.join("ExactModules.json")).unwrap()).unwrap();
                    Ok(())
                }),
            },
        )
    };
    let result = run().unwrap();
    assert_eq!(
        result.cohort.executable_sha256,
        format!("{:x}", Sha256::digest(b"linked"))
    );
    assert!(!result.classification.stampable);
    let group = "$(AppIdentifierPrefix)org.example.override";
    let xml = fs::read_to_string(result.entitlements_path).unwrap();
    assert!(
        xml.contains(
            "<key>com.apple.developer.applesignin</key><array><string>Default</string></array>"
        ),
        "{xml}"
    );
    assert!(
        xml.contains("keychain-access-groups") && xml.contains(group),
        "{xml}"
    );
    let product: serde_json::Value =
        serde_json::from_slice(&fs::read(result.product_path).unwrap()).unwrap();
    assert_eq!(product["signed"], false);
    assert_eq!(
        product["signing_inputs"],
        serde_json::json!({
            "entitlements": {
                "get-task-allow": true,
                "com.apple.developer.associated-domains": ["applinks:example.org"],
                "com.apple.developer.applesignin": ["Default"],
                "application-identifier": group,
                "com.apple.developer.team-identifier": "$(TeamIdentifier)",
                "keychain-access-groups": [group]
            },
            "nested_code": ["Frameworks/A.framework", "Frameworks/Z.framework"]
        })
    );
    fs::write(result.product.bundle.join("Frameworks/unlisted.dylib"), b"").unwrap();
    assert_eq!(
        exact_apple_stamp::stamp::nested_code(&result.product.bundle)
            .unwrap_err()
            .code,
        "stamp.unexpected-code"
    );
    let path = result.product.ipa.unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"receipt");
    fs::write(
        module.join("module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    let plain = run().unwrap();
    assert!(!plain.classification.entitlements.contains("applesignin"));
    fs::create_dir(app.path().join("worlds")).unwrap();
    assert!(run().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"receipt");
}

#[test]
fn seeded_account_origin_and_hello_request_only_their_own_groups() {
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    for (app, keychain) in [("hello", false), ("notes/release", true)] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps")
            .join(app);
        let classified = classify(&ClassifyRequest {
            app_dir: &root,
            sdk: SdkTarget::Device,
            overrides: Default::default(),
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            development_host: Some(DevelopmentHost {
                manifest: &manifest,
                part_pin: None,
            }),
        })
        .unwrap();
        let xml = classified.entitlements;
        assert!(xml.contains("<key>get-task-allow</key>"));
        assert_eq!(
            xml.contains("<key>keychain-access-groups</key>"),
            keychain,
            "{app}: {xml}"
        );
        assert_eq!(
            xml.contains("$(AppIdentifierPrefix)com.exact.notebookauth"),
            keychain,
            "{app}: {xml}"
        );
        assert_eq!(xml.matches("<key>").count(), 1 + usize::from(keychain));
    }
}

#[test]
fn seeded_associated_domains_require_a_simulator_link_even_without_keychain() {
    let app = TempDir::new().unwrap();
    let host = HostPackManifest::default_for(SdkTarget::Simulator);
    let request = ClassifyRequest {
        app_dir: app.path(),
        sdk: SdkTarget::Simulator,
        overrides: Default::default(),
        host_target: Target::MacArm64,
        host_env: HostEnvironment::default(),
        development_host: Some(DevelopmentHost {
            manifest: &host,
            part_pin: None,
        }),
    };
    let domain = "applinks:example.org";
    for (value, link) in [
        (serde_json::json!([domain]), true),
        (serde_json::json!([]), false),
        (serde_json::json!(false), false),
        (serde_json::json!(true), false),
    ] {
        write_hello_app(
            app.path(),
            serde_json::json!({"app":{"id":"org.example.test","name":"Test"},
                "host":{"ios":{"associatedDomains":value}}}),
        );
        let plan = classify(&request).unwrap();
        assert_eq!(plan.entitlements.contains(domain), link);
        assert_eq!(
            (plan.stampable, plan.module_link),
            (!link, link),
            "{plan:?}"
        );
        if link {
            assert!(plan
                .native_reasons
                .iter()
                .any(|r| r.detail.contains("associatedDomains")));
        }
    }
}

// The stamper needs just the Mach-O load commands. Section names in ordinary
// data are harmless, even when they spell both entitlement section names.
pub(super) fn executable(sections: &[&str], signed: bool) -> Vec<u8> {
    let count = sections.len() as u32;
    let segment = 72 + 80 * count;
    let size = segment + if signed { 16 } else { 0 };
    let header = [
        0xfeed_facf,
        0x0100_000c,
        0,
        2,
        1 + u32::from(signed),
        size,
        0,
        0,
    ];
    let mut bytes: Vec<_> = header.into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend(0x19u32.to_le_bytes());
    bytes.extend(segment.to_le_bytes());
    bytes.extend(b"__TEXT");
    bytes.resize(32 + 64, 0);
    bytes.extend(count.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    for name in sections {
        let mut section = [0; 80];
        section[..name.len()].copy_from_slice(name.as_bytes());
        section[16..22].copy_from_slice(b"__TEXT");
        bytes.extend(section);
    }
    if signed {
        bytes.extend(
            [0x1d, 16, 32 + size, 16]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
    }
    bytes.extend(b"__entitlements\0__ents_der\0");
    bytes
}

fn with_template(sdk: SdkTarget, check: impl FnOnce(&StampRequest<'_>, HostPackManifest)) {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello");
    let pack = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    let manifest = build_host_pack(pack.path(), sdk, COMMIT_A, "core");
    let req = StampRequest {
        app_dir: &app,
        out_dir: out.path(),
        host_pack_dir: pack.path(),
        sdk,
        host_target: Target::LinuxX64,
        host_env: HostEnvironment::default(),
        expected_commit: Some(COMMIT_A),
        allow_unpinned_host_pack: false,
        bundle_id_override: None,
        version_override: None,
        build_number_override: None,
        part_pin: None,
    };
    check(&req, manifest);
}

fn replace_host(req: &StampRequest<'_>, m: &mut HostPackManifest, bytes: &[u8]) {
    let host = &mut m.hosts[0];
    let dir = req.host_pack_dir.join(&host.bundle_dir);
    fs::write(dir.join(&host.executable_name), bytes).unwrap();
    host.executable_sha256 = format!("{:x}", Sha256::digest(bytes));
    host.host_bytes = bytes.len() as u64;
    fs::write(
        req.host_pack_dir.join(HOST_MANIFEST_REL_PATH),
        serde_json::to_vec(m).unwrap(),
    )
    .unwrap();
}

#[test]
fn seeded_device_template_cannot_carry_a_signature_without_a_resource_seal() {
    with_template(SdkTarget::Device, |req, mut m| {
        replace_host(req, &mut m, &executable(&["__text"], true));
        let err = stamp(req, |_| {}).unwrap_err();
        assert!(err.message.contains("unsigned"), "{err}");
        assert!(!req.out_dir.join("Hello.app").exists());
    });
}

#[test]
fn seeded_simulator_template_must_leave_both_entitlement_sections_to_the_app() {
    with_template(SdkTarget::Simulator, |req, mut m| {
        let plain = stamp(req, |_| {}).unwrap();
        let original = fs::read(&plain.executable_path).unwrap();
        for sections in [
            &["__text", "__entitlements", "__ents_der"][..],
            &["__entitlements"],
            &["__ents_der"],
        ] {
            replace_host(req, &mut m, &executable(sections, false));
            let err = stamp(req, |_| {}).unwrap_err();
            assert!(
                err.message.contains("without embedded entitlements"),
                "{err}"
            );
            assert_eq!(fs::read(&plain.executable_path).unwrap(), original);
        }

        let mut clean = m.hosts[0].clone();
        clean.id = "plain".into();
        clean.bundle_dir = "apple/plain/Hello.app".into();
        clean.executable_sha256 = plain.cohort.executable_sha256;
        clean.host_bytes = original.len() as u64;
        let dir = req.host_pack_dir.join(&clean.bundle_dir);
        fs::create_dir_all(&dir).unwrap();
        fs::copy(plain.executable_path, dir.join("Hello")).unwrap();
        m.hosts.push(clean);
        replace_host(req, &mut m, &executable(&["__ents_der"], false));
        let result = stamp(req, |_| {}).unwrap();
        assert_eq!(result.cohort.host_id, "plain");
        assert_eq!(result.classification.host.unwrap().host_id, "plain");
        assert_eq!(fs::read(result.executable_path).unwrap(), original);

        let preferred = universal(original.clone(), &original, false, false);
        replace_host(req, &mut m, &preferred);
        let result = stamp(req, |_| {}).unwrap();
        assert_eq!(result.cohort.host_id, "dev-sim");
        assert_eq!(fs::read(result.executable_path).unwrap(), preferred);
    });
}

#[test]
fn seeded_stamping_uses_the_executable_checked_before_compilation() {
    with_template(SdkTarget::Simulator, |req, m| {
        let host = &m.hosts[0];
        let path = req
            .host_pack_dir
            .join(&host.bundle_dir)
            .join(&host.executable_name);
        let result = stamp(req, |event| {
            if event.step == "verify-host" && event.phase == StepPhase::Done {
                fs::write(&path, executable(&["__entitlements"], false)).unwrap();
            }
        })
        .unwrap();
        let bytes = fs::read(result.executable_path).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(bytes)),
            host.executable_sha256
        );
    });
}

#[test]
fn seeded_malformed_load_commands_do_not_hide_a_device_signature() {
    with_template(SdkTarget::Device, |req, mut m| {
        let mut bytes = executable(&["__text"], true);
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
        replace_host(req, &mut m, &bytes);
        assert_eq!(
            stamp(req, |_| {}).unwrap_err().code,
            "stamp.invalid-template"
        );
        bytes[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        replace_host(req, &mut m, &bytes);
        assert_eq!(
            stamp(req, |_| {}).unwrap_err().code,
            "stamp.invalid-template"
        );
    });
}

fn universal(mut intel: Vec<u8>, arm: &[u8], wide: bool, little: bool) -> Vec<u8> {
    const INTEL: u32 = 0x0100_0007;
    intel[4..8].copy_from_slice(&INTEL.to_le_bytes());
    let word = if little {
        u32::to_le_bytes
    } else {
        u32::to_be_bytes
    };
    let field = if little {
        u64::to_le_bytes
    } else {
        u64::to_be_bytes
    };
    let mut bytes = word(if wide { 0xcafe_babf } else { 0xcafe_babe }).to_vec();
    bytes.extend(word(2));
    for (cpu, offset, size) in [(INTEL, 128, intel.len()), (0x0100_000c, 512, arm.len())] {
        bytes.extend(word(cpu));
        bytes.extend(word(0));
        if wide {
            bytes.extend(field(offset));
            bytes.extend(field(size as u64));
            bytes.extend(field(0));
        } else {
            bytes.extend(word(offset as u32));
            bytes.extend(word(size as u32));
            bytes.extend(word(0));
        }
    }
    bytes.resize(128, 0);
    bytes.extend(intel);
    bytes.resize(512, 0);
    bytes.extend(arm);
    bytes
}

#[test]
fn seeded_universal_host_requires_a_clean_executable_in_every_slice() {
    with_template(SdkTarget::Simulator, |req, mut m| {
        let arm = executable(&["__text"], false);
        for wide in [false, true] {
            for little in [false, true] {
                let bytes = universal(arm.clone(), &arm, wide, little);
                replace_host(req, &mut m, &bytes);
                let result = stamp(req, |_| {}).unwrap();
                assert_eq!(fs::read(result.executable_path).unwrap(), bytes);
            }
        }
        let mut intel = arm.clone();
        intel[4..8].copy_from_slice(&0x0100_0007u32.to_le_bytes());
        let mut no_arm = universal(intel.clone(), &arm, false, false);
        no_arm[4..8].copy_from_slice(&1u32.to_be_bytes());
        let mut truncated = universal(intel.clone(), &arm, true, false);
        truncated.pop();
        for invalid in [
            intel,
            no_arm,
            truncated,
            universal(executable(&[], true), &arm, false, false),
            universal(executable(&["__ents_der"], false), &arm, true, false),
            universal(
                arm.clone(),
                &executable(&["__entitlements"], false),
                false,
                true,
            ),
        ] {
            replace_host(req, &mut m, &invalid);
            assert_eq!(
                stamp(req, |_| {}).unwrap_err().code,
                "stamp.invalid-template"
            );
        }
    });
}

#[test]
fn seeded_template_refuses_unlisted_code_before_publication() {
    for (name, bytes) in [
        ("PlugIns/Widget.appex/Widget", executable(&[], true)),
        (
            "Frameworks/Kit.framework/Kit",
            executable(&["__ents_der"], false),
        ),
        ("Data/icon.png", executable(&["__entitlements"], false)),
        ("Data/Widget.ApPeX/Info.plist", b"metadata".to_vec()),
    ] {
        with_template(SdkTarget::Simulator, |req, m| {
            let path = req.host_pack_dir.join(&m.hosts[0].bundle_dir).join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            let err = stamp(req, |_| {}).unwrap_err();
            assert!(err.message.contains("Remove"), "{name}: {err}");
            assert!(!req.out_dir.join("Hello.app").exists());
        });
    }
}
