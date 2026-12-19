//! End-to-end Android HWUI symbol publication, Material/template path resolution,
//! tint forwarding, and W1 seam seed (`LLP 1224.000` D2).

#![cfg(all(exact_native, exact_typography, exact_canvas_images))]

#[cfg(exact_dynamic_colours)]
use exact_android::{FixedMeasure, Session};
use exact_core_engine::{CoreEngine, HostInputs};
use exact_core_plan::StyleColumn;
#[cfg(exact_dynamic_colours)]
use exact_engine_api::SafeAreaInsets;
use exact_engine_api::{Engine, Measurement, Metrics, StyledPlatform, Viewport};
#[cfg(exact_dynamic_colours)]
use exact_scene::Kind;
use exact_scene::{ImageSource, Snapshot};
use std::path::Path;

struct FixedStyled;
impl StyledPlatform for FixedStyled {
    fn measure(&self, _measurement: &Measurement<'_>) -> Metrics {
        Metrics {
            width: 40.0,
            height: 18.0,
            baseline: 14.0,
        }
    }
}

#[cfg(exact_dynamic_colours)]
struct DecodedImage {
    url: String,
    tint_argb: u32,
}

#[cfg(exact_dynamic_colours)]
fn decode_images_from_delta(buf: &[u8]) -> Vec<DecodedImage> {
    let mut off = 0usize;
    let read_u8 = |off: &mut usize| -> u8 {
        let v = buf[*off];
        *off += 1;
        v
    };
    let read_u16 = |off: &mut usize| -> u16 {
        let v = u16::from_le_bytes(buf[*off..*off + 2].try_into().unwrap());
        *off += 2;
        v
    };
    let read_u32 = |off: &mut usize| -> u32 {
        let v = u32::from_le_bytes(buf[*off..*off + 4].try_into().unwrap());
        *off += 4;
        v
    };
    let read_u64 = |off: &mut usize| -> u64 {
        let v = u64::from_le_bytes(buf[*off..*off + 8].try_into().unwrap());
        *off += 8;
        v
    };
    let read_f32 = |off: &mut usize| -> f32 {
        let v = f32::from_le_bytes(buf[*off..*off + 4].try_into().unwrap());
        *off += 4;
        v
    };
    let read_str = |off: &mut usize| -> String {
        let len = read_u32(off) as usize;
        let s = std::str::from_utf8(&buf[*off..*off + len])
            .unwrap()
            .to_string();
        *off += len;
        s
    };

    let _rev = read_u64(&mut off);
    let _gen = read_u32(&mut off);
    let _whole = read_u8(&mut off);
    let roots = read_u32(&mut off);
    off += roots as usize * 4;
    let removed = read_u32(&mut off);
    off += removed as usize * 4;
    let renewed = read_u32(&mut off);
    off += renewed as usize * 4;

    let count = read_u32(&mut off);
    let mut images = Vec::new();
    for _ in 0..count {
        let _id = read_u32(&mut off);
        let mask = read_u8(&mut off);
        let mut kind = 0u8;
        let mut tint_argb = 0u32;
        let mut image_url = String::new();
        if mask & 1 != 0 {
            let _ngen = read_u32(&mut off);
            kind = read_u8(&mut off);
            let _role = read_u8(&mut off);
            let _flags = read_u32(&mut off);
            let _parent = read_u32(&mut off);
            for _ in 0..4 {
                let _ = read_f32(&mut off);
            }
            let _inert = read_u8(&mut off);
        }
        if mask & 2 != 0 {
            let _bg = read_u32(&mut off);
            for _ in 0..4 {
                let _ = read_f32(&mut off);
            }
            for _ in 0..4 {
                let _ = read_u32(&mut off);
            }
            for _ in 0..4 {
                let _ = read_f32(&mut off);
            }
        }
        if mask & 4 != 0 {
            tint_argb = read_u32(&mut off);
            let _fs = read_f32(&mut off);
            let _fw = read_u16(&mut off);
            let _lh = read_f32(&mut off);
            let _align = read_u8(&mut off);
            let _tab = read_u8(&mut off);
            let _opacity = read_f32(&mut off);
            let _fit = read_u8(&mut off);
            let _family = read_u16(&mut off);
        }
        if mask & 8 != 0 {
            let _has = read_u8(&mut off);
            for _ in 0..4 {
                let _ = read_f32(&mut off);
            }
        }
        if mask & 16 != 0 {
            for _ in 0..4 {
                let _ = read_f32(&mut off);
            }
        }
        if mask & 32 != 0 {
            let n = read_u32(&mut off);
            off += n as usize * 4;
        }
        if mask & 64 != 0 {
            let _text = read_str(&mut off);
        }
        if mask & 128 != 0 {
            let _label = read_str(&mut off);
            let _test_id = read_str(&mut off);
            image_url = read_str(&mut off);
            let _placeholder = read_str(&mut off);
            let has_hints = read_u8(&mut off);
            if matches!(has_hints, 1..=3) {
                let _packed = read_u32(&mut off);
                let _color = read_u32(&mut off);
                if has_hints == 3 {
                    off += 16;
                }
            } else {
                assert_eq!(has_hints, 0, "unexpected field_hints tag {has_hints}");
            }
        }
        if kind == Kind::Image as u8 {
            images.push(DecodedImage {
                url: image_url,
                tint_argb,
            });
        }
    }
    images
}

#[cfg(exact_dynamic_colours)]
#[test]
fn plant_life_symbols_and_forma_icons_encode_to_tinted_android_vectors() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let plan = contract::compile_path(&root.join("apps/plant-life/app.contract"))
        .expect("compile apps/plant-life with app.forma icons");
    let bytes = plan.encode();

    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let mut session = Session::boot(&bytes, 1, viewport, SafeAreaInsets::default(), FixedMeasure)
        .expect("boot plant-life hybrid session");
    let delta = session.take_and_acknowledge_delta().expect("initial delta");
    let images = decode_images_from_delta(&delta);
    assert!(
        images.len() >= 8,
        "expected at least 8 plant-life HUD image nodes, got {}",
        images.len()
    );
    for (idx, img) in images.iter().enumerate() {
        assert!(
            img.url.starts_with(exact_android::symbols::VECTOR_PREFIX),
            "image #{idx} did not encode to exact-vec: payload (got {:?})",
            img.url
        );
        assert!(
            img.url.contains('M'),
            "image #{idx} encoded vector missing Move segment: {:?}",
            img.url
        );
        assert_ne!(
            img.tint_argb, 0,
            "image #{idx} lost its authored tint color"
        );
    }
    let tints: Vec<u32> = images.iter().map(|i| i.tint_argb).collect();
    assert!(
        tints.contains(&0xFFF5CB5C),
        "missing gold coin tint in {tints:#x?}"
    );
    assert!(
        tints.contains(&0xFF8EE09C),
        "missing leaf green tint in {tints:#x?}"
    );
    assert!(
        tints.contains(&0xFF7CC4FA),
        "missing water blue tint in {tints:#x?}"
    );
}

#[test]
fn seeded_apple_mode_collapses_forma_icon_while_portable_mode_preserves_it() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let plan = contract::compile_path(&root.join("apps/plant-life/app.contract"))
        .expect("compile apps/plant-life");
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };

    let mut apple_engine = CoreEngine::new(
        plan.clone(),
        1,
        HostInputs {
            viewport,
            platform: Box::new(FixedStyled),
            column: StyleColumn::Web,
        },
    )
    .expect("boot apple-default CoreEngine");
    let _ = apple_engine.open("/").expect("open apple-default");
    let apple_rev = apple_engine
        .take_revision()
        .expect("take apple-default revision")
        .expect("initial apple-default revision");
    let mut apple_snap = Snapshot::default();
    apple_snap.apply(&apple_rev).expect("apply apple revision");
    let apple_sources: Vec<String> = apple_rev
        .images
        .iter()
        .filter(|r| r.kind == 2)
        .filter_map(|r| {
            apple_snap
                .row::<ImageSource>(r.node)
                .map(|(_, s)| s.clone())
        })
        .collect();
    assert!(
        apple_sources.iter().any(|s| s == "dollarsign.circle.fill"),
        "Apple default publication must preserve SF Symbol name dollarsign.circle.fill, got {apple_sources:?}"
    );
    assert!(
        exact_android::symbols::encode_symbol("dollarsign.circle.fill").is_none(),
        "seeded collapsed SF name without portable_symbols must fail Android encoding"
    );

    let mut android_engine = CoreEngine::new(
        plan,
        2,
        HostInputs {
            viewport,
            platform: Box::new(FixedStyled),
            column: StyleColumn::Web,
        },
    )
    .expect("boot portable CoreEngine");
    android_engine.set_portable_symbols(true);
    let _ = android_engine.open("/").expect("open portable");
    let android_rev = android_engine
        .take_revision()
        .expect("take portable revision")
        .expect("initial portable revision");
    let mut android_snap = Snapshot::default();
    android_snap
        .apply(&android_rev)
        .expect("apply portable revision");
    let portable_sources: Vec<String> = android_rev
        .images
        .iter()
        .filter(|r| r.kind == 2)
        .filter_map(|r| {
            android_snap
                .row::<ImageSource>(r.node)
                .map(|(_, s)| s.clone())
        })
        .collect();
    let coin_token = portable_sources
        .iter()
        .find(|s| s.starts_with("icon|dollarsign.circle.fill|"))
        .expect("portable publication must preserve icon|dollarsign.circle.fill|... token");
    let encoded = exact_android::symbols::encode_symbol(coin_token)
        .expect("Android encoder must resolve portable icon token");
    assert!(encoded.starts_with("exact-vec:0,0,24,24,3:"));
}

#[test]
fn history_draws_from_a_literal_and_a_bound_source() {
    let plan = contract::compile(
        r#"component App:
  state icon = "symbol:history"
  view:
    column:
      image "symbol:history"
      image icon
"#,
    )
    .unwrap();
    for (portable, expected) in [(false, "clock.arrow.circlepath"), (true, "history")] {
        let host = HostInputs {
            viewport: Viewport {
                width: 390.,
                height: 844.,
                font: 16.,
            },
            platform: Box::new(FixedStyled),
            column: StyleColumn::Web,
        };
        let mut engine = CoreEngine::new(plan.clone(), 1, host).unwrap();
        engine.set_portable_symbols(portable);
        engine.open("/").unwrap();
        let revision = engine.take_revision().unwrap().unwrap();
        let mut scene = Snapshot::default();
        scene.apply(&revision).unwrap();
        assert_eq!(revision.images.len(), 2);
        for image in &revision.images {
            assert_eq!(image.kind, 2);
            let (_, name) = scene.row::<ImageSource>(image.node).unwrap();
            assert_eq!(name, expected);
            if portable {
                assert!(exact_android::symbols::encode_symbol(name).is_some());
            }
        }
    }
}

#[test]
fn material_actions_keep_their_solid_shapes_and_portable_names() {
    use exact_android::symbols::encode_symbol;
    for (role, alias, first) in [
        ("close", "sf/xmark", "M6.4,19;"),
        ("add", "sf/plus", "M11,13;"),
        ("minus", "sf/minus", "M5,13;"),
        ("search", "sf/magnifyingglass", "M19.6,21;"),
        ("share", "sf/square.and.arrow.up", "M17,22;"),
        ("forward-chevron", "sf/chevron.forward", "M12.6,12;"),
    ] {
        let encoded = encode_symbol(role).expect("Material role");
        assert_eq!(encode_symbol(alias).as_deref(), Some(encoded.as_str()));
        assert!(encoded.starts_with(&format!("exact-vec:0,0,24,24,3:{first}")));
        assert!(encoded.ends_with("Z;"));
        let web = exact_schema::symbol_path(role).expect("portable outline");
        assert!(!web.filled, "keep the web path independent");
        if role == "share" {
            assert_eq!(encoded.matches("Z;").count(), 4, "three open circles");
        }
        if role == "search" {
            assert!(encoded.contains("Z;M9.5,14;"));
            assert_eq!(encoded.matches("Z;").count(), 2, "the centre must be open");
        }
    }
    for name in ["play-fill", "play-arrow", "sf/play.fill"] {
        assert_eq!(
            encode_symbol(name).as_deref(),
            Some("exact-vec:0,0,24,24,3:M8,19;L8,5;L19,12;Z;")
        );
    }
    let web = exact_schema::symbol_path("play-fill").expect("portable play");
    assert!(web.filled && web.d != "M8 19V5L19 12Z");
    let custom = "icon|plus|0 0 2 2|M0 0L2 0L0 2Z|icons/custom.svg";
    assert!(encode_symbol(custom)
        .unwrap()
        .starts_with("exact-vec:0,0,2,2,1:M0,0;"));
}

#[test]
fn android_toolbar_and_drawer_symbols_use_material_geometry() {
    use exact_android::symbols::encode_symbol;
    use exact_schema::{symbol_path, symbol_path_in, SymbolSet};

    assert_eq!(
        encode_symbol("filter").as_deref(),
        Some(concat!(
            "exact-vec:0,0,24,24,3:M10,18;L10,16;L14,16;L14,18;L10,18;Z;",
            "M6,13;L6,11;L18,11;L18,13;L6,13;Z;",
            "M3,8;L3,6;L21,6;L21,8;L3,8;Z;"
        ))
    );
    let gear = encode_symbol("settings").unwrap();
    assert!(gear.starts_with("exact-vec:0,0,24,24,3:M9.25,22;L8.85,18.8;C"));
    assert!(gear.contains("Z;M11,20;L12.975,20;"));
    assert!(gear.contains("Z;M12.05,15.5;C"));

    let controls: [(&str, &[&str]); 2] = [
        ("filter", &["filter-list", "sf/line.3.horizontal.decrease"]),
        ("settings", &["gear", "cog", "sf/gearshape"]),
    ];
    for (role, aliases) in controls {
        let web = symbol_path(role).unwrap();
        assert_eq!(symbol_path_in(role, SymbolSet::Fluent), Some(web));
        assert_ne!(symbol_path_in(role, SymbolSet::Material), Some(web));
        let canonical = encode_symbol(role);
        for alias in aliases {
            assert_eq!(encode_symbol(alias), canonical, "{alias}");
        }
    }
    assert_eq!(
        encode_symbol("pause").as_deref(),
        Some("exact-vec:0,0,24,24,0:M9,5;L9,19;M15,5;L15,19;")
    );
}

#[test]
fn android_person_fill_and_camera_use_material_geometry() {
    use exact_android::symbols::encode_symbol;
    use exact_schema::{apple_symbol_name, symbol_path, symbol_path_in, SymbolSet};

    let person = encode_symbol("person-fill").unwrap();
    assert!(person.starts_with("exact-vec:0,0,24,24,3:M5.85,17.1;C"));
    assert!(person.contains(",8.5,9.5;C"));
    assert!(person.contains("Z;M12,22;C"));
    assert_eq!(person.matches("Z;").count(), 3);

    let camera = encode_symbol("camera").unwrap();
    assert!(camera.starts_with("exact-vec:0,0,24,24,3:M12,17.5;C"));
    assert!(camera.contains("Z;M12,15.5;C"));
    assert!(camera.contains("Z;M4,21;C"));
    assert!(camera.contains("Z;M4,19;L20,19;L20,7;"));
    assert_eq!(camera.matches("Z;").count(), 4);

    assert_eq!(encode_symbol("photo-camera"), Some(camera));
    assert_eq!(encode_symbol("person.crop.circle.fill"), Some(person));
    for (role, sf) in [
        ("person-fill", "person.crop.circle.fill"),
        ("camera", "camera"),
    ] {
        assert_eq!(apple_symbol_name(role), sf);
        assert_eq!(encode_symbol(&format!("sf/{sf}")), encode_symbol(role));
        let neutral = symbol_path(role).unwrap();
        assert_eq!(symbol_path_in(role, SymbolSet::Fluent), Some(neutral));
        assert_ne!(symbol_path_in(role, SymbolSet::Material), Some(neutral));
    }
}

#[test]
fn android_chooser_and_info_fill_use_material_geometry() {
    use exact_android::symbols::encode_symbol;
    use exact_schema::{apple_symbol_name, symbol_path, symbol_path_in, SymbolSet};

    let chooser = encode_symbol("chooser").unwrap();
    assert_eq!(
        chooser,
        concat!(
            "exact-vec:0,0,24,24,3:M12,21;L7.5,16.5;L8.95,15.05;L12,18.1;",
            "L15.05,15.05;L16.5,16.5;L12,21;Z;M8.95,9.05;L7.5,7.6;L12,3.1;",
            "L16.5,7.6;L15.05,9.05;L12,6;L8.95,9.05;Z;"
        )
    );
    assert_eq!(encode_symbol("unfold-more"), Some(chooser));

    let info = encode_symbol("info-fill").unwrap();
    assert!(info.starts_with("exact-vec:0,0,24,24,3:M11,17;L13,17;L13,11;L11,11;L11,17;Z;"));
    assert!(info.contains(",13,8;C"));
    assert!(info.contains("Z;M12,22;C"));
    assert_eq!(info.matches("Z;").count(), 3);

    for (role, sf) in [
        ("chooser", "chevron.up.chevron.down"),
        ("info-fill", "info.circle.fill"),
    ] {
        assert_eq!(apple_symbol_name(role), sf);
        assert_eq!(encode_symbol(&format!("sf/{sf}")), encode_symbol(role));
        let neutral = symbol_path(role).unwrap();
        assert_eq!(symbol_path_in(role, SymbolSet::Fluent), Some(neutral));
        assert_ne!(symbol_path_in(role, SymbolSet::Material), Some(neutral));
    }
}
