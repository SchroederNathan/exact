//! End-to-end wasm32 runtime tests for typed inherent-method `app.rs` (LLP 1279.000 D2):
//! records, string & tagged variant enums, declared defaults, shared `Table<Order>` / `Vec<Order>` /
//! direct-return structs, `State<T>`, `after_failure()`, zero-dep JSON rules, and Contract-type-change
//! cache invalidation.

use super::*;
use crate::Build;
use exact_op::Verdict;
use serde_json::json;
use std::fs;

#[test]
fn typed_sources_enums_tables_state_after_failure_and_json_rules_run_end_to_end() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("typed-app");
    let manifest = json!({
        "app": { "id": "dev.exact.typede2e", "name": "TypedE2E" },
        "grants": ["net.fetch http://api.test"]
    })
    .to_string();
    let contract = r#"enum Sort = *"featured" | "price-asc"
enum AltSort = "featured" | "price-asc"
enum Draft = Clean | Editing(noteId: string, text: string)
type Order = { unitPrice: number, quantity: number, active: bool, sort: Sort }
type Best = { total: number, matched: number }
type Note = { id: string, title: string, tag: option<string>, limit: number = 25, state: enum<"open", "closed"> = "open" }
type Envelope = { sort: Sort, alt: AltSort, draft: Draft, notes: Note[] }

component App:
  state cart: Order[] = [
    Order(unitPrice=12.5, quantity=2, active=true, sort="featured"),
    Order(unitPrice=4.0, quantity=5, active=true, sort="price-asc"),
  ]
  resource notes = notes() as shape Note[]
  resource summary = summarize(cart, 10) as shape Best
  resource listBack = listOrders() as shape Order[]
  resource env = roundTrip(Draft.Clean) as shape Envelope
  resource directScore = scoreViaTs() as shape number
  resource countVal = countCalls() as shape number
  resource recoveredVal = wasAfterFailure() as shape bool
  mutation added as shape Note
  mutation crashed as shape string
  mutation badJson as shape Note
  action add:
    send added = addNote("Milk")
  action boom:
    send crashed = crash()
  action tryBad:
    send badJson = parseBad("missing")
  view:
    text `${summary.total} ${directScore} ${countVal}`
"#;
    let app_rs = r#"#![deny(warnings)]
use exact_app::{http, Error, Rows, State, Table};
use exact_types::{AltSort, Best, Draft, Envelope, Note, Order, Sort};

const NOTES: &str = "http://api.test/notes";

exact_app::export!(App: notes, addNote, summarize, listOrders, roundTrip, countCalls, wasAfterFailure, crash, parseBad; best);

struct App {
    count: State<u32>,
    recovered: bool,
}

impl Default for App {
    fn default() -> Self {
        Self {
            count: State::new(0),
            recovered: exact_app::after_failure(),
        }
    }
}

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        http::get(NOTES).send().await?.json()
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        self.count.with_mut(|n| *n += 1);
        http::post(NOTES)
            .bearer("tok-123")
            .json(&title)
            .send()
            .await?
            .json()
    }

    async fn summarize(&self, orders: Table<Order>, min_price: f64) -> Result<Best, Error> {
        // Exercises `as_rows`, `to_vec`, `clone`, and `edit` on the same `Order` & `Best` types
        // used by the direct function `best`.
        let vec_copy = orders.to_vec();
        let cloned = orders.clone();
        let via_rows = best(cloned.as_rows(), min_price);
        let via_vec: f64 = vec_copy
            .iter()
            .filter(|o| o.active && o.unit_price >= min_price)
            .map(|o| o.unit_price * o.quantity)
            .sum();
        if (via_rows.total - via_vec).abs() > 1e-9 {
            return Err(Error::code("E_MISMATCH", "rows vs to_vec disagreed"));
        }
        Ok(via_rows)
    }

    async fn list_orders(&self) -> Result<Table<Order>, Error> {
        Ok(Table::from(vec![Order {
            unit_price: 9.5,
            quantity: 2.0,
            active: true,
            sort: Sort::PriceAsc,
        }]))
    }

    async fn round_trip(&self, draft: Draft) -> Result<Envelope, Error> {
        // Round-trip `Envelope` (string enum, alias, tagged variant enum, defaults) through HTTP JSON.
        let env = Envelope {
            sort: Sort::PriceAsc,
            alt: AltSort::Featured,
            draft,
            notes: vec![Note {
                id: "n1".into(),
                title: "first".into(),
                tag: Some("work".into()),
                limit: 10.0,
                state: "closed".into(),
            }],
        };
        http::post("http://api.test/echo-json")
            .json(&env)
            .send()
            .await?
            .json()
    }

    async fn count_calls(&self) -> Result<f64, Error> {
        let next = self.count.get() + 1;
        self.count.set(next);
        Ok(f64::from(next))
    }

    async fn was_after_failure(&self) -> Result<bool, Error> {
        Ok(self.recovered)
    }

    async fn crash(&self) -> Result<String, Error> {
        panic!("deliberate crash")
    }

    async fn parse_bad(&self, case: String) -> Result<Note, Error> {
        http::get(&format!("http://api.test/bad/{case}"))
            .send()
            .await?
            .json()
    }
}

fn best(orders: Rows<'_, Order>, min_price: f64) -> Best {
    let (mut total, mut matched) = (0.0, 0.0);
    for row in orders {
        if row.active() && row.unit_price() >= min_price {
            total += row.unit_price() * row.quantity();
            matched += 1.0;
        }
    }
    Best { total, matched }
}
"#;
    let app_ts = r#"import { best } from "exact:app";
import { table } from "exact:table";

export function scoreViaTs(): number {
    const out = best(
        table.Order([
            { unitPrice: 12.5, quantity: 2, active: true, sort: "featured" },
            { unitPrice: 4.0, quantity: 5, active: true, sort: "price-asc" },
        ]),
        10,
    );
    return out.total;
}
"#;
    write_app(&app, &manifest, contract, Some(app_rs), Some(app_ts));

    let out = temp.path().join("out");
    let env = crate::build(&Build {
        app: app.clone(),
        out: out.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(env.verdict, Verdict::Pass, "{env:?}");

    let assets = out.join("assets");
    // The module that joins `app.ts` and `app.rs`, and not `app.ts` alone.
    let entry = fs::read_dir(&assets)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("app.")
                && n.ends_with(".mjs")
                && fs::read_to_string(p).unwrap().contains("./app-rust.")
        })
        .unwrap();
    let wasm = fs::read_dir(&assets)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "wasm"))
        .unwrap();

    let script = format!(
        r#"
import {{ readFileSync }} from 'node:fs';
import {{ pathToFileURL }} from 'node:url';

const wasmBytes = readFileSync({wasm_path});
const seenHeaders = [];
let lastPostBody = null;

globalThis.fetch = async (input, init = {{}}) => {{
  const url = String(input);
  if (url.endsWith('.wasm')) {{
    return new Response(wasmBytes, {{ status: 200, headers: {{ 'Content-Type': 'application/wasm' }} }});
  }}
  const h = new Headers(init.headers);
  const body = init.body ? new TextDecoder().decode(init.body) : '';
  if (url === 'http://api.test/notes' && init.method === 'GET') {{
    // Exercises absent Option (`tag`), declared defaults (`limit=25`, `state="open"`),
    // duplicate keys (last wins), and unknown extra fields skipped & validated.
    return new Response(JSON.stringify([
      {{ id: '1', title: 'old', title: 'final', extra: {{ nested: [1, true, null] }} }},
    ]).replace('"title":"final"', '"title":"old","title":"final"'), {{ status: 200 }});
  }}
  if (url === 'http://api.test/notes' && init.method === 'POST') {{
    seenHeaders.push({{ auth: h.get('authorization'), ct: h.get('content-type') }});
    lastPostBody = body;
    return new Response(JSON.stringify({{ id: '2', title: JSON.parse(body), tag: null, limit: 5, state: 'closed' }}), {{ status: 201 }});
  }}
  if (url === 'http://api.test/echo-json') {{
    // Verify tagged variant enum accepts `"$"` NOT in first key position!
    const obj = JSON.parse(body);
    if (obj.draft && obj.draft['$'] === 'Editing') {{
      const reordered = JSON.stringify({{
        sort: obj.sort,
        alt: obj.alt,
        draft: {{ text: obj.draft.text, noteId: obj.draft.noteId, '$': 'Editing' }},
        notes: obj.notes,
      }});
      return new Response(reordered, {{ status: 200 }});
    }}
    // For Clean unit variant, test plain string `"Clean"` decode form too!
    const unitForm = JSON.stringify({{ ...obj, draft: 'Clean' }});
    return new Response(unitForm, {{ status: 200 }});
  }}
  if (url === 'http://api.test/bad/missing') {{
    return new Response('{{ "id": "1" }}', {{ status: 200 }});
  }}
  if (url === 'http://api.test/bad/overflow') {{
    return new Response('{{ "id": "1", "title": "ok", "skipped": 1e400 }}', {{ status: 200 }});
  }}
  if (url === 'http://api.test/bad/inline-enum') {{
    return new Response('{{ "id": "1", "title": "ok", "state": "archived" }}', {{ status: 200 }});
  }}
  if (url === 'http://api.test/bad/wrong-type') {{
    return new Response('{{ "id": "1", "title": 99 }}', {{ status: 200 }});
  }}
  throw new Error('unexpected fetch: ' + url);
}};

const mod = await import(pathToFileURL({entry_path}).href);
const assertEq = (got, want, label) => {{
  const a = JSON.stringify(got), b = JSON.stringify(want);
  if (a !== b) throw new Error(label + ': got ' + a + ', want ' + b);
}};

// 1. GET JSON with defaults + duplicate keys + unknown fields.
const notes = await mod.notes();
assertEq(notes, [{{ id: '1', title: 'final', tag: null, limit: 25, state: 'open' }}], 'notes');

// 2. POST with bearer + json body + reply json + State<u32> increment.
const added = await mod.addNote('Milk');
assertEq(added, {{ id: '2', title: 'Milk', tag: null, limit: 5, state: 'closed' }}, 'addNote');
assertEq(seenHeaders[0], {{ auth: 'Bearer tok-123', ct: 'application/json' }}, 'headers');
assertEq(lastPostBody, '"Milk"', 'post body');

// 3. State<u32> persisted across calls + after_failure() false before panic.
assertEq(await mod.countCalls(), 2, 'count after addNote + countCalls');
assertEq(await mod.wasAfterFailure(), false, 'after_failure before crash');

// 4. Shared Order/Best structs across Table<Order> (rows + to_vec + keep), Vec<Order>, and direct fn!
const sum = await mod.summarize([
  {{ unitPrice: 12.5, quantity: 2, active: true, sort: 'featured' }},
  {{ unitPrice: 4.0, quantity: 5, active: true, sort: 'price-asc' }},
  {{ unitPrice: 30.0, quantity: 1, active: false, sort: 'featured' }},
], 10);
assertEq(sum, {{ total: 25, matched: 1 }}, 'summarize');
assertEq(await mod.listOrders(), [{{ unitPrice: 9.5, quantity: 2, active: true, sort: 'price-asc' }}], 'listOrders');
assertEq(await mod.scoreViaTs(), 25, 'direct scoreViaTs');

// 5. String enums, alias, and tagged variant enums (unit + payload with reordered `"$"`).
const eClean = await mod.roundTrip({{ '$': 'Clean', Editing__noteId: '', Editing__text: '' }});
assertEq(eClean.sort, 'price-asc', 'sort');
assertEq(eClean.alt, 'featured', 'alt');
assertEq(eClean.draft['$'], 'Clean', 'draft Clean');
const eEdit = await mod.roundTrip({{ '$': 'Editing', Editing__noteId: '42', Editing__text: 'hello' }});
assertEq(eEdit.draft, {{ '$': 'Editing', Editing__noteId: '42', Editing__text: 'hello' }}, 'draft Editing');

// 6. JSON errors name the RFC 6901 path and map to E_JSON.
for (const [k, needle] of [
  ['missing', '/title'],
  ['overflow', 'finite'],
  ['inline-enum', '/state'],
  ['wrong-type', '/title'],
]) {{
  let err = null;
  try {{ await mod.parseBad(k); }} catch (e) {{ err = e; }}
  if (!err || err.code !== 'E_JSON' || !String(err.message).includes(needle)) {{
    throw new Error('bad/' + k + ': expected E_JSON containing ' + needle + ', got ' + JSON.stringify({{ code: err?.code, msg: err?.message }}));
  }}
}}

// 7. Panic resets State and flips after_failure() to true on the reopened instance.
await mod.crash().catch(() => {{}});
assertEq(await mod.wasAfterFailure(), true, 'after_failure after crash');
assertEq(await mod.countCalls(), 1, 'count reset after crash');

console.log('TYPED_E2E_OK');
"#,
        wasm_path = serde_json::to_string(&wasm.to_string_lossy().as_ref()).unwrap(),
        entry_path = serde_json::to_string(&entry.to_string_lossy().as_ref()).unwrap(),
    );
    let output = crate::tests::run_js(&script);
    assert_eq!(String::from_utf8_lossy(&output).trim(), "TYPED_E2E_OK");
}

#[test]
fn editing_contract_type_rebuilds_app_rs_and_reports_type_error_in_dev_session() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let contract_v1 = r#"type Note = { id: string, title: string }
component App:
  resource note = firstNote() as shape Note
  view:
    text note.title
"#;
    let app_rs = r#"use exact_app::Error;
use exact_types::Note;

#[derive(Default)]
struct Notes;
exact_app::export!(Notes: firstNote);

impl Notes {
    async fn first_note(&self) -> Result<Note, Error> {
        Ok(Note { id: "1".into(), title: "hello".into() })
    }
}
"#;
    write_app(&app, SIMPLE_MANIFEST, contract_v1, Some(app_rs), None);
    let mut session = crate::DevSession::default();
    let build = |session: &mut crate::DevSession, name: &str| {
        crate::build_dev(
            &Build {
                app: app.clone(),
                out: temp.path().join(name),
                development: true,
                fragment: None,
            },
            session,
        )
    };

    // Initial build compiles app.rs once.
    let b1 = build(&mut session, "b1");
    assert_eq!(b1.verdict, Verdict::Pass, "{b1:?}");
    assert_eq!(session.app_code_builds(), 1);

    // View-only edit of app.contract preserves the app.rs wasm cache.
    fs::write(
        app.join("app.contract"),
        contract_v1.replace("text note.title", "text `Title: ${note.title}`"),
    )
    .unwrap();
    let b2 = build(&mut session, "b2");
    assert_eq!(b2.verdict, Verdict::Pass, "{b2:?}");
    assert_eq!(session.app_code_builds(), 1);

    // Changing `title: string` -> `title: number` in app.contract invalidates cache, rebuilds
    // app.rs, and surfaces the rustc type mismatch naming `f64` and `String`.
    fs::write(
        app.join("app.contract"),
        r#"type Note = { id: string, title: number }
component App:
  resource note = firstNote() as shape Note
  view:
    text `${note.title}`
"#,
    )
    .unwrap();
    let b3 = build(&mut session, "b3");
    assert_eq!(b3.verdict, Verdict::Findings, "type change must fail build");
    assert_eq!(b3.findings[0].id, crate::diagnostic::APP_CODE.name);
    let msg = &b3.findings[0].message;
    assert!(
        msg.contains("app.rs") && msg.contains("f64"),
        "expected rustc type error in app.rs:\n{msg}"
    );
}
