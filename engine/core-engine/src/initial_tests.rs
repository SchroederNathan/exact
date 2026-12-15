use exact_schema::{ControlKind, NodeType, Paragraph, TextStyle};

/// What a product writes out instead of linking matches `exact_schema`'s initial values.
#[test]
fn the_written_initial_values_are_the_kernels() {
    let base = super::viewport::measure_style();
    assert_eq!(base, TextStyle::initial());
    assert_eq!(
        super::viewport::measure_paragraph(base),
        Paragraph::initial(base)
    );
    assert_eq!(
        Some(super::publication::UNNAMED_CONTROL),
        ControlKind::from_parts(NodeType::Control, None, None, false).map(Into::into)
    );
}

/// Each written value is compared: changed, it is not the initial value.
#[test]
fn a_changed_initial_value_is_refused() {
    let kernel = TextStyle::initial();
    let mut base = super::viewport::measure_style();
    base.font_stretch += 1.;
    assert_ne!(base, kernel);
    let mut plain = super::viewport::measure_paragraph(kernel);
    plain.line_clamp += 1;
    assert_ne!(plain, Paragraph::initial(kernel));
}

#[test]
fn engine_retire_step_releases_open_session_incrementally() {
    use exact_engine_api::{Deadlines, Engine, Metrics, StyledPlatform, Verdict, Viewport};
    struct Fixed;
    impl StyledPlatform for Fixed {
        fn measure(&self, _r: &exact_scene::text::Measurement<'_>) -> Metrics {
            Metrics {
                width: 40.,
                height: 16.,
                baseline: 12.,
            }
        }
    }
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    let plan = exact_plan::Plan::decode(&contract::compile_path(&path).unwrap().encode()).unwrap();
    let mut engine = super::CoreEngine::new(
        &plan,
        1,
        super::HostInputs {
            viewport: Viewport {
                width: 390.,
                height: 844.,
                font: 16.,
            },
            platform: Box::new(Fixed),
            column: exact_core_plan::StyleColumn::Web,
        },
    )
    .unwrap();
    assert_eq!(engine.live_clock(Box::new(|| 100.)), Verdict::Accepted);
    engine.open("/").unwrap();
    assert!(engine.session.is_some());
    let mut steps = 0usize;
    while !engine.retire_step() {
        steps += 1;
        assert!(steps < 10_000);
    }
    assert!(engine.session.is_none());
    assert!(engine.closed.is_none());
    assert!(engine.retire_step());
    assert_eq!(engine.live_clock(Box::new(|| 200.)), Verdict::Ended);
}

#[test]
fn a_list_populated_and_revealed_in_one_turn_publishes_the_requested_row() {
    use super::*;
    use crate::failure_tests::{Host, Op};

    let plan = contract::compile(
        r#"component App
  state count = 0
  action load
    count = 200
    scrollIntoView("feed", 199, block="end", inline="center", behavior="smooth")
  action restore
    scrollIntoView("feed", 199, offset=-7)
  view
    column
      button "Load" press=load testId="load"
      button "Restore" press=restore testId="restore"
      list id="feed" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180
        for i in range(count) key=i
          view height=36 testId=`item-${i}`
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    host.apply(&Op::Press("load"));
    assert!(host.apply(&Op::Take).starts_with("taken"));
    assert!(host.engine.take_host_commands().is_empty());
    let ack = host.last.take().unwrap();
    assert_eq!(host.engine.acknowledge(ack), Verdict::Accepted);
    let item = host.node("item-199");
    let row = host.scene.parent(item).unwrap();
    let commands = host.engine.take_acknowledged_host_commands(ack);
    if !cfg!(any(exact_host_appkit, target_os = "ios")) {
        assert!(commands.is_empty());
        return;
    }
    assert_eq!(
        commands,
        [HostCommand::Reveal(
            row,
            RevealPosition::Align {
                block: 2,
                inline: 1,
                smooth: true,
            }
        )]
    );

    host.apply(&Op::Press("restore"));
    assert!(host.engine.take_revision().unwrap().is_none());
    assert_eq!(
        host.engine.take_host_commands(),
        [HostCommand::Reveal(
            row,
            RevealPosition::Offset((-7f32).to_bits())
        )]
    );
}

#[cfg(exact_host_appkit)]
#[test]
fn computed_icon_names_match_literal_symbols_in_the_window_and_its_rows() {
    use super::failure_tests::test_host;
    use super::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::write(
        path.join("app.json"),
        r#"{"app":{"id":"dev.test.icons","name":"Icons"},"host":{"macos":{}}}"#,
    )
    .unwrap();
    std::fs::write(path.join("app.forma"), "forma t\n\ntheme\n  ink = #000000\n\nicons\n  icon.reply = icon(sf \"bubble.left\")\n  icon.saved = icon(sf \"star.fill\")\n").unwrap();
    let source = path.join("app.contract");
    std::fs::write(
        &source,
        r#"component App
  state name = "reply"
  action save
    name = "saved"
  view
    column
      button press=save testId="save"
        text "Save"
      image "symbol:icon.reply"
      image `symbol:icon.${name}`
      for i in range(2) key=i
        image `symbol:icon.${i == 0 ? name : "saved"}`
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&source).unwrap();
    assert_eq!(plan.icons.len(), 2);
    let mut host = CoreEngine::new(
        &plan,
        7,
        test_host(Viewport {
            width: 320.,
            height: 480.,
            font: 16.,
        }),
    )
    .unwrap();
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    assert_eq!(
        host.acknowledge(Acknowledgement::new(7, h.revision, h.generation)),
        Verdict::Accepted
    );
    let sources = |host: &CoreEngine| {
        let mut icons: Vec<_> = host
            .image_and_vector_rows()
            .unwrap()
            .0
            .into_iter()
            .map(|im| im.source)
            .collect();
        icons.sort();
        icons
    };
    assert_eq!(
        sources(&host),
        ["bubble.left", "bubble.left", "bubble.left", "star.fill"]
    );
    let Answered::Node(Some(node)) = host
        .sync(Question::Find {
            test_id: "save".into(),
        })
        .unwrap()
    else {
        panic!("missing Save")
    };
    assert_eq!(host.post(Event::Press { node }), Verdict::Queued);
    assert_eq!(host.run(), Verdict::Accepted);
    #[cfg(exact_canvas_images)]
    assert!(host.take_revision().unwrap().is_some());
    assert_eq!(
        sources(&host),
        ["bubble.left", "star.fill", "star.fill", "star.fill"]
    );
}

#[cfg(exact_native)]
fn selection_host(
    plan: exact_plan::Plan,
    links: Option<exact_core_plan::Links>,
) -> Option<crate::failure_tests::Host> {
    use super::*;
    use crate::failure_tests::{test_host, Host};
    use exact_core_plan::AdmissionHost;

    let mut inputs = test_host(DEFAULT_VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let engine = match links {
        Some(links) => CoreEngine::selected(plan, 7, inputs, links),
        None => CoreEngine::new(plan, 7, inputs),
    };
    if matches!(
        AdmissionHost::CURRENT,
        AdmissionHost::AppKit | AdmissionHost::AndroidCanvas
    ) {
        let error = engine.err().expect("selection groups require UIKit");
        assert!(error.contains("value.style.user_select"), "{error}");
        return None;
    }
    let mut host = Host {
        engine: engine.unwrap(),
        scene: Default::default(),
        last: None,
    };
    host.engine.open("/").unwrap();
    Some(host)
}

#[cfg(exact_native)]
#[test]
fn selection_exclusions_stop_at_the_nearest_boundary() {
    use crate::failure_tests::Op;
    use exact_scene::flag::{AUTHOREDINERT, DISABLED, PRESSABLE};
    use exact_scene::{Host, TextSelection, Tier};

    let plan = contract::compile(
        r#"component App:
  state tapped = false
  action mark:
    tapped = true
  view:
    column user-select="text" testId="article":
      column press=mark role="button" testId="tap":
        row user-select="none" testId="pressChild":
          text "Tap"
      column href="/read" testId="link":
        row user-select="none" testId="linkChild":
          text "Read"
      column href="" testId="empty":
        row user-select="none" testId="emptyChild":
          text "Empty link"
      column disabled=true testId="off":
        row user-select="none" testId="disabledChild":
          text "Unavailable"
      column inert=true testId="inert":
        row user-select="none" testId="inertChild":
          text "Inactive"
      column disabled=true user-select="none" testId="disabledBox":
        text "Unavailable"
      text "Inactive" inert=true user-select="none" testId="inertLabel"
      row:
        text "Byline" user-select="none" testId="byline"
      scroll height=40:
        text "Aside" user-select="none" testId="aside"
      button:
        text "Action" user-select="none"
      column user-select="none" testId="excluded":
        text "Caption" user-select="none" testId="caption"
        column user-select="text" testId="quote":
          text "Body"
          text "Credit" user-select="none" testId="credit"
"#,
    )
    .unwrap();
    let Some(mut host) = selection_host(plan, None) else {
        return;
    };
    host.apply(&Op::Present);
    for (name, flag, expected) in [
        ("tap", PRESSABLE, true),
        ("link", PRESSABLE, true),
        ("empty", PRESSABLE, false),
        ("off", DISABLED, true),
        ("inert", AUTHOREDINERT, true),
    ] {
        let id = host.node(name);
        assert_eq!(
            host.scene.item(id).unwrap().node.flags & flag != 0,
            expected,
            "{name}"
        );
    }
    let mut selection = |name: &str| {
        let id = host.node(name);
        host.scene.row::<TextSelection>(id).map(|(s, _)| s.enabled)
    };
    assert_eq!(
        [
            "pressChild",
            "linkChild",
            "disabledChild",
            "inertChild",
            "disabledBox",
            "inertLabel",
            "aside",
            "caption"
        ]
        .map(&mut selection),
        [None; 8]
    );
    assert_eq!(["article", "quote"].map(&mut selection), [Some(1); 2]);
    assert_eq!(
        ["emptyChild", "byline", "excluded", "credit"].map(selection),
        [Some(0); 4]
    );
    assert_eq!(host.scene.tables().sides.text_selections.len(), 6);
    for (name, expected) in [
        ("article", Tier::View),
        ("excluded", Tier::Nothing),
        ("quote", Tier::View),
        ("byline", Tier::View),
    ] {
        let id = host.node(name);
        assert_eq!(host.scene.tier(id, Host::Uikit), Some(expected), "{name}");
    }
}

#[cfg(exact_native)]
#[test]
fn selection_exclusions_survive_changes_to_interactive_ancestors() {
    use crate::failure_tests::Op;
    use exact_scene::flag::{AUTHOREDINERT, DISABLED, PRESSABLE};
    use exact_scene::TextSelection;

    let plan = contract::compile(
        r#"component App:
  state active = true
  action toggle:
    active = !active
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      column user-select="text":
        column href=(active ? "/read" : "") testId="link":
          row user-select="none":
            text "Caption"
        column disabled=active testId="off":
          text "Credit" user-select="none"
        column inert=active testId="inert":
          text "Aside" user-select="none"
        column disabled=active user-select="none" testId="disabledBox":
          text "Unavailable"
        text "Inactive" inert=active user-select="none" testId="inertLabel"
"#,
    )
    .unwrap();
    let Some(mut host) = selection_host(plan, None) else {
        return;
    };
    for turn in 0..3 {
        if turn > 0 {
            host.apply(&Op::Press("toggle"));
        }
        host.apply(&Op::Present);
        for (name, flag) in [
            ("link", PRESSABLE),
            ("off", DISABLED),
            ("inert", AUTHOREDINERT),
        ] {
            let id = host.node(name);
            let parent = host.scene.item(id).unwrap();
            assert_eq!(parent.node.flags & flag != 0, turn != 1, "{name}");
            let exclusion = host.scene.row::<TextSelection>(parent.children[0]);
            assert_eq!(exclusion.map(|(s, _)| s.enabled), Some(0), "{name}");
        }
        for name in ["disabledBox", "inertLabel"] {
            let id = host.node(name);
            assert_eq!(
                host.scene.row::<TextSelection>(id).map(|(s, _)| s.enabled),
                Some(0),
                "{name}"
            );
        }
    }
}

#[cfg(exact_native)]
#[test]
fn selection_exclusions_survive_competing_property_writers() {
    use crate::failure_tests::Op;
    use exact_core_plan::vocab::PropId;
    use exact_plan::{BindingKind, Plan};
    use exact_scene::flag::{AUTHOREDINERT, DISABLED, PRESSABLE};
    use exact_scene::TextSelection;

    let plan = contract::compile(
        r#"component App:
  state active = true
  action enable:
    active = false
  view:
    column:
      button "Enable" press=enable testId="enable"
      column user-select="text":
        column disabled=active inert=true testId="off":
          text "Caption" user-select="none"
        column inert=active disabled=true testId="inert":
          text "Credit" user-select="none"
        column href=(active ? "/read" : "") id="/read" testId="link":
          text "Aside" user-select="none"
"#,
    )
    .unwrap();
    // The wire format allows another binding to write the same property.
    let mut edited = plan.clone();
    for node in plan.nodes.iter() {
        let mut writers = node.bindings.iter().filter(|&id| {
            let b = plan.binding(id);
            b.kind == BindingKind::Prop
                && matches!(
                    PropId::from_wire(b.id),
                    Some(PropId::Disabled | PropId::Inert | PropId::Href | PropId::Id)
                )
        });
        if let (Some(first), Some(second)) = (writers.next(), writers.next()) {
            edited.bindings.to_mut()[second.0 as usize].id = plan.binding(first).id;
        }
    }
    let Some(mut host) = selection_host(Plan::decode(&edited.encode()).unwrap(), None) else {
        return;
    };
    host.apply(&Op::Present);
    let controls = [
        ("off", DISABLED),
        ("inert", AUTHOREDINERT),
        ("link", PRESSABLE),
    ];
    for (name, flag) in controls {
        let id = host.node(name);
        assert_ne!(host.scene.item(id).unwrap().node.flags & flag, 0, "{name}");
    }
    host.apply(&Op::Press("enable"));
    host.apply(&Op::Present);
    for (name, flag) in controls {
        let id = host.node(name);
        let parent = host.scene.item(id).unwrap();
        assert_eq!(parent.node.flags & flag, 0, "{name}");
        assert_eq!(
            host.scene
                .row::<TextSelection>(parent.children[0])
                .map(|(s, _)| s.enabled),
            Some(0),
            "{name}"
        );
    }
}

#[cfg(exact_native)]
#[test]
fn selection_cannot_depend_on_an_unlinked_property_column() {
    use crate::failure_tests::Op;
    use exact_core_plan::{StyleColumn, CONTROLS};
    use exact_scene::flag::{AUTHOREDINERT, DISABLED};
    use exact_scene::TextSelection;

    let plan = contract::compile(
        r#"component App:
  view:
    column user-select="text":
      column disabled=true testId="off":
        text "Caption" user-select="none"
      column inert=true testId="inert":
        text "Credit" user-select="none"
"#,
    )
    .unwrap();
    let mut links = exact_core_link::dynamic(StyleColumn::Ios);
    links.property_mask |= CONTROLS;
    links.columns = None;
    let Some(mut host) = selection_host(plan, Some(links)) else {
        return;
    };
    host.apply(&Op::Present);
    for (name, flag) in [("off", DISABLED), ("inert", AUTHOREDINERT)] {
        let id = host.node(name);
        let parent = host.scene.item(id).unwrap();
        assert_eq!(parent.node.flags & flag, 0, "{name}");
        assert_eq!(
            host.scene
                .row::<TextSelection>(parent.children[0])
                .map(|(s, _)| s.enabled),
            Some(0),
            "{name}"
        );
    }
}

#[cfg(exact_native)]
#[test]
fn selection_boundary_follows_the_excluded_box_through_remounts() {
    use crate::failure_tests::Op;
    use exact_scene::{Text, TextSelection};

    let plan = contract::compile_at_tier(
        r#"component App:
  state step = 0
  action toggle:
    step = step + 1
  view:
    column testId="page":
      button "Toggle" press=toggle testId="toggle"
      if step != 2:
        column user-select="text":
          text "Before"
          if step != 1:
            Caption()
          text "After"
      else:
        Caption()
      Caption()

component Caption:
  view:
    row user-select="none":
      text "Caption"
      text "Credit"
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    assert_eq!(plan.component_uses.len(), 3);
    let Some(mut host) = selection_host(plan, None) else {
        return;
    };
    for turn in 0..4 {
        if turn > 0 {
            host.apply(&Op::Press("toggle"));
        }
        host.apply(&Op::Present);
        let page = host.node("page");
        let scene = &host.scene;
        let row = &scene.item(page).unwrap().children;
        assert_eq!(row.len(), 3);
        let check_caption = |id, excluded| {
            let children = &scene.item(id).unwrap().children;
            assert_eq!(scene.row::<Text>(children[0]).unwrap().1, "Caption");
            assert_eq!(scene.row::<Text>(children[1]).unwrap().1, "Credit");
            assert_eq!(
                scene.row::<TextSelection>(id).map(|(s, _)| s.enabled),
                excluded
            );
        };
        check_caption(row[2], None);
        if turn == 2 {
            check_caption(row[1], None);
            assert!(scene.tables().sides.text_selections.is_empty());
        } else {
            let owner = row[1];
            assert_eq!(scene.row::<TextSelection>(owner).unwrap().0.enabled, 1);
            let members = &scene.item(owner).unwrap().children;
            let has_caption = turn != 1;
            assert_eq!(members.len(), 2 + usize::from(has_caption));
            if has_caption {
                check_caption(members[1], Some(0));
            }
            assert_eq!(
                scene.tables().sides.text_selections.len(),
                1 + usize::from(has_caption)
            );
        }
    }
}

#[cfg(exact_native)]
#[test]
fn host_controls_cannot_replace_the_selection_group_reader() {
    use exact_core_plan::{native_tables::NativeTables, AdmissionHost, CONTROLS};

    const NO_PRESENTATION: NativeTables = {
        let mut tables = NativeTables::select::<{ u8::MAX }>();
        tables.presentation = None;
        tables
    };

    let plan = contract::compile(
        r#"component App:
  view:
    column user-select="text":
      text "Caption"
"#,
    )
    .unwrap();
    for controls in [0, CONTROLS] {
        let mut links = exact_core_link::DYNAMIC;
        links.property_mask |= controls;
        let missing = |links: exact_core_plan::Links| {
            links
                .admit_on(AdmissionHost::UIKit, &plan, |_, _| {})
                .unwrap()
                .missing
        };
        assert!(missing(links).is_empty());
        for native in [None, Some(&NO_PRESENTATION)] {
            links.native = native;
            assert_eq!(
                missing(links).get("prop.native-tables-unlinked"),
                Some(&1),
                "{controls}"
            );
        }
    }
}
