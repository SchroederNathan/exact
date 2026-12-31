# Write app logic in C++

An app's `app.cpp` holds C++20 coroutines and direct functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.cpp` to machine code on macOS, iOS, watchOS, widgets, Android, Linux, and Windows, and to WebAssembly on the web. An app with `app.cpp` and no `app.ts` contains no JavaScript engine.

Use it when you want C++20 coroutines (`co_await`), RAII resource lifetimes, or existing C++ libraries. An app can combine `app.cpp` with `app.ts` and other compiled languages; each source or direct function lives in one file.

`app.cpp` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.cpp` in a new folder called `trips`.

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

```cpp app.cpp
#include "exact_types.hpp"

struct App {
    std::vector<Trip> added;

    exact::Task<exact::Table<Trip>> trips() {
        exact::TableBuilder<Trip> b(2u + added.size());
        b.push(Trip{ "Harbor", 4.0, 14.0 });
        b.push(Trip{ "Forest", 18.0, 52.0 });
        for (const auto &t : added) b.push(t);
        co_return co_await b.finish();
    }

    exact::Task<Summary> summarize(exact::Table<Trip> trips, double least) {
        co_return trips.rows([least](exact::Rows<Trip> rows) {
            Summary out{ 0.0, 0.0, "none" };
            double best = 0.0;
            for (auto trip : rows) {
                if (trip.km() < least) continue;
                out.count += 1.0;
                out.km += trip.km();
                double speed = trip.km() / trip.minutes();
                if (speed > best) {
                    best = speed;
                    out.fastest = std::string(trip.name());
                }
            }
            return out;
        });
    }

    exact::Task<Saved> addTrip(std::string name, double km) {
        std::string clean = exact::detail::trim_copy(name);
        if (clean.empty()) {
            co_return exact::Error::code("E_EMPTY", "A name is required");
        }
        added.push_back(Trip{ clean, km, 30.0 });
        co_return Saved{ clean };
    }
};

EXACT_EXPORT(App, trips, summarize, addTrip);
```

You need a C++20 compiler (`clang++`, installed with Xcode Command Line Tools on macOS or LLVM for WebAssembly) and a clone of the Exact repository. After [building the CLI](start.md), run:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.cpp`, the app restarts with the new code on the same screen.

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

- `exact_types.hpp` is generated from `app.contract` and includes the header-only `exact_app.hpp` package.
- `EXACT_EXPORT(App, trips, summarize, addTrip);` starts in column 1, once in the file, and names each source as Contract spells it.
- Each source is a C++20 coroutine returning `exact::Task<T>` on your `App` struct.
- `exact check` syntax-checks and type-checks `app.cpp` against `exact_types.hpp`.

## Match the types

| Contract | C++20 |
| --- | --- |
| `string` | `std::string` (`std::string_view` in direct parameters and row views) |
| `number` | `double` |
| `bool` | `bool` |
| `unit` | `exact::Unit` |
| `T?` | `std::optional<T>` |
| `type Trip = { .. }` | `struct Trip`, with Contract field names and defaults |
| `enum Size = Small \| Large` | `enum class Size : uint32_t { Small, Large }` |
| `enum Draft = Clean \| Editing(text: string)` | `struct Draft` wrapping `std::variant<Draft::Clean, Draft::Editing>` |
| `T[]` (flat record) | `exact::Table<T>` as both parameter and result (zero-copy IBSL v1) |
| `T[]` (other element) | `std::vector<T>` |

`exact::Table<T>` is copyable, movable, RAII, and thread-safe. It opens zero-copy rows through `trips.rows([](exact::Rows<T> rows) { .. })` or copies them with `trips.to_vec()`. Keeping a table across `co_await`, storing it on `App`, or moving a copy onto a `std::thread` needs no extra call: Exact keeps the table automatically while any copy is alive and releases it when the last copy is destroyed (closing the runtime waits for background threads to release copies). Returning an `exact::Table<T>` from a source or direct function transfers it without a copy on native hosts, and returning a received table passes the handle through unchanged. Build a table of any size on native hosts (up to 16 MiB on the web) with `exact::TableBuilder<T>`.

## Keep values between calls

Your `App` struct is constructed when the library opens and destroyed when the session closes or the person signs out of an Exact-managed account. Calls interleave on one thread at `co_await` points, so member fields need no mutex. Do not store per-account state in globals or `static` locals, which outlive sign-out.

## Send a request

List each server under `grants` in `app.json`. Use `co_await exact::http::get(..).send()`:

```cpp
exact::Task<exact::Table<Note>> notes() {
    auto reply = co_await exact::http::get(NOTES).send();
    auto list = co_await reply.json<std::vector<Note>>();
    exact::TableBuilder<Note> b(list.size());
    for (const auto &n : list) b.push(n);
    auto tbl = b.finish();
    if (!tbl) co_return tbl.error();
    co_return std::move(*tbl);
}

exact::Task<Note> addNote(std::string title) {
    auto reply = co_await exact::http::post(NOTES).json(title).send();
    if (reply.status != 201) {
        co_return exact::Error::code("E_NOTE", "The server said " + std::to_string(reply.status));
    }
    co_return co_await reply.json<Note>();
}
```

- `http::get`, `post`, `put`, `patch`, `del`, and `request(method, url)` build requests with `.header(k, v)`, `.bearer(token)`, `.body(bytes)`, `.json(value)`, `.timeout_ms(ms)`, and `.no_timeout()`.
- `.send()` unwraps `exact::http::Reply` and short-circuits network errors (`E_NETWORK`); `.try_send()` returns `exact::Result<exact::http::Reply>`.
- `co_await reply.json<T>()` decodes strict RFC 8259 JSON with Contract field names, defaults, and RFC 6901 error paths (`E_JSON`); `reply.try_json<T>()` returns `exact::Result<T>`.

### Do several things at once

- `auto [user, orders] = co_await exact::join(load_user(), load_orders());`
- `auto replies = co_await exact::join_all(std::move(tasks));` runs any number of coroutines concurrently and returns their results in order.
- `exact::spawn(background_task(state_ptr));` starts session-owned work that outlives the calling source and stops cleanly when the library closes. Pass state as coroutine parameters rather than capturing in a temporary lambda coroutine.

When a caller drops a waiting call, Exact destroys its coroutine frame immediately, running destructors of all local RAII guards and cancelling its in-flight requests.

## Report a failure and exceptions

Return a domain error with `co_return exact::Error::code("E_EMPTY", "A name is required");`.

No C++ exception crosses the C interface. On native hosts, an uncaught exception ends the library like a Rust panic: in-flight calls fail (`E_UNKNOWN` if a write was sent), and the next call opens a fresh `App` where `exact::after_failure()` returns `true`. On the web, `app.cpp` compiles with `-fno-exceptions`; traps restart the WebAssembly instance cleanly.

C++ can damage memory in ordinary code, and that damage can reach the whole app.

## Sibling files, libraries, and flags

Configure additional C++ sources, header directories, libraries, and compiler flags under `"code.cpp"` in `app.json`:

```json app.json
{
  "code": {
    "cpp": {
      "sources": ["pricing.cpp"],
      "includes": ["include"],
      "libraries": ["lib/libcalc.a", "Accelerate.framework"],
      "flags": ["-O3", "-DFOO=1"],
      "ios": { "flags": ["-DTARGET_IOS=1"] }
    }
  }
}
```

Host keys (`macos`, `ios`, `watchos`, `android`, `linux`, `windows`, `web`) append to the top-level lists for that host.

## Call C++ from TypeScript

Export synchronous direct functions with `EXACT_EXPORT_DIRECT(total);`. They accept `double`, `bool`, `std::string_view`, `exact::Rows<Record>`, and `exact::Table<Record>`, and return `double`, `bool`, `exact::Table<Record>`, a flat record, or `exact::Result<T>`. Returning `exact::Table<Record>` hands the table to Exact without copying on native hosts (`drop_view`):

```cpp app.cpp
#include "exact_types.hpp"

static Total total(exact::Rows<Order> orders, double least) {
    Total out{ 0.0, 0.0 };
    for (auto order : orders) {
        if (order.price() >= least) {
            out.amount += order.price() * order.quantity();
            out.orders += 1.0;
        }
    }
    return out;
}

EXACT_EXPORT_DIRECT(total);
```

Uncaught exceptions in a direct function are caught at the boundary and thrown as JavaScript errors in `app.ts`.

## Where it runs

| Host | `app.cpp` |
| --- | --- |
| Mac, iPhone, Apple Watch, widgets, Android, Linux, Windows, web | Yes |
| `exact test`, `exact test web` | Yes |
