use super::*;

#[test]
fn pressing_an_internal_link_uses_the_nearest_navigate_handler_or_the_router() {
    let open = |target_id: Option<&str>, reuse| {
        Some(WindowIntent::Open {
            url: "/item/1".into(),
            target_id: target_id.map(str::to_owned),
            reuse,
            issued_epoch: 0,
        })
    };
    let named = |in_place| {
        if cfg!(exact_host_appkit) {
            ("/", open(Some("exact:window:editor"), true))
        } else {
            (in_place, None)
        }
    };
    for (binding, target, (expected, window)) in [
        ("", "", ("/item/1", None)),
        ("navigate=follow", r#"target="_self""#, ("/item/2", None)),
        (
            "navigate=follow",
            r#"target="_blank""#,
            ("/", open(None, false)),
        ),
        ("", r#"target="_TOP""#, ("/item/1", None)),
        ("navigate=follow", r#"target="_parent""#, ("/item/2", None)),
        ("", r#"target="editor""#, named("/item/1")),
        ("navigate=follow", r#"target="editor""#, named("/item/2")),
        ("", "target=editor", named("/item/1")),
        ("", "target=reserved", ("/item/1", None)),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
  item "/item/:id"
component App:
  state editor = "editor"
  state reserved = "window-2"
  action follow(url: string):
    nav = push(nav, "/item/2")
  view:
    main navigationKey=`${{top(nav).id}}` {binding}:
      link "Item" href="/item/1" testId="item" {target}
"#
        ))
        .unwrap();
        let (mut h, _) = host(&plan);
        let node = h.node("item");
        let case = format!("{binding} {target}");
        assert_eq!(h.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(h.engine.run(), Verdict::Accepted, "{case}");
        assert_eq!(h.engine.url(), expected, "{case}");
        assert_eq!(h.engine.take_window_intents(), window.as_slice(), "{case}");
    }
}
