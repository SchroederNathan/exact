use super::*;
#[test]
fn seeded_retained_decode_hooks_require_one_anchor() {
    let compiled=contract::compile("type Row = {\n  price: string,\n}\nsource load() -> Row[]:\n  url \"https://numbers.example/rows\"\ncomponent App:\n  resource rows = load() as shape Row[] else empty()\n  view:\n    text `${rows.length}`\n").unwrap();
    let plan = Plan::new(&compiled);
    crate::expr::Helper::Parsed.require(&plan);
    for (source, transaction) in [
        (include_str!("mutation.js"), true),
        (include_str!("resource.js"), false),
    ] {
        assert!(wire(&plan, source.into(), transaction).is_ok());
        let from = if transaction {
            "row.decode(parsed)"
        } else {
            "value=resource.decode(parsed)"
        };
        for to in [String::new(), from.repeat(2)] {
            assert!(wire(&plan, source.replace(from, &to), transaction).is_err());
        }
    }
}

#[test]
#[ignore = "hourly: parsed record fields follow decoded changes without retaining retired rows"]
fn parsed_record_fields_follow_decoded_changes_without_retaining_retired_rows() {
    let parse = crate::expr::Helper::Number.source();
    let parse = crate::turn_work::number(parse).unwrap();
    for n in [0, 64, 256, 1024] {
        let helpers = format!(
            "{}{}",
            include_str!("number-rows.js"),
            include_str!("number-retain.js")
        );
        let check = |helpers: &str| {
            let source=format!("const $work={{parses:0}};{parse}{helpers}let old=Array.from({{length:{n}}},(_,i)=>[i,i+'.50']);for(const r of old){{$parsed(r,1);$parsed(r,1);}}if($work.parses!=={n})process.exit(1);const next=$retain(old,[...old.map(r=>[...r]),[{n},'{n}.50']]);$work.parses=0;for(const r of next){{$parsed(r,1);$parsed(r,1);}}if($work.parses!==1||next.slice(0,{n}).some((r,i)=>r!==old[i]))process.exit(2);let row=[0,'not a number'];if($parsed(row,1)!==null||$parsed(row,1)!==null)process.exit(3);row[1]='2.50';if($parsed(row,1)!==2.5)process.exit(4);const changed=$retain(next,next.map((r,i)=>i===0?[r[0],'900.25']:[...r]));if($parsed(changed[0],1)!==900.25)process.exit(5);");
            crate::tests::bun::run(&source).status.success()
        };
        assert!(check(&helpers));
        assert!(!check(&helpers.replace(
            "if(old&&old[0]===input)",
            "if(false&&old&&old[0]===input)"
        )));
        assert!(!check(
            &helpers.replace("if(old&&old[0]===input)", "if(old)")
        ));
    }
}

#[test]
fn an_answer_that_can_come_again_keeps_the_records_it_repeats() {
    let declared =
        "source load(kind: string) -> Row[]:\n  url \"https://rows.example/rows/{kind}\"\n";
    let graphql = "source load(kind: string) -> Row[]:\n  url \"https://rows.example/graphql\"\n  graphql \"query($kind: String!) { rows(kind: $kind) { name } }\"\n  pointer \"/data/rows\"\n";
    let own = "export const load = (kind: string) => [{name: kind}]";
    let list = "resource rows = load(\"all\") as shape Row[]";
    let by_query = "resource rows = load(query) as shape Row[]";
    let pages = "resource pages = load(cursor ?? \"all\")\n    pages cursor: string\n    next page => page.length == 0 ? none : some(page.length.toString())\n    limit 3\n    as shape Row[]\n  derive rows = pages.flat()";
    let beside = format!("{pages}\n  resource first = load(\"first\") as shape Row[]\n  derive one = first.filter(row => row.name.includes(query))");
    let written = format!("{declared}source word() -> string:\n  url \"https://rows.example/word\"\nsource write(name: string) -> Row:\n  url \"https://rows.example/rows/{{name}}\"\n  method \"POST\"\n");
    let after = format!("resource first = word() as shape string\n  {list}\n  mutation saved as shape Row refreshes rows");
    let kept = "resource rows = load(\"all\") as shape Row[] keep";
    let single = format!(
        "{declared}source one(kind: string) -> Row:\n  url \"https://rows.example/row/{{kind}}\"\n"
    );
    let beside_one = format!("{list}\n  resource first = one(\"all\") as shape Row");
    let page = "type Body = { rows: Row[] }\ntype Page = { title: string, body: Body }\nsource load(kind: string) -> Page:\n  url \"https://rows.example/page/{kind}\"\n";
    let of_page = "resource page = load(\"all\") as shape Page\n  derive rows = page.body.rows";
    let missing = declared.replace("Row[]:", "Row[]?:");
    let optional = "resource reply = load(\"all\") as shape Row[]?\n  derive rows = reply ?? []";
    // None of these repeats the records of a list: the input cannot change, each item has a text
    // for its answer, and the browser itself gives the size of its window.
    let fixed = "state kind = \"all\"\n  resource rows = load(kind) as shape Row[]";
    let words = format!("{declared}source word(id: string) -> string:\n  url \"https://rows.example/word/{{id}}\"\n");
    let each = format!("{list}\n  state ids = [\"a\", \"b\"]\n  resource texts = word(id) for id in ids as shape string");
    let each_one = format!(
        "{list}\n  state ids = [\"a\", \"b\"]\n  resource records = one(id) for id in ids as shape Row"
    );
    let sized = format!("type Facts = {{ width: number }}\n{declared}");
    let window = format!("{list}\n  resource window = exactViewport() as shape Facts\n  derive wide = window.width > 600");
    let refresh = "refresh rows";
    let none = "query = \"\"";
    for (source, module, resource, action, kept) in [
        (declared, "", list, refresh, "row.value,row.decode(parsed)"),
        (declared, "", list, none, ""),
        (declared, "", by_query, none, "row.value,row.decode(parsed)"),
        (
            &missing,
            "",
            optional,
            "refresh reply",
            "row.value,row.decode(parsed)",
        ),
        (declared, "", kept, none, "row.value,row.decode(parsed)"),
        (&single, "", &beside_one, "refresh first", ""),
        (
            page,
            "",
            of_page,
            "refresh page",
            "row.value,row.decode(parsed)",
        ),
        (declared, "", fixed, none, ""),
        (&words, "", &each, "refresh texts", ""),
        (
            &single,
            "",
            &each_one,
            "refresh records",
            "row.value,row.decode(parsed)",
        ),
        (&single, "", &each_one, none, ""),
        (&sized, "", &window, "refresh window", ""),
        (graphql, "", list, refresh, "row.value,row.decode("),
        (declared, "", pages, "refresh pages", ""),
        (
            declared,
            "",
            &beside,
            "refresh first",
            "row.chunks?0:row.value,row.decode(parsed)",
        ),
        (
            &written,
            "",
            &after,
            "send saved = write(query)",
            "row.value,row.decode(parsed)",
        ),
        ("", own, list, refresh, "cur.value,cur.decode(val)"),
        ("", own, list, none, ""),
    ] {
        let (_dir, request) = crate::regressions_tests::fixture(&format!(
            r#"type Row = {{ name: string }}
{source}
component App:
  state query = ""
  {resource}
  derive found = rows.filter(row => row.name.includes(query))
  action typed(value: string):
    query = value
  action again:
    {action}
  view:
    column:
      input value=query input=typed aria-label="Find"
      button "Again" press=again
      text found.length
      for row in found key=row.name:
        text row.name
"#
        ));
        if !module.is_empty() {
            std::fs::write(request.app.join("app.ts"), module).unwrap();
        }
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(
            html.contains("function $retain("),
            !kept.is_empty(),
            "{source}: {resource}, {action}"
        );
        assert!(
            kept.is_empty() || html.contains(&format!("$retain({kept}")),
            "{kept}: {source}, {resource}, {action}"
        );
    }
}

#[test]
fn a_world_record_does_not_select_the_function() {
    // The second page has the same caches and a list that repeats its records.
    for (rows, defined) in [("", false), (" keep", true)] {
        let (_dir, request) = crate::regressions_tests::fixture(&format!(
            r#"type Row = {{ name: string }}
type Hud = {{ coins: number }}
source load(kind: string) -> Row[]:
  url "https://rows.example/rows/{{kind}}"
component App:
  state query = ""
  resource rows = load("all") as shape Row[]{rows}
  resource hud = exactSurface("world") as shape Hud keep
  derive found = rows.filter(row => row.name.includes(query))
  action typed(value: string):
    query = value
  view:
    column:
      input value=query input=typed aria-label="Find"
      canvas surface=world() width=100 height=100 aria-label="World"
      text hud.coins
      for row in found key=row.name:
        text row.name
"#
        ));
        std::fs::write(
            request.app.join("app.json"),
            r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"},"worlds":{"world":"exact-game-plant-life"}}"#,
        )
        .unwrap();
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(html.contains("data-exact-world=\"world\""));
        assert_eq!(html.contains("function $retain("), defined, "{rows}");
    }
}

#[test]
fn only_rows_comparing_a_record_with_a_list_share_its_comparison() {
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},"worlds":{"world":"exact-game-plant-life"}}"#;
    let source = r#"type Hud = { coins: number }
component App:
  state n = 2
  action tick:
    n = n + 1
  view:
    column:
      button "Tick" press=tick
      canvas surface=world() width=100 height=100 aria-label="World"
      for x in range(n) key=x:
        text x.toString()
"#;
    let reader = source
        .replace(
            "  state",
            "  resource hud = exactSurface(\"world\") as shape Hud keep\n  state",
        )
        .replace("x.toString()", "(x + hud.coins).toString()");
    let lists = reader.replace("coins: number", "coins: number, scores: number[]");
    let plain = lists.replace("(x + hud.coins)", "x");
    let outside = plain.replace(
        "      for x",
        "      text sum(hud.scores).toString()\n      for x",
    );
    let subject = plain.replace("range(n)", "range(hud.scores.length)");
    let key = plain.replace("key=x", "key=(x + hud.scores.length)");
    let inside = lists.replace("hud.coins", "sum(hud.scores)");
    let both = lists.replace("hud.coins", "hud.coins + sum(hud.scores)");
    // A hint where the replies differ does not shorten the walk of an equal list of the surface.
    let hinted = both
        .replace(
            "component App:\n",
            "type Screen = { width: number }\nsource costs() -> number[]:\n  url \"https://shop.example/costs\"\ncomponent App:\n  resource screen = exactViewport() as shape Screen\n  resource prices = costs() as shape number[]\n",
        )
        .replace("    n = n + 1", "    n = n + 1\n    refresh prices")
        .replace("      button", "      text `${screen.width}`\n      button")
        + "      for i in range(9) key=i:\n        text match prices.at(i) { case some(p) => `${p}`, case none => \"-\" }\n";
    for (page, reads) in [
        (source, false),
        (&reader, false),
        // The one number that a row reads is compared alone.
        (&lists, false),
        (&both, true),
        (&hinted, true),
        (&plain, false),
        (&outside, false),
        (&subject, false),
        (&key, false),
        (&inside, true),
    ] {
        let (dir, result) = crate::tests::build_app(manifest, page, false);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        assert_eq!(html.contains("function equalLists("), reads, "{page}");
    }
}

#[test]
fn rows_reading_two_fields_of_a_reply_compare_its_list_once() {
    let source = r#"routes nav:
  tab home "/" render=client
  tab help "/help" render=client
type Item = { id: string, price: number }
type Shelf = { currency: string, unit: string, saved: string[], items: Item[] }
source load() -> Shelf:
  url "https://shop.example/shelf"
component App:
  resource shelf = load() as shape Shelf else empty()
  state picked = ""
  action again:
    refresh shelf
  action pick(id: string):
    picked = id
  view:
    main navigationKey=top(nav).url:
      button "Again" press=again
      text picked
      for item in shelf.items key=item.id:
        button press=pick(item.id):
          text `${item.price} ${shelf.currency} ${shelf.unit}`
"#;
    let shares = |source: &str| {
        let html = crate::expr_tests::build(source).unwrap();
        html.contains("function equalLists(")
    };
    assert!(shares(source));
    // A reply that cannot come again is compared with nothing that it repeats.
    assert!(!shares(&source.replace("refresh shelf", "picked = \"\"")));
    // One field is compared alone, unless it is a list. So is each item.
    let one = source.replace(" ${shelf.unit}", "");
    assert!(!shares(&one));
    assert!(shares(&one.replace(
        "${shelf.currency}",
        "${shelf.saved.includes(item.id) ? \"In\" : \"Out\"}"
    )));
    let items = one.replace(" ${shelf.currency}", "");
    assert!(!shares(&items));
    // A row that draws the list visits its items in any case.
    let (head, list) = items.split_once("      for item").unwrap();
    let list = list.replace("\n  ", "\n    ");
    assert!(!shares(&format!(
        "{head}      for shelf_id in [1, 2] key=shelf_id:\n        for item{list}"
    )));
    // A page that looks up its rows in a reply hints where two lists differ instead.
    let hinted = source
        .replace(
            "component App:\n",
            "type Screen = { width: number }\ncomponent App:\n  resource screen = exactViewport() as shape Screen\n",
        )
        .replace("      text picked\n", "      text `${screen.width}`\n");
    assert!(shares(&hinted));
    let looked_up = hinted
        .replace(
            "  state picked",
            "  resource prices = costs() as shape number[]\n  state picked",
        )
        .replace(
            "component App:",
            "source costs() -> number[]:\n  url \"https://shop.example/costs\"\ncomponent App:",
        )
        + "      for i in range(9) key=i:\n        text match prices.at(i) { case some(p) => `${p}`, case none => \"-\" }\n";
    assert!(!shares(&looked_up));
    // A visit that reads the reply is not one of many rows.
    let (head, page) = items
        .split_once("    main navigationKey=top(nav).url:\n")
        .unwrap();
    let page = page.replace("      ", "            ");
    assert!(!shares(&format!(
        "{head}    main navigationKey=top(nav).id.toString():
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          column navigationKey=visit.id.toString():
            text shelf.currency
            text shelf.unit
{page}"
    )));
}

#[test]
fn the_visit_that_presents_a_page_does_not_share_its_comparison() {
    let source = r#"routes nav:
  edit "/" Editor:
    meaning "/meaning" Meaning
type Shelf = { currency: string, unit: string, saved: string[] }
source load() -> Shelf:
  url "https://shop.example/shelf"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Editor:
  state draft = "First"
  action change(value: string):
    draft = value
  action show:
    nav = push(nav, path("meaning"))
  provide:
    draft
    change
  view:
    button draft press=show
component Meaning:
  inject:
    draft: string
    change: action(string)
  resource shelf = load() as shape Shelf else empty()
  action again:
    refresh shelf
  view:
    column:
      input value=draft input=change aria-label="Meaning"
      button "Again" press=again
      text shelf.currency
      text shelf.unit
"#;
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"}}"#;
    let (dir, result) = crate::tests::build_app(manifest, source, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let scripts: Vec<_> = std::fs::read_dir(dir.path().join("out/regions"))
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert!(scripts.iter().any(|script| script.contains("currency")));
    assert!(!scripts.iter().any(|script| script.contains("equalLists")));
}

#[test]
fn an_app_answer_calls_the_function_only_where_it_repeats_records() {
    let quote = "type Quote = { price: string }\n";
    // The timer is the last part of a page that is emitted, and here the only one that parses.
    let timer = "resource quote = load(\"a\") as shape Quote
  state total = 0
  task clock mount:
    every(200, tick)
  action tick:
    total = parseNumber(quote.price) ?? 0
  action again:
    refresh quote
  view:
    column:
      button \"Again\" press=again
      text total";
    let parsed = "resource quote = load(\"a\") as shape Quote
  action again:
    refresh quote
  view:
    column:
      button \"Again\" press=again
      text (parseNumber(quote.price) ?? 0)";
    let parsed_rows = "resource quotes = load(\"a\") as shape Quote[]
  action again:
    refresh quotes
  view:
    column:
      button \"Again\" press=again
      for quote in quotes key=quote.price:
        text (parseNumber(quote.price) ?? 0)";
    let mixed = "resource rows = one(\"a\") as shape Quote[]
  resource word = load(query) as shape string
  state query = \"a\"
  derive cheap = rows.filter(row => row.price.includes(query))
  action typed(value: string):
    query = value
  action again:
    refresh rows
  view:
    column:
      input value=query input=typed aria-label=\"Find\"
      button \"Again\" press=again
      text word
      for row in cheap key=row.price:
        text row.price";
    let one = "source one(kind: string) -> Quote[]:\n  url \"https://rows.example/{kind}\"\n";
    let price = r#"export const load = (kind: string) => ({price: "12.50"})"#;
    let prices = r#"export const load = (kind: string) => [{price: "12.50"}]"#;
    let word = "export const load = (kind: string) => kind";
    for (source, module, app, defined, called) in [
        ("", price, timer, false, false),
        ("", price, parsed, false, false),
        ("", prices, parsed_rows, true, true),
        (one, word, mixed, true, false),
    ] {
        let (_dir, request) =
            crate::regressions_tests::fixture(&format!("{quote}{source}component App:\n  {app}\n"));
        std::fs::write(request.app.join("app.ts"), module).unwrap();
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(html.contains("function $retain("), defined, "{app}");
        for (row, value) in [("row", "out"), ("cur", "val")] {
            let mut answer = format!("{row}.decode({value})");
            if called {
                answer = format!("$retain({row}.value,{answer})");
            }
            let answer = format!("{{{row}.value={answer}");
            assert!(html.contains(&answer), "{answer}: {app}");
        }
    }
}
