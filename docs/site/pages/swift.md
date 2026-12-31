# Write app logic in Swift

An app's `app.swift` holds Swift `async` methods and synchronous direct functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.swift` to machine code on macOS 14.0+, iOS 16.0+, watchOS 26.0+, and Apple widgets (iPhone, Apple Watch, and Mac), and runs it natively in `exact test` on a Mac. An app with `app.swift` and no `app.ts` contains no JavaScript engine.

Use it when you want Swift's concurrency, Swift packages, or Apple system frameworks such as `CryptoKit`, `Accelerate`, `CoreML`, `HealthKit`, or `UIKit`. An app can combine `app.swift` with `app.ts` and other compiled languages such as [`app.rs`](rust.md), [`app.c`](c.md), [`app.cpp`](cpp.md), [`app.zig`](zig.md), [`app.lsr`](laser-s.md), [`app.blood`](blood.md), and [`app.kt`](kotlin.md); each source or direct function lives in one file.

`app.swift` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.swift` in a new folder called `trips`.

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

```swift app.swift
import ExactApp
import ExactTypes

final class App {
  var added: [Trip] = []

  func trips() throws -> Table<Trip> {
    var builder = TableBuilder<Trip>(capacity: 2 + added.count)
    try builder.push(Trip(name: "Harbor", km: 4.0, minutes: 14.0))
    try builder.push(Trip(name: "Forest", km: 18.0, minutes: 52.0))
    for trip in added {
      try builder.push(trip)
    }
    return builder.finish()
  }

  func summarize(_ trips: Table<Trip>, _ least: Double) -> Summary {
    var count = 0.0
    var km = 0.0
    var fastest = "none"
    var best = 0.0
    for trip in trips {
      if trip.km < least { continue }
      count += 1.0
      km += trip.km
      let speed = trip.km / trip.minutes
      if speed > best {
        best = speed
        fastest = trip.name
      }
    }
    return Summary(count: count, km: km, fastest: fastest)
  }

  func addTrip(_ name: String, _ km: Double) throws -> Saved {
    let trimmed = String(
      name.drop(while: { $0.isWhitespace }).reversed().drop(while: { $0.isWhitespace }).reversed()
    )
    if trimmed.isEmpty {
      throw ExactError.code("E_EMPTY", "A name is required")
    }
    added.append(Trip(name: trimmed, km: km, minutes: 30.0))
    return Saved(name: trimmed)
  }
}

let exactApp = exactExport(App.self, "trips", "summarize", "addTrip")
```

You need Xcode (Swift 6) on a Mac and a clone of the Exact repository. After [building the CLI](start.md), run this from the clone with the path of your folder:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.swift`, the app restarts with the new code and stays on the same screen.

To test the app, add this file and run `target/debug/exact test ../trips`:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

A test answers the requests of `app.swift` as it does those of `app.ts`. See [Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code).

- The `let exactApp = exactExport(...)` line starts in column 1, once in the file, and names the class and each source as Contract spells it.
- Methods can be synchronous or `async`, throwing or non-throwing.
- `ExactTypes` holds a Swift type for every record, string enum, and tagged enum in your Contract. Exact generates this module on every build from the same shared IR used by Rust, C, C++, Zig, Laser S, Blood, and Kotlin.
- `exact check` compiles `app.swift` too (pass `exact check ios` to type-check against the iOS SDK). If a signature differs from Contract, the compiler error points at your method.

## Match the types

| Contract | Swift |
| --- | --- |
| `string` | `String` |
| `number` | `Double` |
| `bool` | `Bool` |
| `unit` | `Void` |
| `T?` | `T?` |
| `type Trip = { .. }` | `struct Trip` with fields in Contract's order |
| `enum Size = "small" \| "large"` | `enum Size: String` |
| `enum Draft = Clean \| Editing(text: string)` | `enum Draft { case clean; case editing(text: String) }` |
| `T[]` | `Table<T>` if `T` is a flat record of numbers, booleans, and strings, otherwise `[T]` |

A `Table<T>` shares rows with Exact without a copy. Iterate it with `for row in trips`, index with `trips[0]`, or copy rows with `trips.toArray()`. Build a table on any thread with `TableBuilder<T>(capacity:)` and `finish()`. Edit an existing table with `var editor = trips.edit(); try editor.set(0, row); editor.finish()`, which mutates in place when this library holds the only reference.

You can keep a `Table<T>` across an `await`, in a property of your `App` class, or read it on another thread. Passing a received `Table<T>` straight back returns its handle without copying any bytes. A table holds up to 4 GiB, limited only by IBSL v1's 32-bit offsets and device memory.

## Keep values between calls

Your `App` class lives as long as the app runs, or until the person signs out of an account that Exact manages. Store state in ordinary properties of the class. All turns run on Exact's single turn thread and interleave only at `await` points, so instance properties need no lock.

Do not store app state in `static` properties or file-level globals, because they outlive a sign-out. Conform your class to `ClosableApp` if you need a `close()` hook to stop background threads when Exact closes the opening.

To keep data between launches, send it to your server, or use a [collection](data.md) in an app without compiled app code.

## Send a request

List each server under `grants` in `app.json`. This app reads notes and adds one:

```json app.json
{
  "name": "Notes",
  "app": { "id": "com.example.notes", "name": "Notes" },
  "grants": ["net.fetch http://127.0.0.1:4801"]
}
```

```contract app.contract
type Note = {
  id: string,
  title: string,
  stars: number = 0,
  tag: string?,
}

component App:
  state draft = ""
  resource notes = notes() as shape Note[] else empty()
  mutation added as shape Note refreshes notes
  derive problem = match failure(added) { case some(f) => f.message, case none => "" }
  action edit(v: string):
    draft = v
  action add:
    send added = addNote(draft)
  view:
    scroll width="100%" height="100%":
      column gap=8 padding=16:
        for note in notes key=note.id:
          text note.title
        input value=draft input=edit aria-label="Title" placeholder="Title"
        button "Add" press=add
        if problem != "":
          text problem role="status"
```

```swift app.swift
import ExactApp
import ExactTypes

private let notesURL = "http://127.0.0.1:4801/notes"

final class App {
  func notes() async throws -> Table<Note> {
    try await HTTP.get(notesURL).send().json()
  }

  func addNote(_ title: String) async throws -> Note {
    let reply = try await HTTP.post(notesURL).json(title).send()
    if reply.status != 201 {
      throw ExactError.code("E_NOTE", "The server said \(reply.status)")
    }
    return try reply.json()
  }
}

let exactApp = exactExport(App.self, "notes", "addNote")
```

- `HTTP.get`, `HTTP.post`, `HTTP.put`, `HTTP.patch`, and `HTTP.delete` start a request, and `HTTP.request(method, url)` takes any method. Chain `.header(name, value)`, `.bearer(token)`, `.body(...)`, `.json(value)`, `.timeout(milliseconds:)`, or `.noTimeout()`.
- A `HTTP.Reply` has `status`, `headers`, `header(name)`, `body`, `text()`, and `json()`. Status codes such as 404 are replies, not errors.
- `reply.json()` and `request.json(value)` encode and decode generated `ExactTypes` and `Table<T>` without `Codable` or Foundation. Unknown fields are skipped, Contract defaults apply, and mismatches throw `E_JSON` with an RFC 6901 pointer path (such as `/items/1/title`).
- Requests outside `grants` fail with `E_NETWORK`. Plain HTTP rules, local-network grants, and idle timeouts follow the same rules as [`app.rs`](rust.md#send-a-request).

### Do several things at once

While one method awaits a reply, other calls proceed without waiting. Use Swift structured concurrency (`async let` or `withThrowingTaskGroup`) to run any number of requests in flight at once, and `ExactApp.spawn` for session-owned background work that outlives the calling source and ends when the library closes:

```swift
let replies: [HTTP.Reply] = try await withThrowingTaskGroup(of: (Int, HTTP.Reply).self) { group in
  for (index, id) in ids.enumerated() {
    group.addTask {
      (index, try await HTTP.get("\(api)/items/\(id)").send())
    }
  }
  var ordered = Array<HTTP.Reply?>(repeating: nil, count: ids.count)
  for try await (index, reply) in group {
    ordered[index] = reply
  }
  return ordered.compactMap { $0 }
}

try ExactApp.spawn {
  _ = try? await HTTP.post(logURL).body("opened").send()
}
```

## Report a failure

Throw `ExactError.code("E_EMPTY", "A name is required")`. Contract reads both parts with `failure(..)`. Any other `Error` thrown by a source fails that turn and closes the library so the next call opens a fresh `App`, where `ExactApp.afterFailure()` returns `true`.

A Swift trap (failed precondition, force-unwrap of `nil`, out-of-bounds index, arithmetic overflow) terminates the process and cannot be caught across the C interface. Check bounds and optionals explicitly and throw `ExactError` for recoverable errors.

If a call had already sent a write before a library failure, Exact reports `E_UNKNOWN` and never resends the write automatically.

## Sibling files, Swift packages, and system frameworks

Place helper `.swift` files beside `app.swift`; Exact compiles them into the same module automatically (excluding `Package.swift`), or list explicit relative paths under `code.swift.sources` in `app.json`.

To use Swift packages, add either a standard `Package.swift` beside `app.swift` or a `code.swift.packages` list in `app.json`:

```json app.json
{
  "name": "Analyzer",
  "app": { "id": "com.example.analyzer", "name": "Analyzer" },
  "code": {
    "swift": {
      "packages": [
        { "path": "../MyKit", "products": ["MyKit"] },
        { "url": "https://github.com/apple/swift-numerics", "from": "1.0.0", "products": ["Numerics"] }
      ],
      "frameworks": ["Accelerate", "CryptoKit"],
      "ios": {
        "frameworks": ["CoreML", "HealthKit"],
        "infoPlist": {
          "NSHealthShareUsageDescription": "Read workout distance to summarize trips."
        },
        "entitlements": {
          "com.apple.developer.healthkit": true
        }
      },
      "macos": {
        "entitlements": {
          "com.apple.security.network.client": true
        }
      }
    }
  }
}
```

- `exact check` and `exact dev` resolve packages and write `Package.resolved` beside `app.swift`. Commit `Package.resolved`; `--release` builds refuse to run without it.
- System frameworks listed in `code.swift.frameworks` (plus optional `libraries` and `flags`, with optional `ios`, `macos`, and `watchos` overrides) link into the app and into hostless `exact test`.
- `code.swift.infoPlist` and `code.swift.entitlements` (top-level or under `ios` / `macos`) merge into the app's `Info.plist` and code-signing entitlements on iOS and macOS, while preserving Exact's required keys.
- You can `import UIKit`, `import SwiftUI`, `import CoreML`, `import HealthKit`, `import CryptoKit`, `import Accelerate`, or any other Apple SDK framework directly in `app.swift`. Presenting native `SwiftUI` or `UIKit` views from `app.swift` waits for platform window and view-controller handles (step 5c).

## Use threads and the system

`app.swift` is ordinary native Swift code. It can call Apple frameworks, open sockets, or run CPU work on background threads (`DispatchQueue.global()` or `Thread`), calling `try ExactApp.waker().wake()` to notify Exact when off-thread work completes. `grants` cover requests sent through Exact (`HTTP.get`, etc.) and do not confine native code directly.

## Call Swift from TypeScript

`app.ts` can call a synchronous top-level Swift function directly with zero-copy tables. List the function after `direct:` in `exactExport`:

```json app.json
{
  "name": "Orders",
  "app": { "id": "com.example.orders", "name": "Orders" }
}
```

```contract app.contract
type Order = {
  price: number,
  quantity: number,
}

type Total = {
  amount: number,
  orders: number,
}

component App:
  resource report = report(5) as shape string
  view:
    column padding=16:
      text report testId="report"
```

```swift app.swift
import ExactApp
import ExactTypes

func total(_ orders: Rows<Order>, _ least: Double) -> Total {
  var amount = 0.0
  var count = 0.0
  for order in orders {
    if order.price >= least {
      amount += order.price * order.quantity
      count += 1.0
    }
  }
  return Total(amount: amount, orders: count)
}

let exactApp = exactExport(direct: "total")
```

```ts app.ts
import { total } from "exact:app";
import { table } from "exact:table";

const orders = table.Order([
  { price: 4, quantity: 10 },
  { price: 12.5, quantity: 2 },
  { price: 30, quantity: 1 },
]);

export function report(least: number): string {
  const { amount, orders: count } = total(orders, least);
  return `${count} orders, ${amount}`;
}
```

To export both sources and direct functions from one file, write `let exactApp = exactExport(App.self, "trips", "addTrip", direct: "total")`. Direct functions take numbers, booleans, strings, `Rows<T>`, or `Table<T>`, and return a number, boolean, flat record, or `Table<T>`. Throw `DirectError(code)` to report a non-zero error code to TypeScript.

## Minimum system versions

`app.swift` requires **macOS 14.0+**, **iOS 16.0+**, or **watchOS 26.0+**.

- On **macOS 15+ and iOS 18+**, Exact runs every call on a custom `TaskExecutor` pinned to Exact's turn thread, so structured child tasks stay on the turn thread without touching the global pool.
- On **macOS 14 and iOS 16–17**, `TaskExecutor` does not exist in the OS Swift runtime, so Exact automatically falls back to a `SerialExecutor`-backed `TurnActor` using `assumeIsolated` (introduced in Swift 5.9 / macOS 14 / iOS 17 and back-deployed through the Xcode Swift runtime to iOS 16).
- Lowering below macOS 14 / iOS 16 is not supported because the custom `SerialExecutor` enqueue hooks (`UnownedJob` / `ExecutorJob`) required for deterministic turn draining were added in Swift 5.9.

## Where it runs

| Host | `app.swift` | Notes |
| --- | --- | --- |
| macOS 14.0+, iOS 16.0+, watchOS 26.0+, Apple widgets | Yes | Requires Xcode (Swift 6) on a Mac |
| `exact test` (hostless on macOS) | Yes | Builds and loads `app.swift` natively |
| Android | Gap (2026-12-31) | Official Swift 6.4.4 Android SDK requires a separate open-source swift.org toolchain (incompatible with Xcode `swiftc`) and adds 8.31 MB stripped / 2.81 MB APK-deflated per ABI for the minimum Swift + Concurrency runtime alone (62.48 MB stripped / 22.89 MB deflated with Foundation and ICU). Use [`app.kt`](kotlin.md), [`app.rs`](rust.md), or [`app.c`](c.md) on Android |
| Web (`exact test web`) | Gap (2026-12-31) | Official Swift 6.4.4 WebAssembly SDK requires a separate open-source swift.org toolchain, standard `wasm32-unknown-wasip1` links 11 MB `libswiftCore.a` + 1.1 MB `libswift_Concurrency.a` + 3.9 MB `libc`/`libc++`, and Embedded Swift forbids untyped `throws` and existential protocols used by `ExactApp`. Use [`app.kt`](kotlin.md), [`app.rs`](rust.md), or [`app.c`](c.md) on the web |
| Linux, Windows | Gap (2026-12-31) | Neither OS ships the Swift runtime, so standalone releases must bundle ~8.3 MB stripped core (~62 MB with Foundation and ICU), and no Swift toolchain is installed on the Linux or Windows build hosts. Use [`app.rs`](rust.md), [`app.c`](c.md), [`app.cpp`](cpp.md), or [`app.zig`](zig.md) |

Current limits for `app.swift` follow [the compiled-code limits](rust.md#platform-and-packaging-limits). Exact's timers, app life, secrets, files and background work are complete in [`app.rs`](rust.md) and [`app.c`](c.md) and not yet in `app.swift`; until then use Swift's own `Task.sleep`, Foundation and Security for these. Sockets and platform handles for presenting SwiftUI/UIKit views remain open.
