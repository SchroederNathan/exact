use super::*;
use exact_scene::{state, Authored};

#[cfg(not(exact_choice_keys))]
#[test]
fn unselected_choices_publish_no_keyboard_hints() {
    let plan = contract::compile(
        r#"component App:
  view:
    column role="listbox" direction="rtl" aria-orientation="horizontal":
      text "Tea" role="option"
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let row = scene.row::<Authored>(scene.reading_order()[0]).unwrap().0;
    assert_eq!((row.value, row.state & state::HORIZONTALGROUP), (0, 0));
}

#[cfg(exact_choice_keys)]
#[test]
fn list_and_tree_keys_match_the_browser() {
    use exact_scene::{
        choices::{choice_key, Choice},
        Role,
    };
    let cases: serde_json::Value = serde_json::from_str(include_str!("choice-keys.json")).unwrap();
    for (name, initial, attrs, items) in [
        ("listbox", "Bold", "", ["Bold", "Italic", "Code", "Color"]),
        (
            "horizontalRTL",
            "Underline",
            r#"direction="rtl" aria-orientation="horizontal""#,
            ["Bold", "Italic", "Color", "Underline"],
        ),
        (
            "scroll",
            "Underline",
            r#"direction="rtl" aria-orientation="horizontal" height=120"#,
            ["Bold", "Italic", "Color", "Underline"],
        ),
        ("tree", "Folder", "", ["", "", "", ""]),
        ("treeAdjacent", "Folder", "", ["", "", "", ""]),
        ("treeRTL", "Folder", r#"direction="rtl""#, ["", "", "", ""]),
    ] {
        let tag = if name == "scroll" { "scroll" } else { "column" };
        let tree = name.starts_with("tree");
        let group = if tree { "tree" } else { "listbox" };
        let member = if tree { Role::Treeitem } else { Role::Option };
        let body = if name == "treeAdjacent" {
            r#"button "Folder" role="treeitem" press=toggle
      column role="group":
        button "Notes" role="treeitem" press=toggle"#
                .to_string()
        } else if tree {
            r#"button "Folder" role="treeitem" aria-expanded=opened press=toggle
      if opened:
        text "Divider"
        column role="group":
          button "Notes" role="treeitem" press=toggle
      button "Readme" role="treeitem" press=toggle"#
                .to_string()
        } else {
            format!(
                r#"for name in {items:?} key=name:
        text name role="option" aria-disabled=(name == "Italic") press=toggle"#
            )
        };
        let plan = contract::compile(&format!(
            r#"component App:
  state opened = {}
  action toggle:
    opened = !opened
  view:
    {tag} role="{group}" {attrs}:
      {body}
"#,
            name == "treeRTL"
        ))
        .unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let mut focus = initial.to_owned();
        let mut prefix = String::new();
        let steps = if name == "scroll" {
            "horizontalRTL"
        } else {
            name
        };
        for step in cases[steps].as_array().unwrap() {
            let order = scene.reading_order();
            let root = order[0];
            let stops = order
                .into_iter()
                .filter(|&id| {
                    scene.role(id) == Some(member)
                        && scene.row::<Authored>(id).unwrap().0.state & state::ARIADISABLED == 0
                })
                .collect::<Vec<_>>();
            let at = *stops
                .iter()
                .find(|&&id| scene.name(id).as_ref() == Some(&focus))
                .unwrap();
            let key = step[0].as_str().unwrap();
            let letter = key.len() == 1;
            if letter {
                prefix.push_str(key);
            } else {
                prefix.clear();
            }
            let result = choice_key(
                &scene,
                root,
                &stops,
                at,
                if letter { &prefix } else { key },
                letter,
            );
            assert_eq!(result == Choice::Press, step[2], "{name} {step}");
            match result {
                Choice::Focus(id) => focus = scene.name(id).unwrap(),
                Choice::Press if tree => {
                    assert_eq!(engine.post(Event::Press { node: at }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::Accepted);
                    present(&mut engine, &mut scene);
                }
                _ => {}
            }
            assert_eq!(focus, step[1], "{name} {step}");
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
fn move_window(
    engine: &mut exact_core_engine::CoreEngine,
    scene: &mut Snapshot,
    focused: u32,
    key: &str,
) -> u32 {
    use exact_core_engine::HostCommand;
    use exact_scene::{NativeEvent, Target};
    let target = Target::new(
        scene.header.revision,
        focused,
        scene.item(focused).unwrap().node.generation,
    );
    assert_eq!(
        engine.post(Event::Native {
            target,
            kind: NativeEvent::ControlChange,
            request: 0,
            value: format!("choice {key}"),
        }),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Accepted);
    let commands = if let Some(revision) = engine.take_revision().unwrap() {
        scene.apply(&revision).unwrap();
        let shown = receipt(scene.header);
        assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
        engine.take_acknowledged_host_commands(shown)
    } else {
        // A page key can land on a row that is already in view.
        engine.take_host_commands()
    };
    let [HostCommand::Reveal(id, _), HostCommand::ChoiceFocus(next)] = commands.as_slice() else {
        panic!("{key}: {commands:?}")
    };
    assert_eq!(id, next);
    *next
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn virtual_choices_use_logical_order() {
    use exact_scene::Role;
    for (role, member) in [("listbox", "option"), ("tree", "treeitem")] {
        let plan = contract::compile(&format!(r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="{role}" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i == 400 || i == 401 ? "Zoom" : i.toString()) height=40 role="{member}" disabled=(i == 499 || i == 400) press=pick(i)
"#)).unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let members = |scene: &Snapshot| {
            scene
                .reading_order()
                .into_iter()
                .filter(|&n| matches!(scene.role(n), Some(Role::Option | Role::Treeitem)))
                .collect::<Vec<_>>()
        };
        let mut focused = members(&scene)[0];
        for (key, expected) in [
            ("PageDown", "2"),
            ("PageUp", "0"),
            ("End", "498"),
            ("Home", "0"),
            ("type z", "Zoom"),
            ("End", "498"),
            ("type Z", "Zoom"),
        ] {
            focused = move_window(&mut engine, &mut scene, focused, key);
            assert_eq!(
                scene.name(focused).as_deref(),
                Some(expected),
                "{role} {key}"
            );
            assert!(members(&scene).len() < 100);
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn prefix_search_is_bounded_and_reads_only_the_row_name() {
    let plan = contract::compile(
        r#"component App:
  state picked = 0
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(5000) key=i:
        row role="option" height=40 aria-label=(i == 4097 ? "Far" : i == 4096 ? "Near" : "") press=pick(i):
          text "Title"
          text i.toString()
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let focused = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    let mut find = |text| engine.seek_choice(focused, text, true, exact_scene::choices::starts);
    // The title would need both text children. Far needs one more row than the limit.
    assert_eq!(find("t"), None);
    assert_eq!(find("f"), None);
    let next = find("n").unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(scene.name(next).as_deref(), Some("Near"));
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn window_keys_observe_the_destination_bindings() {
    let plan = contract::compile(r#"component App:
  view:
    list virtualized=true role="listbox" height=120 estimated-item-height=40:
      for i in range(500) key=i:
        button (i > 495 ? "Zebra" : i.toString()) height=40 role=(i == 499 ? "separator" : "option") inert=(i == 498) aria-disabled=(i == 497) disabled=(i == 496)
"#).unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let first = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    assert_eq!(
        engine.seek_choice(first, "z", true, exact_scene::choices::starts),
        None
    );
    let next = engine
        .seek_choice(first, "End", false, exact_scene::choices::starts)
        .unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(scene.name(next).as_deref(), Some("495"));
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn virtual_pages_stop_at_the_ends() {
    for count in [0, 1, 3] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    list virtualized=true role="listbox" height=20 estimated-item-height=40:
      for i in range({count}) key=i:
        button (i == 0 ? "Zebra" : i.toString()) height=40 role="option" disabled=(i > 0)
"#
        ))
        .unwrap();
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        let first = scene
            .reading_order()
            .into_iter()
            .find(|&n| scene.role(n) == Some(exact_scene::Role::Option));
        assert_eq!(first.is_some(), count != 0);
        for key in ["PageDown", "PageUp", "ze"] {
            assert_eq!(
                engine.seek_choice(
                    first.unwrap_or(0),
                    key,
                    key == "ze",
                    exact_scene::choices::starts
                ),
                None
            );
        }
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn listener_after_list_seek() {
    let plan = contract::compile(
        r#"component App:
  state log = ""
  action hear(k: string, event: KeyboardEvent):
    log = k + event.target
  view:
    column:
      column keydown=hear:
        text log
        list virtualized=true role="listbox" height=120 estimated-item-height=40:
          for i in range(500) key=i:
            button i.toString() height=40 role="option" id=`item-${i}`
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let first = scene
        .reading_order()
        .into_iter()
        .find(|&n| scene.role(n) == Some(exact_scene::Role::Option))
        .unwrap();
    let next = engine
        .seek_choice(first, "End", false, exact_scene::choices::starts)
        .unwrap();
    let generation = engine.node_generation(next).unwrap();
    present(&mut engine, &mut scene);
    assert_eq!(engine.node_generation(next), Some(generation));
    for target in [first, next] {
        let heard =
            engine.dispatch_display_key(Some(target), None, "End", Some(([false; 4], false)), 0);
        assert_eq!(scene.item(target).is_some(), target == next);
        assert_eq!(heard, Ok(target == next));
    }
    present(&mut engine, &mut scene);
    text_row(&scene, "Enditem-499");
}

#[cfg(all(exact_native, exact_choice_keys, not(exact_android_canvas)))]
#[test]
fn window_keys_match_the_browser() {
    use exact_scene::{
        choices::{choice_key, Choice},
        Role,
    };
    let plan = contract::compile(include_str!("window-keys.contract")).unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let mut at = 0;
    for line in include_str!("window-keys.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let (key, expected) = (fields[0], fields[1]);
        if key == "Focus" {
            at = scene
                .reading_order()
                .into_iter()
                .find(|&id| {
                    matches!(
                        scene.role(id),
                        Some(Role::Treeitem | Role::Option | Role::Tab | Role::Menuitem)
                    ) && scene.name(id).as_deref() == Some(expected)
                })
                .unwrap();
            continue;
        }
        let owner = core::iter::successors(scene.parent(at), |&id| scene.parent(id))
            .find(|&id| {
                matches!(
                    scene.role(id),
                    Some(Role::Listbox | Role::Tree | Role::Menu | Role::Tablist)
                )
            })
            .unwrap();
        let choose = |key| choice_key(&scene, owner, &[at], at, key, false);
        if fields.len() == 3 {
            assert_eq!(choose(key), Choice::Press);
            assert_eq!(engine.post(Event::Press { node: at }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            present(&mut engine, &mut scene);
            text_row(&scene, fields[2]);
        } else if engine.group_rows(owner).is_none() {
            // The host then reads only the mounted items.
            let window = scene.row::<exact_scene::Authored>(owner).unwrap().0.value & 2;
            assert_eq!(window, 0, "{line}");
            let inside = |&id: &u32| match scene.role(id) {
                Some(Role::Treeitem) => scene.parent(id) == Some(owner),
                Some(Role::Option) => {
                    core::iter::successors(Some(id), |&id| scene.parent(id)).any(|id| id == owner)
                }
                _ => false,
            };
            let stops: Vec<_> = scene.reading_order().into_iter().filter(inside).collect();
            let Choice::Focus(next) = choice_key(&scene, owner, &stops, at, key, false) else {
                panic!("{line}");
            };
            at = next;
        } else if key == "q" {
            at = move_window(&mut engine, &mut scene, at, "type q");
        } else if key == "ze" {
            at = move_window(&mut engine, &mut scene, at, "type z");
            assert_eq!(scene.name(at).as_deref(), Some("Zoom"));
            at = move_window(&mut engine, &mut scene, at, "type ze");
        } else {
            assert_eq!(choose(key), Choice::Focus(at), "{line}");
            if matches!(scene.role(owner), Some(Role::Tablist | Role::Menu)) {
                assert_eq!(choose("ArrowRight"), Choice::Ignore);
            }
            let movement = match key {
                "ArrowDown" => "Next",
                "ArrowUp" => "Previous",
                "ArrowRight" => "Child",
                _ => key,
            };
            at = move_window(&mut engine, &mut scene, at, movement);
        }
        assert_eq!(scene.name(at).as_deref(), Some(expected), "{line}");
        assert!(scene.reading_order().len() < 500);
    }
}

#[cfg(all(exact_native, exact_choice_keys))]
#[test]
fn a_horizontal_tab_list_follows_the_writing_direction() {
    use exact_scene::{
        choices::{choice_key, Choice},
        Role,
    };
    let plan = contract::compile(
        r#"component App:
  view:
    column width="100%":
      list role="tablist" direction="rtl" virtualized=true height=96 estimated-item-height=32:
        for n in range(500) key=n:
          button `Tab${n}` role="tab" height=32
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let order = scene.reading_order();
    let group = *order
        .iter()
        .find(|&&id| scene.role(id) == Some(Role::Tablist))
        .unwrap();
    let tabs: Vec<_> = order
        .into_iter()
        .filter(|&id| scene.role(id) == Some(Role::Tab))
        .collect();
    let choose = |key| choice_key(&scene, group, &tabs, tabs[0], key, false);
    assert_eq!(choose("ArrowDown"), Choice::Ignore);
    assert_eq!(choose("ArrowLeft"), Choice::Focus(tabs[1]));
    assert_eq!(choose("ArrowRight"), Choice::Focus(tabs[0]));
    let mut at = tabs[0];
    for (key, expected) in [("Previous", "Tab499"), ("Home", "Tab0"), ("End", "Tab499")] {
        at = move_window(&mut engine, &mut scene, at, key);
        assert_eq!(scene.name(at).as_deref(), Some(expected), "{key}");
    }
}

#[cfg(all(exact_choice_keys, not(exact_android_canvas)))]
#[test]
fn only_keyboard_groups_publish_choice_references() {
    use exact_scene::ComboReference;
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      column role="listbox" id="towns":
        button "Town" role="option"
      row role="tablist" id="pages":
        button "Page" role="tab"
      list virtualized=true role="tablist" id="sections" height=96 estimated-item-height=32:
        for n in range(100) key=n:
          button n.toString() role="tab" height=32
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let mut ids: Vec<_> = scene
        .rows::<ComboReference>()
        .values()
        .map(|(_, names)| names.split('\0').next().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["sections", "towns"]);
}

#[cfg(all(exact_native, exact_choice_keys, not(exact_android_canvas)))]
fn named(scene: &Snapshot, name: &str) -> Option<u32> {
    let mut order = scene.reading_order().into_iter();
    order.find(|&id| {
        matches!(
            scene.role(id),
            Some(exact_scene::Role::Option | exact_scene::Role::Treeitem)
        ) && scene.name(id).as_deref() == Some(name)
    })
}

#[cfg(all(exact_native, exact_choice_keys, not(exact_android_canvas)))]
#[test]
fn an_opening_arrow_skips_the_children_of_an_unavailable_child() {
    let plan = contract::compile(
        r#"component App:
  view:
    column role="tree":
      button "Folder" role="treeitem" aria-expanded=true height=32
      list virtualized=true role="group" height=96 estimated-item-height=32:
        for n in range(300) key=n:
          column:
            button `Part${n}` role="treeitem" aria-expanded=true disabled=(n < 200) height=32
            text "Pages"
            column role="group":
              button `Page${n}` role="treeitem" height=32
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let folder = named(&scene, "Folder").unwrap();
    let down = move_window(&mut engine, &mut scene, folder, "Next");
    assert_eq!(scene.name(down).as_deref(), Some("Page0"));
    let child = move_window(&mut engine, &mut scene, folder, "Child");
    assert_eq!(scene.name(child).as_deref(), Some("Part200"));
}

#[cfg(exact_choice_keys)]
#[test]
fn only_lists_in_keyboard_groups_publish_direction_and_window() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      column role="listbox":
        button "Town" role="option"
      list virtualized=true direction="rtl" height=96 estimated-item-height=32:
        for n in range(100) key=n:
          button n.toString() height=32
      column role="tree":
        list virtualized=true role="group" direction="rtl" height=96 estimated-item-height=32:
          for n in range(100) key=n:
            button n.toString() role="treeitem" height=32
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let lists: Vec<_> = scene
        .reading_order()
        .into_iter()
        .filter(|&id| {
            scene.item(id).unwrap().node.kind == exact_scene::Kind::Scroll as u32
                && scene.item(id).unwrap().children.len() > 1
        })
        .map(|id| {
            scene
                .row::<exact_scene::Authored>(id)
                .map_or(0, |(a, _)| a.value)
        })
        .collect();
    assert_eq!(lists, [0, if cfg!(exact_android_canvas) { 0 } else { 3 }]);
}

#[cfg(all(exact_native, exact_choice_keys, not(exact_android_canvas)))]
#[test]
fn an_item_of_a_toolbar_in_a_menu_does_not_move_in_the_menu() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      list virtualized=true role="menu" height=96 estimated-item-height=32:
        for n in range(500) key=n:
          column:
            row role="toolbar":
              button `Tool ${n}` role="menuitem" height=32
            button `Row ${n}` role="menuitem" height=32
"#,
    )
    .unwrap();
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    present(&mut engine, &mut scene);
    let order = scene.reading_order();
    let named = |name: &str| {
        let named = |&&id: &&u32| {
            scene.role(id) == Some(exact_scene::Role::Menuitem)
                && scene.name(id).as_deref() == Some(name)
        };
        *order.iter().find(named).unwrap()
    };
    let mut last = |at| engine.seek_choice(at, "End", false, exact_scene::choices::starts);
    assert_eq!(last(named("Tool 0")), None);
    assert!(last(named("Row 0")).is_some());
}
