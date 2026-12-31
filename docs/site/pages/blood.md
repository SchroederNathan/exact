# Write app logic in Blood

An app's `app.blood` holds Blood 0.0.28 functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.blood` to machine code on macOS, iOS, watchOS, widgets, Linux, and Windows, and to freestanding WebAssembly on the web. An app with `app.blood` and no `app.ts` contains no JavaScript engine.

Use it when you want Blood's algebraic effects (`needs { exact.Host }`), checked failure rows (`fails { exact.Error }`), ownership and bounds checking, and fast native or WebAssembly binaries for your app logic. An app can combine `app.blood` with `app.ts` and other compiled languages; each source or direct function lives in one file.

`app.blood` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.blood` in a new folder called `trips`.

```json app.json
{
  "name": "Trips",
  "app": { "id": "com.example.trips", "name": "Trips" }
}
```

```contract app.contract
type Trip = {
  name: string,
  km: number,
  minutes: number,
}

type Summary = {
  count: number,
  km: number,
  fastest: string,
}

type Saved = {
  name: string,
}

component App:
  state least = 0
  state draft = ""
  resource trips = trips() as shape Trip[] else empty()
  resource summary = summarize(trips, least) as shape Summary
  mutation saved as shape Saved refreshes trips
  derive saveCode = match failure(saved) { case some(f) => f.code, case none => "" }
  action edit(v: string):
    draft = v
  action save:
    send saved = addTrip(draft, 12)
  action onlyLong:
    least = 10
  view:
    column gap=8 padding=16:
      text `Trips: ${summary.count}, ${summary.km} km, fastest: ${summary.fastest}` testId="summary"
      button "Only long trips" press=onlyLong testId="long"
      input value=draft input=edit aria-label="Name" placeholder="Name" testId="draft"
      button "Add 12 km" press=save testId="save"
      if saveCode != "":
        text `Not saved: ${saveCode}` role="status" testId="save-code"
```

```blood app.blood
namespace app

pub const EXACT_SOURCES: str = "trips, summarize, addTrip"

pub struct App {
    pub added: Vec<exact_types.Trip>
}

pub fn app_init() -> App {
    App { added: [] }
}

pub fn trips(mut app: App, call: exact.Call) needs { exact.Host } {
    let b = exact_types.TripBuilder_new()
    try {
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Harbor", km: 4.0, minutes: 14.0 })?
        exact_types.TripBuilder_push(mut b, exact_types.Trip { name: "Forest", km: 18.0, minutes: 52.0 })?
        let i: u64 = 0
        while i < app.added.len() {
            let t = app.added[i]
            exact_types.TripBuilder_push(mut b, exact_types.Trip { name: t.name.clone(), km: t.km, minutes: t.minutes })?
            i = i + 1
        }
    } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let tbl = try { exact_types.TripBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_trips(call, tbl)
    exact_types.TripTable_release(tbl)
}

pub fn summarize(mut app: App, call: exact.Call, table: exact_types.TripTable, least: f64) needs { exact.Host } {
    let rows = try { exact_types.TripTable_open(table)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let count: f64 = 0.0
    let km: f64 = 0.0
    let best: f64 = 0.0
    let fastest = "none"
    let n = exact_types.TripRows_len(rows)
    let i: u32 = 0
    while i < n {
        let d = exact_types.TripRows_km(rows, i)
        if d >= least {
            count = count + 1.0
            km = km + d
            let speed = d / exact_types.TripRows_minutes(rows, i)
            if speed > best {
                best = speed
                fastest = exact_types.TripRows_name(rows, i)
            }
        }
        i = i + 1
    }
    exact_types.answer_summarize(call, exact_types.Summary { count: count, km: km, fastest: fastest })
}

pub fn addTrip(mut app: App, call: exact.Call, name: str, km: f64) needs { exact.Host } {
    let clean = name.trim()
    if clean.is_empty() {
        exact.fail(call, "E_EMPTY", "A name is required")
        return
    }
    app.added.push(exact_types.Trip { name: clean.clone(), km: km, minutes: 30.0 })
    exact_types.answer_addTrip(call, exact_types.Saved { name: clean })
}
```

You need Blood `0.0.28` on `PATH` or pointed to by `EXACT_BLOOD` (Exact checks the version and refuses mismatches without downloading a compiler), `wasm-ld` (`lld`) for web builds, a C compiler for your target host, and a clone of the Exact repository. After [building the CLI](start.md), run:

```sh
EXACT_BLOOD=/path/to/blood target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.blood`, the app restarts with the new code on the same screen.

Add `app.test.contract` and run `target/debug/exact test ../trips` or `target/debug/exact test web ../trips`:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

- The `exact` namespace provides `exact.Host`, `exact.Call`, and HTTP helpers. The `exact_types` namespace holds the records, enums, zero-copy IBSL v1 tables and builders, strict JSON codecs, and `answer_<source>` functions generated from `app.contract`.
- `pub const EXACT_SOURCES: str = "trips, summarize, addTrip"` starts in column 1 and names each source as Contract spells it.
- `exact check` runs `blood check` against the generated `exact_types` and `exact_entry` modules.

## Match the types

| Contract | Blood |
| --- | --- |
| `string` | `str` |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `()` (omitted in `answer_<source>(call)`) |
| `T?` | `Option<T>` (`.None` / `.Some(v)`) |
| `type Trip = { .. }` | `pub struct Trip` in `exact_types` |
| `enum Size = Small \| Large` | `pub enum Size { Small, Large }` |
| `enum Draft = Clean \| Editing(text: string)` | `pub enum Draft` with payload variants |
| `T[]` (flat record) | `exact_types.<Record>Table` as both parameter and result (zero-copy IBSL v1) |
| `T[]` (other element) | `Vec<T>` |

### Tables and release semantics

Blood 0.0.28 runs single-threaded turns inside `App` without custom destructors on table handles.

- `exact_types.<Record>Table` parameters passed into a source or direct function are borrowed for that call and released automatically when the call returns.
- Call `exact_types.<Record>Table_retain(table)` to keep a table past a call (for example, in a field of `App`), and call `exact_types.<Record>Table_release(table)` when you replace or no longer need it.
- `exact_types.<Record>Builder_new()`, `<Record>Builder_push(mut b, row)`, and `<Record>Builder_finish(b)` build a `<Record>Table` of any size on native hosts (up to 16 MiB on the web) with zero copy on native handoff. After `exact_types.answer_<source>(call, tbl)`, call `exact_types.<Record>Table_release(tbl)` (in a direct function, return `tbl` to hand ownership to Exact). Passing a received table directly to `answer_<source>(call, table)` hands the handle back without a copy.
- Every live table and unfinished builder is tracked by generational handle inside the active runtime or direct-call scope. Releasing a handle twice is a safe no-op, reading a stale handle fails with `exact.Error`, and dropping a call, tripping a runtime trap, or closing the library automatically releases every remaining table and builder with no leaks or double-frees.

## Keep values between calls

Blood has no mutable globals. Keep all per-session state inside `pub struct App` returned by `pub fn app_init() -> App`. Exact stores one `App` per open session through `std.hot.try_box_new_shared` and drops it automatically when the session closes or the person signs out.

## Send a request

List each server under `grants` in `app.json`. Blood uses explicit state in `App`, the `exact.Host` effect, and tagged callbacks (`pub fn on_http` and optional `pub fn on_drop`):

```blood
const TAG_NOTES: u64 = 1

pub fn notes(mut app: App, call: exact.Call) needs { exact.Host } {
    exact.http_send(exact.http_get(NOTES_URL), call, TAG_NOTES, 0)
}

pub fn on_http(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.HttpReply) needs { exact.Host } {
    let _ = ctx
    if !reply.ok {
        exact.fail(call, "E_HTTP", exact.reply_error(reply))
        return
    }
    if tag == TAG_NOTES {
        try {
            let items = exact_types.Note_list_from_json(exact.reply_body(reply))?
            let tbl = exact_types.NoteTable_from_vec(items)?
            exact_types.answer_notes(call, tbl)
            exact_types.NoteTable_release(tbl)
        } catch {
            e => exact.fail(call, e.code, e.message),
        }
    }
}
```

- `exact.http_get`, `http_post`, `http_put`, `http_patch`, `http_del`, and `http_request(method, url)` compose with `http_header`, `http_bearer`, `http_body`, `http_json_bytes`, `http_timeout_ms`, and `http_no_timeout`.
- `exact.http_send(req, call, tag, ctx)` ties a request to `call` and cancels it if `call` is dropped; `exact.http_spawn(req, call, tag, ctx)` starts session-owned background work (`EXACT_SESSION`).
- `exact_types.<Record>_from_json`, `<Record>_to_json`, `<Record>_list_from_json`, and `<Record>_list_to_json` enforce strict RFC 8259 JSON with Contract defaults, duplicate-key refusal, and RFC 6901 error paths.

## Runtime traps

A failed `assert` or bounds trap in Blood ends only the library on native hosts (via Blood's framed export trap status) and traps and restarts the WebAssembly instance on the web, without bringing down the host process.

## Sibling files, libraries, and flags

Put sibling `.blood` files beside `app.blood` (in their own namespace, such as `namespace helper`) and call them directly (`helper.compute(...)`). Configure additional `.blood` or `.c` files, include directories, libraries, and C flags under `"code.blood"` in `app.json`.

## Call Blood from TypeScript

Export synchronous direct functions with `pub const EXACT_DIRECT: str = "total"`. They accept `f64`, `bool`, `str`, `exact_types.<Record>Rows`, and `exact_types.<Record>Table`, and return `f64`, `bool`, `exact_types.<Record>Table`, or a flat record (optionally with `fails { exact.Error }`). Returning `exact_types.<Record>Table` hands the table to Exact without copying on native hosts (`drop_view`):

```blood app.blood
namespace app

pub const EXACT_DIRECT: str = "total"

pub fn total(orders: exact_types.OrderRows, least: f64) -> exact_types.Total needs { exact.Host } {
    let amount: f64 = 0.0
    let count: f64 = 0.0
    let n = exact_types.OrderRows_len(orders)
    let i: u32 = 0
    while i < n {
        let p = exact_types.OrderRows_price(orders, i)
        if p >= least {
            amount = amount + p * exact_types.OrderRows_quantity(orders, i)
            count = count + 1.0
        }
        i = i + 1
    }
    exact_types.Total { amount: amount, orders: count }
}
```

Failing with `exact.Error` or trapping in a direct function throws a JavaScript error in `app.ts`.

## Where it runs

| Host | `app.blood` |
| --- | --- |
| Mac, iPhone, Apple Watch, widgets, Linux, Windows, web | Yes (Windows requires LLVM `clang.exe` via `BLOOD_CC` or `PATH`) |
| Android | Refused (Blood 0.0.28 does not support Android targets) |
| `exact test`, `exact test web` | Yes |
