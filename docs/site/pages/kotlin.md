# Write app logic in Kotlin

An app's `app.kt` holds Kotlin `suspend` methods and synchronous direct functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.kt` to Android DEX running directly on Android's runtime (ART) with full access to `android.*`, `kotlinx.coroutines`, and Maven packages, to WebAssembly on the web, and to JVM bytecode in hostless `exact test`. An app with `app.kt` and no `app.ts` contains no JavaScript engine.

Use it when you want Kotlin's coroutines, Android SDK APIs, or JVM/Android Maven libraries. An app can combine `app.kt` with `app.ts` and other compiled languages such as [`app.rs`](rust.md), [`app.c`](c.md), [`app.cpp`](cpp.md), [`app.zig`](zig.md), [`app.lsr`](laser-s.md), [`app.blood`](blood.md), and [`app.swift`](swift.md); each source or direct function lives in one file.

`app.kt` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.kt` in a new folder called `trips`.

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

```kotlin app.kt
import exact.app.*
import exact.types.*

class App {
    private val added = ArrayList<Trip>()

    fun trips(): Table<Trip> {
        val builder = TableBuilder(Trip, 2 + added.size)
        builder.push(Trip(name = "Harbor", km = 4.0, minutes = 14.0))
        builder.push(Trip(name = "Forest", km = 18.0, minutes = 52.0))
        for (trip in added) {
            builder.push(trip)
        }
        return builder.finish()
    }

    fun summarize(trips: Table<Trip>, least: Double): Summary {
        var count = 0.0
        var km = 0.0
        var fastest = "none"
        var best = 0.0
        for (trip in trips) {
            if (trip.km < least) continue
            count += 1.0
            km += trip.km
            val speed = trip.km / trip.minutes
            if (speed > best) {
                best = speed
                fastest = trip.name
            }
        }
        return Summary(count = count, km = km, fastest = fastest)
    }

    fun addTrip(name: String, km: Double): Saved {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) {
            throw ExactError.code("E_EMPTY", "A name is required")
        }
        added.add(Trip(name = trimmed, km = km, minutes = 30.0))
        return Saved(name = trimmed)
    }
}

val exactApp = exactExport(::App, "trips", "summarize", "addTrip")
```

You need a JDK (`EXACT_JAVA_HOME` or `JAVA_HOME`), Kotlin (`EXACT_KOTLIN_HOME` or `kotlinc` on `PATH`), and the Android SDK for Android builds. After [building the CLI](start.md), run:

```sh
target/debug/exact dev android ../trips
```

The screen shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.kt`, Exact compiles only your changed Kotlin sources in a warm compiler worker to a new DEX file, restarts the app, and stays on the same screen.

To test the app, add `app.test.contract` and run `target/debug/exact test ../trips` (hostless JVM) or `target/debug/exact test web ../trips` (WebAssembly in Chrome):

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

- `app.kt` has no `package` declaration.
- The `val exactApp = exactExport(...)` line starts in column 1, once in the file, and names the class constructor (`::App`) and each source as Contract spells it.
- Methods can be ordinary functions or `suspend` functions.
- `exact.types.*` holds a Kotlin type for every record, string enum, and tagged enum in your Contract, generated from the same shared IR used by Rust, C, C++, Zig, Laser S, Blood, and Swift.
- `exact check` compiles `app.kt` too (pass `exact check android` to check against `android.jar` and Android Maven dependencies).

## Match the types

| Contract | Kotlin |
| --- | --- |
| `string` | `String` |
| `number` | `Double` |
| `bool` | `Boolean` |
| `unit` | `Unit` |
| `T?` | `T?` |
| `type Trip = { .. }` | `data class Trip(...)` plus a zero-copy `TripRow` cursor |
| `enum Size = "small" \| "large"` | `enum class Size` |
| `enum Draft = Clean \| Editing(text: string)` | `sealed interface Draft` with `data object Clean` and `data class Editing(val text: String)` |
| `T[]` | `Table<T>` if `T` is a flat record of numbers, booleans, and strings, otherwise `List<T>` |

On Android and in hostless `exact test`, a `Table<T>` wraps Exact's memory in a direct read-only `ByteBuffer` without copying rows. Iterating `for (trip in trips)` yields a lazy row cursor (`TripRow`) that reads only the columns you access. Call `row.toOwned()` to materialize an owned `Trip`, `trips.toList()` to copy all rows, `TableBuilder(Trip, capacity)` + `finish()` to build a table, or `val editor = trips.edit(); editor.set(0, trip); editor.finish()` to edit one.

Passing a received `Table<T>` straight back returns its handle without copying bytes. On Android, a table can be up to 2 GiB (JVM `ByteBuffer` limit); on the web, each turn batch is capped at 16 MiB and 256 MiB kept per opening.

## Keep values between calls

Your `App` class lives as long as the app runs, or until the person signs out of an account that Exact manages. Store state in ordinary properties of the class. All turns run on Exact's single turn thread and interleave only at suspension points, so instance properties need no lock.

Do not store app state in `object` singletons or top-level `var`s, because they outlive a sign-out. Implement `ClosableApp` if you need a `close()` hook to stop background work when Exact closes the opening.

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

```kotlin app.kt
import exact.app.*
import exact.types.*

private const val NOTES = "http://127.0.0.1:4801/notes"

class App {
    suspend fun notes(): Table<Note> =
        Http.get(NOTES).send().json(Note.tableCodec)

    suspend fun addNote(title: String): Note {
        val reply = Http.post(NOTES).json(title).send()
        if (reply.status != 201) {
            throw ExactError.code("E_NOTE", "The server said ${reply.status}")
        }
        return reply.json(Note)
    }
}

val exactApp = exactExport(::App, "notes", "addNote")
```

- `Http.get`, `Http.post`, `Http.put`, `Http.patch`, and `Http.delete` start a request, and `Http.request(method, url)` takes any method. Chain `.header(name, value)`, `.bearer(token)`, `.body(...)`, `.json(codec, value)`, `.timeout(milliseconds)`, or `.noTimeout()`.
- `reply.json(Note)` and `reply.json(Note.tableCodec)` decode strict RFC 8259 JSON without reflection or `kotlinx.serialization`, applying Contract defaults, skipping unknown fields, and throwing `E_JSON` with RFC 6901 paths on mismatch.
- Requests outside `grants` fail with `E_NETWORK`. Plain HTTP, local-network, timeout, and browser CORS rules follow [`app.rs`](rust.md#send-a-request).

### Do several things at once

On **Android and hostless `exact test`**, `app.kt` works directly with **`kotlinx.coroutines`** without name conflicts against `import exact.app.*`. Importing `kotlinx.coroutines.*` automatically links the bundled `kotlinx-coroutines-core-jvm` (or pin a specific version under `code.kotlin.dependencies` in `app.json`). Exact runs every `suspend` source on `ExactDispatcher`, so `coroutineScope`, `async`, `awaitAll`, and `withContext(Dispatchers.IO)` work natively and resume back on Exact's turn thread when off-thread work finishes:

```kotlin
import exact.app.*
import kotlinx.coroutines.*

class App {
    suspend fun load(url: String): String {
        val computed = withContext(Dispatchers.IO) {
            heavyDiskOrCryptoWork()
        }
        // Back on Exact's turn thread: safe to access App state and call Http.get(...)
        val reply = Http.get(url).send()
        return "$computed:${reply.status}"
    }
}
```

When an app does not use `kotlinx.coroutines`, Exact omits the coroutine bridge (`exact-coroutines.jar`), adding zero bytes to the APK.

For **WebAssembly** (and zero-dependency Android apps), `exact.app` provides lightweight stdlib concurrency helpers (`taskScope`, `fork`, `Task`, `awaitAll`, `yieldTurn`, and session-owned `spawn`):

```kotlin
val replies = taskScope {
    ids.map { id -> async { Http.get("$api/items/$id").send() } }.awaitAll()
}

spawn {
    try {
        Http.post(logUrl).body("opened").send()
    } catch (_: ExactError) {}
}
```

## Report a failure

Throw `ExactError.code("E_EMPTY", "A name is required")`. Contract reads both parts with `failure(..)`. Any other uncaught `Throwable` fails the turn and closes the library so the next call opens a fresh `App`, where `afterFailure()` returns `true`.

If a call had already sent a write before a library failure, Exact reports `E_UNKNOWN` and never resends the write automatically.

## Android SDK, sibling files, and Maven packages

On Android, `app.kt` is an ordinary Android Kotlin file:

- **Android SDK:** `import android.*` (for example `android.os.Build`, `android.util.Base64`, `android.net.Uri`, `android.graphics.Color`, `android.location.Location`) resolves automatically against the installed Android platform `android.jar` in `exact check android`, `exact dev android`, and `exact build android`. Access to the live `Application` and current `Activity` instances awaits step 5c's platform handles.
- **Sibling `.kt` files:** Place helper `.kt` files beside `app.kt`; Exact discovers and compiles them automatically, or list explicit relative paths under `code.kotlin.sources` in `app.json`.
- **Maven packages without Gradle:** Declare Maven coordinates and optional repositories under `code.kotlin` in `app.json`:

```json app.json
{
  "name": "Sync",
  "app": { "id": "com.example.sync", "name": "Sync" },
  "code": {
    "kotlin": {
      "dependencies": [
        "org.jetbrains.kotlinx:kotlinx-coroutines-core-jvm:1.10.2",
        "com.squareup.okio:okio-jvm:3.10.2"
      ],
      "repositories": [
        "https://repo1.maven.org/maven2",
        "https://dl.google.com/dl/android/maven2"
      ],
      "plugins": ["allopen"]
    }
  }
}
```

Exact resolves transitive POM dependencies (`<parent>`, `<properties>`, `<dependencyManagement>` BOMs, `<exclusions>`), unpacks `.jar` and `.aar` artifacts (staging `classes.jar`, `libs/*.jar`, consumer ProGuard rules from `proguard.txt` / `META-INF/proguard/*.pro`, and `jni/<abi>/*.so` native libraries into the APK), and writes SHA-256 checksums to `kotlin.lock.json` beside `app.kt`. Commit `kotlin.lock.json`; `--release` builds refuse to run if it is missing or out of sync.

- **Compiler plugins:** `code.kotlin.plugins` accepts bundled zero-cost compiler plugins shipped with `kotlinc` (`serialization`, `parcelize`, `allopen`, `noarg`, `sam-with-receiver`, `atomicfu`, `power-assert`). KSP is not included because it requires a separate annotation-processing compiler pass and runtime toolchain.

## Call Kotlin from TypeScript

`app.ts` can call a synchronous top-level Kotlin function directly over zero-copy tables on Android, the web, and hostless `exact test`. List the function in `direct = listOf(...)`:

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

```kotlin app.kt
import exact.app.*
import exact.types.*

fun total(orders: Rows<Order>, least: Double): Total {
    var amount = 0.0
    var count = 0.0
    for (order in orders) {
        if (order.price >= least) {
            amount += order.price * order.quantity
            count += 1.0
        }
    }
    return Total(amount = amount, orders = count)
}

val exactApp = exactExport(direct = listOf("total"))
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

To export both sources and direct functions from one file, write `val exactApp = exactExport(::App, "trips", "addTrip", direct = listOf("total"))`. Direct functions take numbers, booleans, strings, `Rows<T>`, or `Table<T>`, and return a number, boolean, flat record, or `Table<T>`.

## Where it runs

| Host | `app.kt` | Notes |
| --- | --- | --- |
| Android (API 29+) | Yes | Runs directly on ART with `import android.*`, `kotlinx.coroutines`, Maven `.jar`/`.aar` packages, and R8 keep rules |
| Web (`exact build web`, `exact test web`) | Yes | Compiles to browser-kind WebAssembly (`wasmJs`) with typed sources, tables, and direct functions; `android.*` and JVM-only Maven JARs are Android-only |
| `exact test` (hostless) | Yes | Runs via `dlopen(libjvm)` with an isolated class loader per opening |
| macOS, iOS, watchOS, Linux, Windows | Gap (2026-12-31) | Kotlin/Native 2.5.0 compiled a 1-source library to 550 KB stripped on macOS (1.30 MB static archive on `ios_simulator_arm64`) with 3.9–4.2 ms warm `dlopen` and 0.16 ms first turn, but took 11.4 s unoptimized and 15.6 s optimized per single-file edit (exceeding the 2 s edit budget), requires a separate ~1.0 GB `konanc` + LLVM distribution beyond `kotlinc`, and lacks JVM/Android APIs. Use [`app.swift`](swift.md), [`app.rs`](rust.md), [`app.c`](c.md), [`app.cpp`](cpp.md), or [`app.zig`](zig.md) on those hosts |

Current limits for `app.kt` follow [the compiled-code limits](rust.md#platform-and-packaging-limits). Exact's timers, app life, secrets, files and background work are complete in [`app.rs`](rust.md) and [`app.c`](c.md) and not yet in `app.kt`; until then use Kotlin's own `delay` and the Android SDK for these. Sockets and `Application`/`Activity` handles (step 5c) remain open.
