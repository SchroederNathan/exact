//! The root's lists that stand among other content (see `rows::beside`): every turn against
//! the same session rendered whole, and the work of a turn that reaches one row.
use super::*;

const LONG: usize = rows::beside::LEAST + 6;

/// A root whose content is `view`, where `LIST` stands for the list of `items`.
fn plan(view: &str) -> Plan {
    let mut lines = String::new();
    for line in view.lines() {
        let depth = line.len() - line.trim_start().len();
        let pad = " ".repeat(6 + depth);
        match line.trim_start() {
            "LIST" => {
                lines += &format!("{pad}for item in items key=item:\n");
                lines += &format!("{pad}  Row(item=item, chosen=chosen)\n");
            }
            line => lines += &format!("{pad}{line}\n"),
        }
    }
    let routes = match view.contains("stack(nav)") {
        true => "routes nav:\n  home \"/\"\n  page \"/page\"\n  notfound\n\n",
        false => "",
    };
    let moves = match routes {
        "" => "",
        _ => {
            "  action open:\n    nav = push(nav, \"/page\")\n  action close:\n    nav = back(nav)\n"
        }
    };
    let root = if view.contains("tabpanel") {
        r#"main navigationKey=`${top(nav).id}` navigationBack="close" position="relative""#
    } else {
        "column"
    };
    contract::compile(&format!(
        r#"{routes}component App:
  state error = false
  state title = "a"
  state chosen = -1
  state items = [0]
  state divisor = 1
  action flip:
    error = !error
  action rename(next: string):
    title = next
  action choose(next: number):
    chosen = next
  action set(next: number[]):
    items = next
  action both(next: number[]):
    items = next
    error = !error
  action zero:
    divisor = 0
  action fail(next: string):
    title = next
    divisor = 0
{moves}  view:
    {root}:
{lines}component Row:
  props:
    item: number
    chosen: number
  state count = 0
  action more:
    count = count + 1
  view:
    button press=more testId=`row-${{item}}`:
      text `${{item}} ${{count}} ${{item == chosen ? "chosen" : ""}}`
component Second:
  props:
    item: number
  state count = 0
  action more:
    count = count + 1
  view:
    button press=more testId=`second-${{item}}`:
      text `${{item}} ${{count}}`
component Title:
  props:
    text: string
  state open = false
  action toggle:
    open = !open
  view:
    button press=toggle testId="title":
      text (open ? text : "title")
"#
    ))
    .unwrap_or_else(|e| panic!("{e:?}\n{lines}"))
}

/// The nodes of a session in document order, each with its slots numbered in that order:
/// content and rows that change in one turn take their slots in another order than in a
/// whole render.
fn scene(s: &Session) -> Vec<String> {
    let reader = s.reader();
    let mut order = vec![reader.node_at(0).expect("a root").id];
    let mut at = 0;
    while let Some(&id) = order.get(at) {
        let children = reader.child_order(id);
        order.extend((0..children.len()).map(|i| children.get(i).expect("a child")));
        at += 1;
    }
    let numbers: BTreeMap<SlotId, usize> = order.iter().copied().zip(0..).collect();
    let numbered = |&id: &SlotId| {
        let mut node = reader.get(id).expect("a shown node");
        (node.id, node.number, node.mount_generation) = (order[0], 0, 0);
        let parent = node.layout.as_mut().and_then(|l| l.parent.take());
        let parent = parent.map(|slot| numbers[&slot]);
        // Bit 0 of `edge_flags` flips when a button's caption changes direction. It tells one
        // reading of a row from the next, so its value can differ between two sessions.
        let extended = format!("{:?}", reader.extended(id).unwrap_or_default());
        let extended = extended.replace("edge_flags: 1 }", "edge_flags: 0 }");
        format!("{node:?} in {parent:?} {extended}")
    };
    order.iter().map(numbered).collect()
}

/// Run `turn` in both sessions, compare them, and answer what each rendered.
pub(super) fn step(
    sessions: &mut [Session; 2],
    what: &str,
    turn: impl Fn(&mut Session),
) -> [usize; 2] {
    let worked = sessions.each_mut().map(|s| {
        s.state.as_mut().unwrap().evaluations = 0;
        turn(s);
        while let Some(revision) = s.take_revision() {
            s.acknowledge(revision.epoch).unwrap();
        }
        s.state.as_ref().unwrap().evaluations
    });
    let [fast, full] = &*sessions;
    for name in ["title", "row-0", "row-60", "second-60"] {
        let answers = |s: &Session| s.target(name).is_some();
        assert_eq!(answers(fast), answers(full), "{what}: {name}");
    }
    let (rows, whole) = (scene(fast), scene(full));
    for (at, (a, b)) in rows.iter().zip(&whole).enumerate() {
        assert_eq!(a, b, "{what}: node {at}");
    }
    assert_eq!(rows.len(), whole.len(), "{what}");
    assert_eq!(fast.journal(), full.journal(), "{what}");
    worked
}

pub(super) fn sessions(p: &Plan) -> [Session; 2] {
    linked(p, crate::DYNAMIC)
}

fn linked(p: &Plan, links: crate::Links) -> [Session; 2] {
    let mut sessions =
        core::array::from_fn(|_| boot_selected(p, 1, Default::default(), "/", 0., links).unwrap());
    sessions[1].state.as_mut().unwrap().force_whole = true;
    step(&mut sessions, "boot", |_| ());
    sessions
}

fn list(items: impl IntoIterator<Item = usize>) -> Value {
    Value::list(items.into_iter().map(|i| Value::Number(i as f64)).collect())
}

fn press(s: &mut Session, name: &str) {
    let target = s.target(name).unwrap_or_else(|| panic!("no {name}"));
    s.dispatch(target, EventKind::Press, None).unwrap();
}

const KEPT: [(&str, &str); 9] = [
    ("between conditions", "if error:\n  text title\nLIST\ntext title\nif error:\n  text `end`"),
    ("in a condition", "if title == `b`:\n  text title\nif !error:\n  LIST\nif error:\n  text `end`"),
    ("beside content in a condition", "text title\nif !error:\n  text title\n  LIST\n  text `end`"),
    ("in a condition on its length", "if error:\n  text title\nif items.length == 0:\n  text `none`\nelse:\n  LIST"),
    ("in a node", "view:\n  if error:\n    text title\nview aria-label=title:\n  text title\n  LIST\nif error:\n  text `end`"),
    ("beside a component", "if !error:\n  Title(text=title)\nLIST"),
    ("after a short list", "for i in (error ? [1, 2, 3] : [1]) key=i:\n  text `${i}`\nLIST\nif error:\n  text `end`"),
    ("beside another list", "LIST\nview:\n  if error:\n    text title\n  for item in items key=item:\n    Second(item=item)"),
    (
        "beside another list of its node",
        "LIST\nif error:\n  text title\nfor item in items key=item:\n  Second(item=item)",
    ),
];

/// `view` as the content of each page of a stack, which is all the root holds.
fn paged(view: &str) -> String {
    let mut out = String::from("for e in stack(nav) key=e.id:\n  column:");
    for line in view.lines() {
        out += &format!("\n    {line}");
    }
    out
}

/// The views whose lists the root keeps, in the root and in a page.
fn kept() -> impl Iterator<Item = (String, String)> {
    let root = KEPT
        .iter()
        .map(|(name, view)| (name.to_string(), view.to_string()));
    let pages = KEPT
        .iter()
        .map(|(name, view)| (format!("{name} in a page"), paged(view)));
    root.chain(pages)
}

/// Every kind of turn over a list that is empty, short and long, with its neighbours.
fn script(sessions: &mut [Session; 2], name: &str) {
    let ids: Vec<usize> = (0..LONG).collect();
    let mut turned = ids.clone();
    turned.rotate_left(3);
    let without = || ids.iter().copied().filter(|i| i % 7 != 2);
    let lists = [
        list(0..LONG),
        list([500].into_iter().chain(0..LONG)),
        list(turned.iter().copied()),
        list(without()),
        list((0..LONG).chain(600..610)),
        list(700..700 + LONG),
        list([]),
        list(0..3),
        list(0..LONG + 1),
    ];
    for (i, next) in lists.iter().enumerate() {
        for action in [3, 4] {
            let what = format!("{name}: list {i} by action {action}");
            step(sessions, &what, |s| {
                s.action(ActionsId(action), core::slice::from_ref(next))
                    .unwrap()
            });
            for name in ["row-0", "title"] {
                if sessions[0].target(name).is_some() {
                    step(sessions, &format!("{what}, {name}"), |s| press(s, name));
                }
            }
            let title = Value::str(if action == 3 { "b" } else { "a" });
            for (action, value) in [
                (1, Some(title)),
                (2, Some(Value::Number(i as f64))),
                (0, None),
            ] {
                step(sessions, &format!("{what}, action {action}"), |s| {
                    s.action(ActionsId(action), value.as_slice()).unwrap()
                });
            }
        }
    }
}

#[test]
fn a_root_list_and_its_neighbours_change_as_in_a_whole_render() {
    for (name, view) in kept() {
        let name = name.as_str();
        let mut sessions = sessions(&plan(&view));
        assert_eq!(
            sessions[0].keeps_rows(),
            Some(false),
            "{name}: a short list"
        );
        script(&mut sessions, name);
        #[cfg(debug_assertions)]
        assert_eq!(sessions[0].retained(), sessions[1].retained(), "{name}");
    }
}

#[test]
fn a_turn_renders_what_it_reaches_of_a_root_with_a_long_list() {
    for (name, view) in kept() {
        let name = name.as_str();
        let mut sessions = sessions(&plan(&view));
        let set = list(0..LONG);
        step(&mut sessions, name, |s| {
            s.action(ActionsId(3), core::slice::from_ref(&set)).unwrap()
        });
        assert_eq!(sessions[0].keeps_rows(), Some(true), "{name}");
        // A row is a button and its text. Each list is kept, a second one too.
        let second = view.contains("Second").then_some("second-60");
        for row in ["row-3", "row-3", "row-60"].into_iter().chain(second) {
            let [fast, full] = step(&mut sessions, name, |s| press(s, row));
            assert_eq!(fast, 2, "{name}: a press on {row}");
            assert!(
                full >= 2 * LONG,
                "{name}: a whole render makes {full} nodes"
            );
        }
        if name.starts_with("in a condition") && !name.contains("length")
            || name.contains("content in")
        {
            // The list goes with its condition, and is kept again when it returns.
            for _ in 0..2 {
                step(&mut sessions, name, |s| {
                    s.action(ActionsId(0), &[]).unwrap()
                });
            }
        } else {
            for (action, value) in [(0, None), (1, Some(Value::str("b"))), (0, None)] {
                let [fast, _] = step(&mut sessions, name, |s| {
                    s.action(ActionsId(action), value.as_slice()).unwrap()
                });
                assert!(fast < 8, "{name}: action {action} renders {fast} nodes");
            }
        }
        assert_eq!(sessions[0].keeps_rows(), Some(true), "{name}");
        // A row added at the front moves the others.
        let more = list([900].into_iter().chain(0..LONG));
        step(&mut sessions, name, |s| {
            s.action(ActionsId(3), core::slice::from_ref(&more))
                .unwrap()
        });
        let [fast, _] = step(&mut sessions, name, |s| press(s, "row-60"));
        assert_eq!(fast, 2, "{name}: a press after an insertion");
    }
}

/// Two pages show the same list. Each keeps its own rows, a page that leaves takes only its
/// own, and one covered by another turns as the one on top does.
#[test]
fn each_page_keeps_its_own_list() {
    let view = "if error:\n  text title\nview:\n  LIST\ntext `${e.id} ${title}`";
    let mut sessions = sessions(&plan(&paged(view)));
    let set = list(0..LONG);
    let what = "pages";
    let act = |sessions: &mut [Session; 2], action, value: Option<Value>| {
        step(sessions, what, |s| {
            s.action(ActionsId(action), value.as_slice()).unwrap()
        })
    };
    act(&mut sessions, 3, Some(set.clone()));
    let [opened, _] = act(&mut sessions, 7, None);
    assert!(opened < 2 * LONG + 8, "a push renders its page: {opened}");
    for title in ["b", "c"] {
        let [fast, _] = act(&mut sessions, 1, Some(Value::str(title)));
        assert!(fast < 8, "the text of two pages: {fast}");
        let [fast, _] = step(&mut sessions, what, |s| press(s, "row-60"));
        assert_eq!(fast, 2);
        act(&mut sessions, 0, None);
    }
    for items in [list([900].into_iter().chain(0..LONG)), list(0..LONG + 9)] {
        let [fast, _] = act(&mut sessions, 3, Some(items));
        assert!(fast < 40, "the rows added to two pages: {fast}");
    }
    let [closed, _] = act(&mut sessions, 8, None);
    assert!(closed < 8, "Back renders no row: {closed}");
    let [fast, _] = step(&mut sessions, what, |s| press(s, "row-60"));
    assert_eq!(fast, 2);
    #[cfg(debug_assertions)]
    assert_eq!(sessions[0].retained(), sessions[1].retained());
}

/// Rows of two shapes: a row that takes the other one is not the row it replaces, so the
/// list renders whole once, and its rows are sites from then on.
#[test]
fn a_root_list_whose_rows_change_shape_is_no_longer_kept() {
    let view = "if error:\n  text title\nfor item in items key=item:\n  if item == chosen:\n    text `chosen`\n  else:\n    Row(item=item, chosen=chosen)";
    for view in [view.to_owned(), paged(view)] {
        let counts = [LONG, 2400].map(|size| {
            let mut sessions = sessions(&plan(&view));
            let set = list(0..size);
            let what = "two shapes";
            step(&mut sessions, what, |s| {
                s.action(ActionsId(3), core::slice::from_ref(&set)).unwrap()
            });
            assert_eq!(sessions[0].keeps_rows(), Some(true));
            let [first, _] = step(&mut sessions, what, |s| {
                s.action(ActionsId(2), &[Value::Number(4.)]).unwrap()
            });
            assert!(first > size, "{first}");
            assert_eq!(sessions[0].keeps_rows(), Some(false));
            let [next, _] = step(&mut sessions, what, |s| {
                s.action(ActionsId(2), &[Value::Number(5.)]).unwrap()
            });
            assert!(next < size, "{next}");
            if size == LONG {
                script(&mut sessions, what);
            }
            next
        });
        let expected = if view.contains("stack(nav)") { 4 } else { 3 };
        assert_eq!(counts, [expected; 2]);
    }
}

/// Content and rows that a turn refuses together: the refusal names the site that a whole
/// render meets first, and both sessions stay as they were.
#[test]
fn a_root_refuses_a_turn_where_a_whole_render_does() {
    let refused = |sessions: &mut [Session; 2], what: &str, action, value: Option<Value>| {
        let [fast, full] = sessions.each_mut().map(|s| {
            let epoch = s.reader().epoch();
            let refused = s.action(ActionsId(action), value.as_slice()).err();
            assert_eq!(refused.is_some(), s.reader().epoch() == epoch, "{what}");
            refused.map(|e| format!("{e:?}"))
        });
        assert_eq!(fast, full, "{what}");
        fast.is_some()
    };
    let trap = "for i in [1] key=(i / divisor):\n  text `${i}`";
    let rows = "for item in items key=(item / divisor):\n  text `${item} ${title}`";
    for (view, limited) in [
        (format!("if error:\n  text title\n{trap}\n{rows}"), false),
        (format!("if error:\n  text title\n{rows}\n{trap}"), false),
        (
            format!("if !error:\n  text `a ${{title}}`\n{rows}\nif !error:\n  text `b ${{title}}`\nelse:\n  text `c ${{title}}`\n  text `d ${{title}}`\n  text `e ${{title}}`"),
            true,
        ),
    ] {
        let mut sessions = sessions(&plan(&view));
        let set = list(1..=LONG);
        step(&mut sessions, &view, |s| {
            s.action(ActionsId(3), core::slice::from_ref(&set)).unwrap()
        });
        assert_eq!(sessions[0].keeps_rows(), Some(true), "{view}");
        assert!(refused(&mut sessions, &view, 5, None), "{view}");
        step(&mut sessions, &view, |s| {
            s.action(ActionsId(0), &[]).unwrap()
        });
        step(&mut sessions, &view, |s| {
            s.action(ActionsId(0), &[]).unwrap()
        });
        if limited {
            // Each row holds the title, and so do two texts around the rows, or three where
            // `error` is set. The rows alone stay within the limit with the first title, and
            // the root with the second.
            let near = |n: usize| {
                let title = exact_plan::strings::MAX_STRING / n - 64;
                Some(Value::str(&"x".repeat(title)))
            };
            assert!(refused(&mut sessions, &view, 1, near(LONG)));
            assert!(!refused(&mut sessions, &view, 1, near(LONG + 2)));
            assert!(refused(&mut sessions, &view, 0, None), "one title more");
        }
    }
}

/// Every key of a list counts on top of the content before it, before a later key is run:
/// where both refuse, the size is reported, as where the rows are the root's own sites.
#[test]
fn a_root_list_charges_every_key_after_the_content_before_it() {
    let view = "if !error:\n  text `${title}`\nfor item in items key=(item == 69 ? item / divisor : item):\n  text `${item}`";
    let mut sessions = sessions(&plan(view));
    let set = list(0..LONG);
    step(&mut sessions, view, |s| {
        s.action(ActionsId(3), core::slice::from_ref(&set)).unwrap()
    });
    assert_eq!(sessions[0].keeps_rows(), Some(true));
    let near = Value::str(&"b".repeat(exact_plan::strings::MAX_STRING - 1_000));
    for s in &mut sessions {
        let mut refused = |action, args: &[Value]| {
            let error = s.action(ActionsId(action), args).unwrap_err();
            format!("{error:?}")
        };
        let key = refused(5, &[]);
        assert!(
            key.contains("NonFiniteKey") && key.contains("Region("),
            "{key}"
        );
        let size = refused(6, core::slice::from_ref(&near));
        assert!(
            size.contains("ValueTooLarge") && size.contains("Region("),
            "{size}"
        );
    }
}

#[test]
fn a_router_without_a_list_uses_only_sites() {
    let p = plan(&paged("text title"));
    let [s, _] = sessions(&p);
    let region = s.state.as_ref().unwrap().region.as_ref().unwrap();
    assert!(region.rows.is_none());
    assert!(!crate::rows_beside(&p));
}

#[test]
fn classifying_lists_without_a_router_reads_no_bytecode() {
    let mut p = plan("LIST");
    assert!(p.router.is_none());
    p.code_mut().resize(80 * 1024, 0);
    let cold = Plan::decode_admitted::<{ exact_plan::table_id::ALL_MASK }>(&p.encode()).unwrap();
    assert!(cold.is_code_paged());
    assert!(!crate::rows_beside(&cold));
    assert!(!rows::beside::pages(&cold, 0));
    assert_eq!(cold.code_cache_pages(), 0);
}

#[test]
fn changing_shapes_beside_a_window_or_in_a_panel() {
    let rows = r#"for item in items key=item:
  if item == chosen:
    text "chosen"
  else:
    text `Item ${item}`"#;
    let window = r#"if !error:
  list virtualized=true height=96 width=120 estimated-item-height=24 testId="port":
    for i in range(40) key=i:
      view height=24:
        text `row ${i}`"#;
    let panel = r#"row role="tablist":
  button role="tab" aria-selected=true aria-controls="panel" press=flip:
    text "Choose"
column position="absolute" inset=0 role="tabpanel" id="panel":
  for e in stack(nav) key=e.id:
    column navigationKey=`${e.id}` position="absolute" inset=0:
      ROWS"#;
    for view in [
        format!("{rows}\n{window}"),
        panel.replace("ROWS", &rows.replace('\n', "\n      ")),
    ] {
        let p = plan(&view);
        let tabs = crate::tabs::tab_panels(&p) > 0;
        let counts = [LONG, 2400].map(|size| {
            let mut pair = core::array::from_fn(|_| {
                let bounds = Constraints::new(240 * 64, 192 * 64);
                if tabs {
                    let links = crate::Links {
                        regions: Some(crate::TAB_REGIONS),
                        columns: Some(&crate::TAB_COLUMNS),
                        ..crate::DYNAMIC
                    };
                    boot_selected(&p, 1, bounds, "/", 0., links).unwrap()
                } else {
                    panel_session(&p)
                }
            });
            pair[1].state.as_mut().unwrap().force_whole = true;
            step(&mut pair, "boot", |_| ());
            let mut act = |action, value: Option<Value>| {
                let control = pair[1].state.as_mut().unwrap();
                control.region.as_mut().unwrap().reads.invalidate();
                let [fast, full] = step(&mut pair, &view, |s| {
                    s.action(ActionsId(action), value.as_slice()).unwrap()
                });
                assert_eq!(
                    pair[0].windows().map(Windows::charges),
                    pair[1].windows().map(Windows::charges)
                );
                assert!(full >= size, "{full}");
                fast
            };
            act(3, Some(list(0..size)));
            let edit = act(2, Some(Value::Number(4.)));
            let insert = act(3, Some(list([size].into_iter().chain(0..size))));
            let remove = act(3, Some(list(0..size)));
            let back = if tabs {
                act(7, None);
                act(8, None)
            } else {
                act(4, Some(list(1..size + 1)));
                act(4, Some(list(0..size)));
                0
            };
            [edit, insert, remove, back]
        });
        let expected = if tabs { [2, 2, 2, 1] } else { [1, 1, 1, 0] };
        assert_eq!(counts, [expected; 2], "{view}");
    }
}

/// Two tabs that each hold a stack. `row` stands beside the stack, and `page` in each page.
fn tabbed(row: &str, page: &str) -> Plan {
    let page = page.replace('\n', "\n              ");
    contract::compile(&format!(
        r#"routes nav:
  tab home "/"
  tab other "/other"
  page "/page/:n"
  notfound

component App:
  state items = [0]
  state title = "Home"
  state noted = 0
  action set(next: number[]):
    items = next
  action open(n: string):
    nav = push(nav, path("page", n))
  action close:
    nav = back(nav)
  action pick(name: string):
    nav = select(nav, name)
  action rename(next: string):
    title = next
  action note(depth: number):
    noted = depth
  view:
    main navigationKey=`${{top(nav).id}}` navigationBack="close" position="relative":
      text `noted ${{noted}}`
      for tab in nav.tabs key=tab.name:
        column inert=(nav.tab != tab.name):
          {row}
          for e in tab.stack key=e.id:
            column testId=`page-${{e.id}}`:
              input value="" aria-label="Note" testId=`field-${{e.id}}`
              {page}
              for item in items key=item:
                text `${{item}}`
component Card:
  props:
    label: string
  state count = 0
  action more:
    count = count + 1
  view:
    button press=more testId=`card-${{label}}`:
      text `${{label}} ${{count}}`
component Frame:
  slot
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" press=toggle
      if open:
        children
"#
    ))
    .unwrap_or_else(|e| panic!("{e:?}\n{row}\n{page}"))
}

/// The pages that stand, by the identity of each page and its field.
fn pages(s: &Session) -> Vec<(String, SlotId, SlotId)> {
    (0..12)
        .filter_map(|id| {
            let page = s.target(&format!("page-{id}"))?;
            let field = s.target(&format!("field-{id}")).expect("a page's field");
            Some((id.to_string(), page, field))
        })
        .collect()
}

/// A push and Back in one tab keep the pages that stay, at any length. What reads the stack
/// renders again, and nothing beside it.
#[test]
fn a_stack_in_a_tab_changes_without_rendering_the_pages_that_stay() {
    // Beside the two columns and the root that hold the stack, Back renders `each` nodes of
    // every page that stays.
    for (row, page, each) in [
        ("text \"Tab\"", "text \"Page\"", 0),
        ("text tab.name", "text tab.name", 0),
        (
            "text (tab.name == \"home\" ? title : tab.name)",
            "if tab.name == \"home\":\n  text title",
            0,
        ),
        (
            "Card(label=tab.name)",
            "Card(label=`${tab.name} ${e.id}`)",
            0,
        ),
        ("text \"Tab\"", "Frame():\n  text tab.name", 0),
        (
            "text \"Tab\"",
            "Frame():\n  text `${tab.stack.length} deep`",
            3,
        ),
        ("text \"Tab\"", "text `${tab.stack.length} deep`", 2),
        (
            "text \"Tab\"",
            "column:\n  text \"Stays\"\n  if tab.stack.length > 1:\n    text `${title} above`",
            2,
        ),
        (
            "text \"Tab\"",
            "button \"Depth\" testId=`depth-${e.id}` press=note(tab.stack.length)",
            2,
        ),
        (
            "text \"Tab\"",
            "Card(label=`${tab.stack.length} ${e.id}`)",
            3,
        ),
    ] {
        let p = tabbed(row, page);
        let counts = [LONG, 2 * LONG].map(|size| {
            let mut sessions = linked(&p, FRAMES);
            let act = |sessions: &mut _, action, value: Option<Value>| {
                step(sessions, &format!("{row}, {page}: action {action}"), |s| {
                    s.action(ActionsId(action), value.as_slice()).unwrap()
                })
            };
            act(&mut sessions, 0, Some(list(0..size)));
            let mut stood = vec![pages(&sessions[0])];
            for n in ["1", "2", "3"] {
                let [pushed, _] = act(&mut sessions, 1, Some(Value::str(n)));
                assert!(
                    pushed < size + 24,
                    "{page}: a push renders its page: {pushed}"
                );
                stood.push(pages(&sessions[0]));
            }
            let mut rendered = Vec::new();
            for _ in 0..2 {
                stood.pop();
                rendered.push(act(&mut sessions, 2, None)[0]);
                let now = pages(&sessions[0]);
                assert_eq!(now.len(), stood.last().unwrap().len(), "{page}");
                assert!(now.iter().all(|page| stood.last().unwrap().contains(page)));
            }
            for name in ["other", "home"] {
                rendered.push(act(&mut sessions, 3, Some(Value::str(name)))[0]);
                assert_eq!(pages(&sessions[0]), *stood.last().unwrap(), "{page}");
            }
            rendered.push(act(&mut sessions, 4, Some(Value::str("Start")))[0]);
            // A handler reads the stack as it is now.
            for (id, ..) in pages(&sessions[0]) {
                for name in [format!("depth-{id}"), format!("card-home {id}")] {
                    if sessions[0].target(&name).is_some() {
                        step(&mut sessions, page, |s| press(s, &name));
                    }
                }
            }
            act(&mut sessions, 1, Some(Value::str("4")));
            act(&mut sessions, 2, None);
            #[cfg(debug_assertions)]
            {
                // The lists of a tab's new page can follow those of a later tab.
                let [fast, full] = sessions.each_ref().map(|s| {
                    let text = s.retained();
                    let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
                    lines.sort();
                    lines
                });
                assert_eq!(fast, full, "{page}");
            }
            rendered
        });
        let [first, second, turns @ ..] = &counts[0][..4] else {
            unreachable!()
        };
        assert_eq!([*first, *second], [3 + 3 * each, 3 + 2 * each], "{page}");
        assert_eq!(turns, [3, 3], "{page}: a change of tabs");
        assert_eq!(counts[0], counts[1], "{page}: at both lengths");
    }
}

/// The same for an `outlet`, whose tabs are panels.
#[test]
fn an_outlet_in_tabs_keeps_the_pages_that_stay() {
    let p = contract::compile(
        r#"routes nav:
  tab home "/" Home:
    page "/page/:n" Page
  tab other "/other" Home
  notfound Home

component App:
  action open(n: string):
    nav = push(nav, path("page", n))
  action close:
    nav = back(nav)
  action pick(name: string):
    nav = select(nav, name)
  view:
    main navigationKey=`${top(nav).id}` navigationBack="close" position="relative" width=320 height=480:
      column position="relative" height=400:
        outlet
      row role="tablist":
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home"):
          text "Home"
        button role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other"):
          text "Other"
component Home:
  view:
    column:
      Rows()
component Page(n: string):
  state count = 0
  action more:
    count = count + 1
  view:
    column testId=`page-${n}`:
      button press=more testId=`field-${n}`:
        text `${count}`
      Rows()
component Rows:
  view:
    column:
      for item in range(200) key=item:
        text `${item}`
"#,
    )
    .unwrap();
    let mut sessions = linked(
        &p,
        crate::Links {
            regions: Some(crate::TAB_REGIONS),
            columns: Some(&crate::TAB_COLUMNS),
            ..FRAMES
        },
    );
    let act = |sessions: &mut [Session; 2], action, value: &str| {
        let value = (!value.is_empty()).then(|| Value::str(value));
        let [fast, _] = step(sessions, &format!("{action} {value:?}"), |s| {
            s.action(ActionsId(action), value.as_slice()).unwrap()
        });
        (fast, pages(&sessions[0]))
    };
    let count = |s: &Session, page: &str| {
        let label = s.reader().child_order(s.target(page).unwrap()).get(0);
        format!("{:?}", s.reader().get(label.unwrap()).unwrap().text)
    };
    for n in ["1", "2", "3"] {
        let (pushed, _) = act(&mut sessions, 0, n);
        assert!(pushed < 230, "a push renders its page: {pushed}");
        let field = format!("field-{n}");
        step(&mut sessions, "a press", |s| press(s, &field));
        assert!(count(&sessions[0], &field).contains('1'));
    }
    let (_, open) = act(&mut sessions, 2, "other");
    assert_eq!(open.len(), 3);
    assert_eq!(act(&mut sessions, 2, "home").1, open);
    for left in [2, 1] {
        let (closed, now) = act(&mut sessions, 1, "");
        assert!(closed < 12, "Back renders no row: {closed}");
        assert_eq!(now, open[..left]);
        assert!(count(&sessions[0], "field-1").contains('1'));
    }
    let (turned, now) = act(&mut sessions, 2, "other");
    assert!(turned < 12, "{turned}");
    assert_eq!(now, open[..1]);
    assert_eq!(act(&mut sessions, 2, "home").1, open[..1]);
}
