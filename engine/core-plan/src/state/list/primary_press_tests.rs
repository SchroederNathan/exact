use super::*;

#[test]
fn list_primary_press_opens_the_selection_once() {
    let source = r#"component App:
  state selected: string[] = []
  state opened = ""
  action open(e: ListActionEvent):
    opened = `${opened} [${e.keys.join(",")}]`
  view:
    list virtualized=true bind=selected press=open height=100 estimated-item-height=20 testId="docs":
      for doc in range(100).map(i => `doc-${i}`) key=doc:
        button doc testId=doc height=20
"#;
    for invalid in [
        source.replace("bind=selected ", ""),
        source
            .replace("string[]", "number[]")
            .replace("key=doc", "key=0"),
    ] {
        let error = contract::compile(&invalid)
            .err()
            .expect("invalid list press");
        assert_eq!(error.id, "lower-handler-type", "{error}");
        assert!(error.message.contains("ListActionEvent"));
    }
    let mut s = selection_session(source);
    let list = s.target("docs").unwrap();
    s.move_selection(list, 0, None).unwrap().0.unwrap();
    let selected = crate::vocab::PropId::AccessibilitySelected as u16;
    assert_eq!(
        s.reader().get(list).unwrap().properties.flag(selected),
        Some(true)
    );
    select_row(&mut s, "doc-1", 8);
    settle(&mut s, list, 1600.);
    assert!(s.target("doc-0").is_none());
    select_row(&mut s, "doc-80", 8);
    select_row(&mut s, "doc-80", 0);
    assert_eq!(s.slot(SlotsId(1)), Some(&Value::str("")));
    s.dispatch_press_at(s.target("doc-80").unwrap(), None, &|_| {
        mouse_record(0, 0., 0., 2., [0.; 2])
    })
    .unwrap();
    assert_eq!(
        s.slot(SlotsId(1)),
        Some(&Value::str(" [doc-0,doc-1,doc-80]"))
    );
    s.move_selection(list, keys::OPEN, None).unwrap().0.unwrap();
    let opened = " [doc-0,doc-1,doc-80]".repeat(2);
    assert_eq!(s.slot(SlotsId(1)), Some(&Value::str(&opened)));
}

#[test]
fn touch_primary_press_reserves_modifiers_and_selection_mode() {
    let source = LIST_MENU
        .replace("bind=selected", "bind=selected press=archive")
        .replace("string[] = []", "string[]? = none")
        .replace("selected = [\"D\", \"gone\", \"B\"]", "selected = some([])");
    for flags in [0, 1, 8] {
        let mut s = selection_session(&source);
        let tap = |s: &mut Session, flags| {
            s.press_row::<true>(s.target("B").unwrap(), |_| {
                Some(mouse_record(flags, 0., 0., 1., [0.; 2]))
            })
            .unwrap()
            .unwrap();
        };
        if flags == 0 {
            tap(&mut s, 0);
            assert_eq!(s.slot(SlotsId(2)), Some(&Value::str(" B")));
            s.action(ActionsId(4), &[]).unwrap();
        }
        tap(&mut s, flags);
        let keys = if flags == 1 {
            vec!["A", "B"]
        } else {
            vec!["B"]
        };
        let selected = Value::list(keys.into_iter().map(Value::str).collect());
        assert_eq!(s.slot(SlotsId(1)), Some(&Value::some(selected)));
        assert_eq!(
            s.slot(SlotsId(2)),
            Some(&Value::str(if flags == 0 { " B" } else { "" }))
        );
    }
}

#[test]
fn primary_press_is_not_a_mouse_handler() {
    let s = selection_session(&LIST_MENU.replace("bind=selected", "bind=selected press=archive"));
    assert!(!s.plan.takes_mouse_record());
    assert!(!s.plan.reads_mouse_record());
    assert!(s.plan.needs_press_detail());
    assert!(!selection_session(LIST_MENU).plan.needs_press_detail());
}

#[test]
fn primary_press_keeps_the_pending_request() {
    let mut s = selection_session(
        r#"component App:
  state selected: string[] = ["B"]
  state count = 0
  mutation saved as shape string
  action open(e: ListActionEvent):
    count = count + 1
    send saved = save(e.keys)
  view:
    list virtualized=true bind=selected press=open height=100:
      for doc in ["A", "B"] key=doc:
        button doc testId=doc height=20
"#,
    );
    for _ in 0..2 {
        s.dispatch_press_at(s.target("B").unwrap(), None, &|_| {
            mouse_record(0, 0., 0., 2., [0.; 2])
        })
        .unwrap();
        assert_eq!(s.slot(SlotsId(1)), Some(&Value::Number(1.)));
    }
}

#[test]
fn primary_press_selects_one_on_touch() {
    let mut s = selection_session(
        &LIST_MENU
            .replace("bind=selected", "bind=selected press=archive")
            .replace("string[] = []", "string? = none")
            .replace("selected = [\"D\", \"gone\", \"B\"]", "selected = none"),
    );
    s.press_row::<true>(s.target("B").unwrap(), |_| None)
        .unwrap()
        .unwrap();
    assert_eq!(s.slot(SlotsId(1)), Some(&Value::some(Value::str("B"))));
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str(" B")));
}

#[test]
fn primary_press_skips_disabled_members_and_preserves_the_group() {
    let mut s =
        selection_session(&LIST_MENU.replace("bind=selected", "bind=selected press=archive"));
    s.action(ActionsId(4), &[]).unwrap();
    for detail in [1., 3.] {
        let changed = s
            .dispatch_press_at(s.target("D").unwrap(), None, &|_| {
                mouse_record(0, 0., 0., detail, [0.; 2])
            })
            .unwrap();
        assert!(changed.is_empty());
    }
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str("")));
    s.action(ActionsId(3), &[]).unwrap();
    s.dispatch_press_at(s.target("D").unwrap(), None, &|_| {
        mouse_record(0, 0., 0., 2., [0.; 2])
    })
    .unwrap();
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str(" D")));
}

#[test]
fn a_mac_click_starts_optional_selection_and_accessibility_opens_another_row() {
    let source = LIST_MENU
        .replace("bind=selected", "bind=selected press=archive")
        .replace("string[] = []", "string[]? = none")
        .replace("selected = [\"D\", \"gone\", \"B\"]", "selected = some([])");
    let mut s = selection_session(&source);
    select_row(&mut s, "B", 0);
    let selected = |key| Value::some(Value::list(vec![Value::str(key)]));
    assert_eq!(s.slot(SlotsId(1)), Some(&selected("B")));
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str("")));
    press(&mut s, "D");
    assert_eq!(s.slot(SlotsId(1)), Some(&selected("D")));
    assert_eq!(s.slot(SlotsId(2)), Some(&Value::str(" D")));
}

#[test]
fn ordinary_bound_list_presses_keep_their_signature() {
    for role in ["", r#"role="listbox""#] {
        let plan = contract::compile(&format!(
            r#"component App:
  state selected: string[] = []
  action clear:
    selected = []
  view:
    list virtualized=true bind=selected {role} press=clear height=100:
      for doc in ["A", "B"] key=doc:
        button doc height=40
"#
        ))
        .unwrap();
        assert!(!plan.needs_press_detail());
    }
}
