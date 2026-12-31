//! `select multiple`: what it takes, and the hosts that refuse it.

use crate::folder::Folder;

const APP: &str = r#"component App:
  state deck = true
  state verbs = false
  action choose(ids: string[]):
    deck = ids.includes("deck")
    verbs = ids.includes("verbs")
  view:
    column:
      select multiple change=choose aria-label="Filters":
        option "Study" value="deck" selected=deck
        option "Study" value="verbs" selected=verbs
"#;

#[test]
fn only_the_web_takes_an_unpaired_multiple_select() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, APP).unwrap();
    contract::compile_path_ported_for_target(&path, "web").unwrap();
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let errors = contract::compile_path_ported_for_target(&path, host)
            .err()
            .unwrap_or_else(|| panic!("{host} took a multiple select"));
        assert_eq!((errors[0].span.line, errors[0].span.col), (9, 14));
        assert!(
            errors[0]
                .message
                .contains(if matches!(host, "ios" | "macos") {
                    "toolbarPlacement"
                } else {
                    "works only on the web"
                })
                && errors[0]
                    .message
                    .contains(r#"`input type="checkbox" switch`"#),
            "{errors:?}"
        );
    }
}

#[test]
fn a_multiple_select_refuses_what_would_hide_a_choice() {
    contract::compile(APP).unwrap();
    let call = "select(multiple, change=choose, aria-label=\"Filters\"):";
    let parens = APP.replace(
        r#"select multiple change=choose aria-label="Filters":"#,
        call,
    );
    assert_ne!(parens, APP);
    contract::compile(&parens).unwrap();
    let twice = parens.replace("(multiple,", "(multiple, multiple,");
    let error = format!("{:?}", contract::compile(&twice).err());
    assert!(error.contains("`multiple` appears twice"), "{error}");
    // The word is HTML's, whatever a state of that name holds.
    contract::compile(&APP.replace("  state deck", "  state multiple = 1\n  state deck")).unwrap();
    for (from, to, fix) in [
        (
            "multiple change",
            "multiple=deck change",
            "is the bare word",
        ),
        (
            "change=choose",
            r#"value="deck" change=choose"#,
            "takes no `value`",
        ),
        ("change=choose", "input=choose", "takes no `input`"),
        ("change=choose ", "", "needs `change=`"),
        ("change=choose", "bind=deck", "`selected=` on each `option`"),
        (" selected=verbs", "", "needs `selected=`"),
        (r#"value="verbs""#, r#"value="deck""#, "have the value"),
        ("ids: string[]", "ids: string", "string[]"),
        (
            "multiple change=choose",
            r#"value="deck""#,
            "of `select multiple`",
        ),
        ("selected=deck", r#"selected="deck""#, "selected"),
    ] {
        let source = APP.replacen(from, to, 1);
        assert_ne!(source, APP);
        let error = contract::compile(&source)
            .err()
            .unwrap_or_else(|| panic!("compiled {to}"));
        assert!(format!("{error:?}").contains(fix), "{to}: {error:?}");
    }
    // Every group of a select shows at once.
    let grouped = |value: &str| {
        format!(
            "{APP}        optgroup label=\"More\":\n          option \"Study\" value=\"{value}\" selected=deck\n"
        )
    };
    contract::compile(&grouped("nouns")).unwrap();
    let error = format!("{:?}", contract::compile(&grouped("deck")).err());
    assert!(error.contains("have the value"), "{error}");
    // Two arms of a condition never show together.
    let arms = APP.replace(
        "        option \"Study\" value=\"verbs\"",
        "        if deck:\n          option \"Verbs\" value=\"verbs\" selected=true\n        else:\n          option \"Study\" value=\"verbs\"",
    );
    contract::compile(&arms).unwrap();
    // What is around a condition shows with either arm, wherever it is written.
    let beside = arms.replacen("value=\"deck\"", "value=\"verbs\"", 1);
    // Without a `value`, HTML reads runs of spaces in the text as one.
    let spaces = APP
        .replace("\"Study\" value=\"deck\"", "\"Old  words\"")
        .replace("\"Study\" value=\"verbs\"", "\"Old words\"");
    for source in [beside, spaces] {
        let error = format!("{:?}", contract::compile(&source).err());
        assert!(error.contains("have the value"), "{error}");
    }
}

#[test]
fn search_tokens_bind_ids_apart_from_the_query() {
    let source = r#"type Token = { id: string, label: string, active: bool }
component App:
  state tokens = [Token(id="deck-1", label="Study", active=true), Token(id="deck-2", label="Study", active=true)]
  state query = "海辺"
  action edit(text: string):
    query = text
  action filters(ids: string[]):
    tokens = tokens.map(t => t with { active: ids.includes(t.id) })
  view:
    column:
      input id="q" type="search" value=query input=edit aria-label="Search"
      select multiple change=filters aria-controls="q" toolbarPlacement="search":
        for t in tokens key=t.id:
          option t.label value=t.id selected=t.active
"#;
    let dir = Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(&path, source).unwrap();
    contract::compile_path_ported_for_target(&path, "ios").unwrap();
    contract::compile_path_ported_for_target(&path, "macos").unwrap();
    for host in ["web", "android", "linux", "windows"] {
        let errors = contract::compile_path_ported_for_target(&path, host)
            .err()
            .unwrap();
        assert!(
            errors[0].message.contains("select multiple") && errors[0].message.contains("switch"),
            "{host}: {errors:?}"
        );
    }
    for (from, to, fix) in [
        ("value=t.id", "", "distinct"),
        ("value=t.id", "value=\"a\0b\"", "NUL"),
        (
            "selected=t.active",
            "selected=t.active disabled=true",
            "unavailable",
        ),
        (
            "aria-controls=\"q\"",
            "aria-controls=\"other\"",
            "aria-controls",
        ),
    ] {
        std::fs::write(&path, source.replace(from, to)).unwrap();
        let errors = contract::compile_path_ported_for_target(&path, "ios")
            .err()
            .unwrap();
        assert!(errors[0].message.contains(fix), "{errors:?}");
    }
}

#[test]
fn one_scope_select_and_one_token_select_can_share_a_search() {
    let field = r#"component App:
  state query = "たべる"
  state due = true
  state scope = "deck"
  action filters(ids: string[]):
    due = ids.includes("due")
  action choose(value: string):
    scope = value
  view:
    column:
      input id="q" type="search" bind=query aria-label="Search"
"#;
    let scopes = r#"      select value=scope change=choose aria-controls="q" toolbarPlacement="search" aria-label="Search in":
        option "This Deck" value="deck"
        option "All Decks" value="all"
"#;
    let tokens = r#"      select multiple change=filters aria-controls="q" toolbarPlacement="search":
        option "Due" value="due" selected=due
"#;
    let button = r#"      button "All" aria-pressed=due aria-controls="q" toolbarPlacement="search" press=choose("all")
"#;
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let check = |host| contract::compile_path_ported_for_target(&path, host);
    for (first, second) in [(scopes, tokens), (tokens, scopes)] {
        std::fs::write(&path, format!("{field}{first}{second}")).unwrap();
        for host in ["ios", "macos"] {
            check(host).unwrap();
        }
        for host in ["web", "android", "linux", "windows"] {
            let errors = check(host).err().expect("unsupported placement");
            let message = &errors[0].message;
            assert!(
                message.contains("toolbarPlacement") && message.contains("page"),
                "{host}: {message}"
            );
        }
    }
    for (first, second) in [
        (scopes, scopes),
        (tokens, tokens),
        (button, tokens),
        (scopes, button),
    ] {
        std::fs::write(&path, format!("{field}{first}{second}")).unwrap();
        let errors = check("ios").err().expect("conflicting search controls");
        assert!(
            errors[0].message.contains("one `select multiple`"),
            "{errors:?}"
        );
    }
}
