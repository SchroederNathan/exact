# Write app logic in Rust

An app's `app.rs` holds Rust functions that Contract calls by name, as it calls the functions of [`app.ts`](typescript.md). Exact compiles the file to machine code for a Mac, an iPhone, an Apple Watch, widgets, Android, Linux and Windows, and to WebAssembly on the web. An app with `app.rs` and no `app.ts` contains no JavaScript engine.

Use it when you want Rust's speed, its types or its crates, or when Rust is the language you prefer. An app can combine `app.rs` with `app.ts` and other compiled languages such as [`app.c`](c.md), [`app.cpp`](cpp.md), [`app.zig`](zig.md), [`app.lsr`](laser-s.md), [`app.blood`](blood.md), [`app.swift`](swift.md), and [`app.kt`](kotlin.md); each source or direct function lives in one file.

`app.rs` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one adds them up, and a button adds a trip.

Create `app.json`, `app.contract` and `app.rs` in a new folder called `trips`.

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

```rust app.rs
use exact_app::{Error, State, Table};
use exact_types::{Saved, Summary, Trip};

exact_app::export!(App: trips, summarize, addTrip);

#[derive(Default)]
struct App {
    added: State<Vec<Trip>>,
}

impl App {
    async fn trips(&self) -> Result<Table<Trip>, Error> {
        let trips = [trip("Harbor", 4.0, 14.0), trip("Forest", 18.0, 52.0)];
        Ok(trips.into_iter().chain(self.added.get()).collect())
    }

    async fn summarize(&self, trips: Table<Trip>, least: f64) -> Result<Summary, Error> {
        let mut summary = Summary {
            count: 0.0,
            km: 0.0,
            fastest: "none".into(),
        };
        let mut best = 0.0;
        for trip in trips.iter() {
            if trip.km() < least {
                continue;
            }
            summary.count += 1.0;
            summary.km += trip.km();
            let speed = trip.km() / trip.minutes();
            if speed > best {
                best = speed;
                summary.fastest = trip.name().into();
            }
        }
        Ok(summary)
    }

    async fn add_trip(&self, name: String, km: f64) -> Result<Saved, Error> {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(Error::code("E_EMPTY", "A name is required"));
        }
        self.added
            .with_mut(|added| added.push(trip(&name, km, 30.0)));
        Ok(Saved { name })
    }
}

fn trip(name: &str, km: f64, minutes: f64) -> Trip {
    Trip {
        name: name.into(),
        km,
        minutes,
    }
}
```

You need [Rust](https://rust-lang.org/tools/install) and a clone of the Exact repository. After [building the CLI](start.md), run this from the clone, with the path of your folder:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.rs`, the app restarts with the new code and stays on the same screen.

To test the app, add this file and run `target/debug/exact test ../trips`. `exact test web ../trips` runs the same test in Chrome:

```contract-test app.test.contract
test "Adds a trip and refuses an empty name":
  expect text "summary" == "Trips: 2, 22 km, fastest: Forest"
  tap "save"
  expect text "save-code" == "Not saved: E_EMPTY"
  type "draft" "Coast"
  tap "save"
  expect text "summary" == "Trips: 3, 34 km, fastest: Coast"
```

A test answers the requests of `app.rs` as it does those of `app.ts`. See [Answer a request from compiled app code](testing.md#answer-a-request-from-compiled-app-code).

- The `export!` line names the functions as Contract does. It starts in the first column, once in the file.
- Each function is an `async fn` of the struct that the line names. `addTrip` in Contract is `add_trip` in Rust.
- `exact_types` has a Rust type for each type in your Contract. Exact writes this crate when it builds, so there is nothing to generate or import by hand.
- `exact check` compiles `app.rs` too. If a type differs from the Contract, the error points at your function.

## Match the types

| Contract | Rust |
| --- | --- |
| `string` | `String` |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `()` |
| `T?` | `Option<T>` |
| `type Trip = { .. }` | `struct Trip`, with the same fields in Rust's spelling |
| `enum Size = Small \| Large` | `enum Size { Small, Large }` |
| `T[]` | `Table<T>` if `T` is a flat record of numbers, booleans and strings, otherwise `Vec<T>` |

A `Table` is a list that Exact and your code share without a copy. Read it with `trips.iter()`, `trips.get(0)` or `trips.to_vec()`. Make one from any iterator with `.collect()`, from a `Vec` with `Table::from(rows)`, or row by row with `TableBuilder`. `trips.edit()` gives you a table to change, and copies the rows only if someone else still holds them.

You can keep a `Table` across an `.await`, in a `State`, or on another thread. A clone shares the same rows. A table holds up to 4 GiB in an installed app. On the web, one call passes at most 16 MiB of tables, and `app.rs` keeps at most 256 MiB.

## Keep values between calls

The struct lives as long as the app runs, or until the person signs out of an account that Exact manages. Put what you keep in its fields. All functions run on one thread and take turns at each `.await`, so `State<T>` needs no lock:

- `get()` returns a copy, and `set(value)` replaces the value.
- `with(|value| ..)` and `with_mut(|value| ..)` lend it for the length of the closure.

Do not keep an app's data in a `static`. A `static` outlives a sign-out.

To keep data between launches, declare a [collection](data.md) beside `app.rs` (your Rust sources receive collection rows and return values that Contract writes to the collection), or send data to your server.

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

```rust app.rs
use exact_app::{http, Error, Table};
use exact_types::Note;

exact_app::export!(App: notes, addNote);

const NOTES: &str = "http://127.0.0.1:4801/notes";

#[derive(Default)]
struct App;

impl App {
    async fn notes(&self) -> Result<Table<Note>, Error> {
        http::get(NOTES).send().await?.json()
    }

    async fn add_note(&self, title: String) -> Result<Note, Error> {
        let reply = http::post(NOTES).json(&title).send().await?;
        if reply.status != 201 {
            return Err(Error::code(
                "E_NOTE",
                format!("The server said {}", reply.status),
            ));
        }
        reply.json()
    }
}
```

- `get`, `post`, `put`, `patch` and `delete` start a request, and `request(method, url)` takes any method. Add to it with `header(name, value)`, `bearer(token)`, `body(bytes)` or `json(&value)`.
- A reply has a `status`, `headers`, `header(name)` and `body`. A status such as 404 is a reply and not an error.
- `reply.json()` uses the names and defaults of your Contract types. It skips fields that the type does not name. If a value does not fit, the error has the code `E_JSON` and says where, as in `at /items/1/title`.
- A request to a server that `grants` does not list fails with the code `E_NETWORK`.
- On a Mac, an iPhone and Android, plain HTTP reaches only the device itself and its local network, whatever you grant. Use HTTPS for any other server.
- To reach one device on the local network, grant its address, as in `net.fetch http://[fd00::7]:1400`, and use the same address in the URL. On Android, a grant for plain HTTP must name the IP address, also for a server on the device itself: `127.0.0.1` and not `localhost`.
- To reach any device on the local network, grant `net.fetch local-network`. The URL then needs a private or link-local IP address, or a name that ends in `.local`. This grant does not cover a server on the device itself. On Android, it also opens plain HTTP for the rest of the app, such as pictures and web views.
- To send plain HTTP to another device from an iPhone, also write the reason that iOS shows the person in `host.ios.localNetworking`. On a Mac, set `host.macos.appTransportSecurity.allowsLocalNetworking` to `true`.
- On a Mac, an iPhone and Android, a request ends when its server is silent for 60 seconds. `timeout(duration)` limits the whole request instead, and `no_timeout()` waits for as long as it takes. On the web, Exact sets no time limit unless you write `timeout(duration)`.

### Do several things at once

While one function waits for a reply, the others go on. One function can also wait for several things together, and Exact does not limit how many:

```rust
use exact_app::{http, join, join_all, spawn};

// Two different things:
let (user, orders) = join!(load_user(), load_orders());

// Any number of the same thing, with the results in the same order:
let replies = join_all(ids.iter().map(|id| http::get(format!("{API}/items/{id}")).send())).await;

// Work that goes on after this function has answered:
spawn(async {
    let _ = http::post(LOG).body("opened").send().await;
});
```

All requests share the system's connections. A server with HTTP/2 answers any number of them on one connection. On native hosts, Exact imposes no artificial per-host connection cap, so hundreds of long-lived HTTP/1.1 streams stay open without stalling unrelated requests to the same host. Work that you `spawn` ends when the app closes or the person signs out.

### Stream replies, stream uploads, and transfer files

Call `.open().await?` instead of `.send().await?` to receive the status and headers as soon as they arrive and pull the response body chunk by chunk with backpressure:

```rust
use exact_app::http;

let mut resp = http::get(STREAM_URL).open().await?;
let content_type = resp.header("content-type").map(str::to_owned);
while let Some(chunk) = resp.chunk().await? {
    process(&chunk);
}
```

- **Streaming uploads:** attach `.body_channel()` (chunked transfer encoding on HTTP/1.1, streaming frames on HTTP/2) or `.body_channel_len(total)` to push chunks through `BodySender::send` and `BodySender::close` on demand. On native hosts, request and response streaming run full-duplex when the server answers while reading; on the web, browser `fetch` requires HTTP/2 or HTTP/3 and half-duplex streaming.
- **Direct file uploads and downloads:** `.body_file(path)`, `.body_file_range(path, offset, len)`, and `.save_to_file(path).await?` transfer straight between disk and the network without copying bytes through your library (staging downloads to a temporary file and replacing the destination atomically on 2xx; non-2xx replies leave any existing destination file untouched). On the web, paths name files in `files::private` (OPFS).
- **Foreground progress:** attach `.on_progress(|p| ...)` on `send()`, `open()`, or `save_to_file()` to receive `http::Progress { upload, bytes_done, bytes_total }` samples as request bytes go out and response bytes arrive.
- **Structured errors:** `http::Error::kind()` classifies failures across every host (`Timeout`, `NoConnection`, `NameNotFound`, `Tls`, `RefusedByGrant`, `Cancelled`, `HttpStatus`, `InvalidInput`, `Protocol`, `Other`).
- **Background transfers:** `http::background_download(url, dest).id(id).start()`, `http::background_upload(url, src).id(id).start()`, `http::background_transfers()`, `http::background_transfer(id)`, `http::cancel_background_transfer(id)`, `http::forget_background_transfer(id)`, and `http::transfer_events()` continue downloads and uploads while the app is suspended and are refused on the web:
  - **Host daemons:** Apple uses `URLSessionConfiguration.background` (`nsurlsessiond`) wired into `application(_:handleEventsForBackgroundURLSession:completionHandler:)` so finished transfers collect results and wake `onBackgroundTransfer` if exported; Android uses `JobScheduler` (`LibraryTransferService`) resuming interrupted downloads with `Range` and `If-Range`, and supporting `.user_initiated(title)` for API 34+ [user-initiated data transfer jobs](https://developer.android.com/develop/background-work/background-tasks/uidt) with a notification (chosen over `DownloadManager` because `JobScheduler` supports both downloads and uploads into app-private storage, arbitrary headers, upload replies, and per-hop grant checks); Linux and Windows persist journals and resume downloads when the app runs again.
  - **Redirects:** foreground requests and Android/desktop background transfers check `net.fetch` grants and strip cross-origin credentials on every redirect hop. Apple background `URLSession` transfers follow redirects inside `nsurlsessiond` while the app is suspended, so grant checks apply only to the initial request URL on Apple background transfers.
  - **At-least-once uploads:** if the app or device terminates after the server receives a background upload and before the host persists the reply, the system daemon or journal may send the upload again. Attach an `Idempotency-Key` header on background uploads so the server deduplicates retries.
  - **Uniqueness, replies, and retention:** starting a transfer with an `id` that is already queued or running fails with `E_ALREADY_RUNNING`. Non-2xx downloads fail without modifying the destination file. Upload replies (status, headers, and body up to 4 MiB) persist across relaunch. Call `forget_background_transfer(id)` to delete a finished record; finished records older than 7 days or beyond 256 are pruned automatically, and any record marked running without a live system task becomes `Failed`.

### Allow web pages

On the web, the browser sends the request, so your server must [allow the page's origin](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS). Three more rules apply there:

- A reply that redirects is an error. Request the final address.
- A single-buffer `.send()` reply larger than 16 MiB is an error because WebAssembly batches cap at 16 MiB; use `.open().await?` and `.chunk().await?` to stream replies of any length on the web.
- The web refuses `net.fetch local-network` in an app with `app.rs`. List the origin of each server under `grants` instead.

## WebSockets

Declare each WebSocket origin under `grants` in `app.json` (`"net.websocket wss://chat.example.com"`). Sockets belong to the library opening rather than to one call, carry no fixed socket-count or message-size cap on native hosts, and close automatically when the person signs out or the app reloads:

```rust
use exact_app::socket::{self, Message};

let sock = socket::connect("wss://chat.example.com/live")
    .header("X-Client", "exact")
    .protocol("chat.v1")
    .await?;
let (tx, mut rx) = sock.split();
tx.send_text("hello").await?;
while let Some(msg) = rx.next().await? {
    match msg {
        Message::Text(text) => handle_text(text),
        Message::Binary(bytes) => handle_bytes(bytes),
        Message::Ping(payload) => tx.send_pong(payload).await?,
        Message::Pong(_) => {}
    }
}
tx.close(1000, "done").await?;
```

- **Backpressure and ordered close:** `rx.recv().await?` grants receive credits on demand so a slow reader pauses reads from the socket without unbounded buffering and drains every queued message before observing the peer's close frame. `close(code, reason)` flushes queued outbound frames, sends an [RFC 6455](https://datatracker.ietf.org/doc/html/rfc6455) close frame, waits for the peer's close frame, and reports the peer's code, reason, and `clean: true` only when that handshake completes.
- **Refused handshakes and error kinds:** when a server refuses the upgrade (such as `401` or `503`), `socket::Error` carries `ErrorKind::HttpStatus`, `.status()`, and `.headers()` / `.header(name)` alongside the shared network `ErrorKind` variants.
- **Browser limits on the web:** browser WebSockets refuse custom handshake headers (pass credentials via subprotocols, cookies, or query parameters), handle ping/pong frames internally without exposing application pings, and refuse `net.websocket local-network`.

## TCP, UDP, and your own async runtime

On macOS, iOS, Android, Linux, and Windows, `app.rs` can open raw TCP and UDP clients and servers through `std::net` or an async runtime such as `tokio` in `Cargo.toml`, bridging results into turns with `exact_app::blocking`, `exact_app::channel`, `wake`, and `exact_app::life()` to close or reopen sockets across background transitions. Raw TCP and UDP sockets are refused on the web.

In `app.test.contract`, test streaming HTTP replies with `answer fetch ... parts [text "...", delay 50, text "..."]` and WebSockets with `answer socket "wss://..." protocol "..." { send "...", expect "...", close 4001 "..." }`.

## Timers, clock and randomness

Any number of timers can run at once without rounding or a shared slow tick:

```rust
use exact_app::{interval, now, now_ms, random_array, random_bytes, sleep, timeout, Instant};
use std::time::Duration;

let start = Instant::now();
sleep(Duration::from_millis(50)).await;
let elapsed = start.elapsed();

let mut ticks = interval(Duration::from_millis(250));
let _ = ticks.tick().await;

let reply = timeout(Duration::from_secs(5), load_data()).await?;
let timestamp_ms = now_ms();
let wall = now();
let nonce: [u8; 32] = random_array();
let token = random_bytes(16);
```

- On macOS and iOS, Exact arms `kqueue` (`EVFILT_TIMER`, `NOTE_NSECONDS | NOTE_CRITICAL`). On Linux and Android, it uses `timerfd_create(CLOCK_MONOTONIC)`. On the web, it uses the browser's timers.
- `sleep`, `interval`, `timeout`, `now`, `now_ms` and `Instant` follow `clock +N` in both `exact test` and `exact test web`.
- `random_bytes` and `random_array` draw from the system's secure random source (and from a deterministic seed in `exact test`).

## Follow the app's life

Subscribe to `exact_app::life()` to hear foreground, background, memory-warning and task-expiration transitions, or read `life::state()` directly:

```rust
use exact_app::{life, spawn};

spawn(async {
    let mut events = exact_app::life();
    while let Some(event) = events.next().await {
        match event {
            life::Event::Background => flush_state().await,
            life::Event::Foreground => refresh().await,
            life::Event::MemoryWarning => clear_caches(),
            life::Event::TaskExpiring(id) => stop_work(id),
        }
    }
});
```

How long code can run after the app leaves the foreground depends on the host:

| Host | After backgrounding | Asking for brief finish time (`life::begin_background_task`) |
| --- | --- | --- |
| iOS | The system suspends the process within a few seconds unless a finish task is active | Calls [`UIApplication.beginBackgroundTask`](https://developer.apple.com/documentation/uikit/uiapplication/beginbackgroundtask(withname:expirationhandler:)), granting roughly 30 seconds; delivers `Event::TaskExpiring(id)` before suspension. Drop or call `task.end()` as soon as work finishes |
| macOS | The process continues running, though App Nap can throttle or terminate idle processes | Calls [`ProcessInfo.beginActivity`](https://developer.apple.com/documentation/foundation/processinfo/beginactivity(options:reason:)) to keep work running until `task.end()` |
| Android 12+ | No silent equivalent to `beginBackgroundTask` exists | Refused with `E_UNSUPPORTED`. Schedule deferred work through `exact_app::background` (`JobScheduler`) or use a foreground service for user-visible work |
| Web | Fires `Background` and `Foreground` from `visibilitychange` and `pagehide`; tabs are throttled or discarded when hidden | Refused with `E_UNSUPPORTED` |

## Keep secrets and hardware keys

Declare each secret or key name under `grants` in `app.json` (`"secret.keep api.token"`). Native stores enforce no 64 KiB cap; store whatever size the system keychain or keystore accepts.

```rust
use exact_app::secrets::{self, keys, Accessible, UnlockPolicy};

let opts = secrets::Options::new()
    .accessible(Accessible::WhenPasscodeSetThisDeviceOnly)
    .unlock(UnlockPolicy::UserPresence)
    .prompt("Confirm your identity to read your token")
    .access_group("TEAMID.com.example.shared");

secrets::write_with("api.token", b"opaque-bytes", &opts).await?;
let token = secrets::read_with("api.token", &opts).await?;
secrets::delete_with("api.token", &opts).await?;
```

- **Accessibility (`Accessible`):** `AfterFirstUnlockThisDeviceOnly` (default), `AfterFirstUnlock`, `WhenUnlockedThisDeviceOnly`, `WhenUnlocked`, `WhenPasscodeSetThisDeviceOnly`.
- **Unlock policy (`UnlockPolicy`):** `None`, `UserPresence`, `BiometryAny`, `BiometryCurrentSet`, `DevicePasscode`, paired with custom `prompt` words (`LAContext.localizedReason` on Apple, `BiometricPrompt` on Android). On iOS, biometric unlock policies require `apple.permissions.NSFaceIDUsageDescription` in `app.json`, and `.access_group(...)` requires `host.ios.keychainGroups`; `exact check` names any missing grant or setting before a build starts.
- **Hardware keys (`secrets::keys`):** `make`, `public_key`, `sign` (ECDSA-SHA256), `decrypt` (ECIES on Apple Secure Enclave; returns `E_UNSUPPORTED` on Android, where you use `agree` with AES-GCM), `agree` (ECDH P-256), and `delete`. Keys stay inside Secure Enclave on Apple and Android Keystore (StrongBox when present, otherwise TEE; ECDH requires Android 12 / API 31+, and biometry-only ECDH requires Android 16 QPR2 / API 36.1+) on Android.
- **Other key types:** `exact_app::secrets::keys` offers only P-256, the curve common to Apple Secure Enclave and Android StrongBox/TEE. For RSA, Ed25519, or other platform key types, call the host API directly from `app.rs`:

```rust
// Apple (Security.framework): SecKeyCreateRandomKey(attrs_dict, &mut cf_err)
// Android (JNI via exact_app): KeyPairGenerator.getInstance("RSA", "AndroidKeyStore").generateKeyPair()
```
- **Web:** Refused at build time because browsers have no OS keychain or secure hardware key API.
- **Tests:** `exact test` uses an isolated per-test store bridged with `stored secret`, `expect stored secret ... none`, and `fail secret`, plus in-memory P-256 hardware keys that persist across `reload`.

## Read and write files

On macOS, iOS and Android, use Rust's own `std::fs` directly for reading, writing, seeking and memory-mapping. Exact supplies what native code cannot discover on its own:

```rust
use exact_app::{blocking, files};

let dirs = files::dirs().await?;
let path = dirs.data.join("cache.bin");
let bytes = blocking(move || std::fs::read(&path)).await??;

let banner = files::asset_string("welcome.txt").await?;

let mut watcher = files::watch(&dirs.data, false).await?;
while let Some(change) = watcher.next().await {
    handle_change(change);
}
```

- **`files::dirs()`** returns `data`, `caches`, `temp`, optional App Group `shared` (for extensions and widgets; requires `host.ios.appGroups` on iOS or `host.macos.appGroups` on macOS, checked by `exact check`), and bundled read-only `assets`. In `exact test`, each test gets its own isolated temporary folder that survives `reload` and is removed when the test ends.
- **`files::pick` and `files::open_picked`** open user-chosen files or folders through security-scoped URL bookmarks on Apple and Storage Access Framework (`takePersistableUriPermission` + detached POSIX file descriptor) on Android, returning a `PickedHandle` whose `path` or `fd` native code opens with standard file functions.
- **`files::asset` and `files::asset_string`** read bundled files under `assets/`.
- **`files::watch(path, recursive)`** delivers OS file-change events (`FSEvents`/`kqueue` on Apple, `inotify` on Linux and Android).
- **`exact_app::blocking(closure).await`** runs blocking I/O or CPU work on a per-opening worker pool on native hosts (and inline on the web) and wakes the turn when done.
- **`files::private`** (`read`, `write`, `remove`, `list`) works identically on native hosts (`dirs.data/private`) and on the web (backed by the browser's Origin Private File System, `navigator.storage.getDirectory()`).

## Run work in the background

Declare `"background.sync"` in `grants` and list each task in `background_tasks` of `app.json` (each `handler` is a zero-argument Contract app source returning `unit`, `bool`, or `string`):

```json app.json
{
  "grants": ["background.sync"],
  "background_tasks": [
    { "id": "sync", "kind": "refresh", "handler": "syncNow" },
    { "id": "compact", "kind": "processing", "handler": "compactIndex" }
  ]
}
```

```rust
use exact_app::background::{self, RequestSpec, TaskSpec};
use std::time::Duration;

let avail = background::availability().await?;
background::register(
    "sync",
    &TaskSpec::refresh("syncNow")
        .earliest(Duration::from_secs(15 * 60))
        .requires_network(true),
)
.await?;
background::request("sync", &RequestSpec::default()).await?;
```

- When the system grants a wake, Exact opens the library headlessly without a screen or JavaScript engine, runs the declared source, and cancels it if the system's budget expires.
- **iOS:** uses `BGTaskScheduler` (`BGAppRefreshTask` and `BGProcessingTask`).
- **Android:** uses `JobScheduler` (`JobService`), enforcing a 15-minute minimum recurring interval.
- **Desktop:** runs while the app process is running (`availability().lifetime == "while-running"` on macOS via `NSBackgroundActivityScheduler`); closed-app relaunch is not yet wired.
- **Web:** refused at build time because browsers do not relaunch closed pages for background code.
- **Checks:** `exact check` refuses missing `"background.sync"` grants and missing `background_tasks` declarations on iOS and Android before a build starts.
- **Tests:** `exact test` opens a fresh headless library instance and invokes the declared source whenever `clock +N` crosses a scheduled task's due time.

## Call device packages

Every operation and event stream of a shipped device package in `modules/packages` — including operations declared with `activation: true` such as clipboard reads, pickers, biometric prompts, and passkeys — is callable concurrently from `app.rs` through the generated `exact_packages` crate. Declare the packages and any required grants in `app.json`; Exact generates bindings only for packages the app uses (zero code for unused packages).

```json app.json
{
  "packages": ["@exact/device", "@exact/location"],
  "grants": ["location.when-in-use"]
}
```

```rust
use exact_app::{join, Error};

let (info, net) = join!(
    exact_packages::device::get_info(),
    exact_packages::device::get_network(),
);
let info = info?;
let net = net?;

let mut changes = exact_packages::device::network_changes();
if let Some(next) = changes.next().await {
    let state = next?;
    let _ = state.connection;
}
// Dropping `changes` unsubscribes on the host.
```

- **One host implementation:** Calls run through the same host providers, permission prompts, grants, and platform refusals as `app.ts`, without linking the JavaScript engine.
- **Activation operations:** On native hosts (iOS, macOS, Android, Linux, Windows), none of the shipped packages have an OS-imposed press requirement, so every operation runs whenever compiled code calls it (sheets and pickers still require a foreground window or Activity). On the web, the browser enforces transient user activation (`navigator.userActivation.isActive`), so `activation: true` operations run inside a press-started action and fail with `USER_ACTIVATION_REQUIRED` otherwise.
- **Tests:** `exact test` and `exact test web` answer package calls and event streams with the same test doubles as `app.ts`.

## Use the platform's own handles

For system APIs that no Exact package wraps, `exact_app::platform::main_thread(|platform| ..).await?` runs a closure on the host's real main UI thread and lends borrowed native handles for the duration of that closure. Dropping the returned future before the closure starts cancels it before it runs. In headless or viewless native runs where no window or Activity exists, the closure still runs on the main thread with `None` for window handles, or fails with `E_UNAVAILABLE` if the host has no main-thread dispatcher; a closure never falls back to the library's turn thread in any release build.

| Host | Borrowed handles on `Platform<'_>` |
| --- | --- |
| iOS | `ios_window_scene()` (`UIWindowScene`), `ios_window()` (`UIWindow`), `ios_view_controller()` (`UIViewController`) |
| macOS | `macos_window()` (`NSWindow`) |
| Android | `android_application()` (`Application`), `android_activity()` (current `Activity?`), `java_vm()` (`JavaVM`), `class_loader()` (`ClassLoader`) |
| Windows | `windows_hwnd()` (`HWND`) |
| Linux | `linux_gtk_window()` (`GtkWindow`) |
| Web | Refused at runtime with `E_UNSUPPORTED` (browsers have no native UI handles) |

Because `Platform<'_>` carries an invariant closure lifetime, the compiler rejects any attempt to move a handle out of the closure where a screen or Activity could be destroyed. Pair it with `objc2`, `jni`, or `windows` in a sibling `Cargo.toml`, and declare any extra system frameworks, permissions, `Info.plist` keys, or Android manifest entries in `app.json`:

```json app.json
{
  "apple": {
    "permissions": {
      "NSPhotoLibraryAddUsageDescription": "Save shared items."
    }
  },
  "android": {
    "permissions": ["android.permission.VIBRATE"]
  },
  "host": {
    "ios": {
      "frameworks": ["UIKit", "CoreMotion"],
      "infoPlist": { "MyFeatureFlag": "enabled" }
    },
    "android": {
      "metadata": { "com.example.feature": "enabled" }
    }
  }
}
```

```rust
use exact_app::{platform, Error};

let battery: f32 = platform::main_thread(|p| {
    #[cfg(target_os = "ios")]
    {
        use objc2::MainThreadMarker;
        use objc2_ui_kit::UIDevice;
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let dev = UIDevice::currentDevice(mtm);
        dev.setBatteryMonitoringEnabled(true);
        let _vc = p.ios_view_controller();
        dev.batteryLevel()
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = p.kind();
        -1.0
    }
})
.await?;
```

## Stream values to a screen

A Contract resource can be answered as a live stream from any thread by adding a trailing `Stream<T>` (latest-value) or `EveryStream<T>` (lossless, backpressured) parameter to its `async fn`:

```rust
use exact_app::{Bytes, Error, EveryStream, Stream, Table, TableBuilder};
use exact_types::{Price, Row};

impl App {
    async fn prices(&self, out: Stream<Price>) -> Result<(), Error> {
        let tx = out.clone();
        std::thread::spawn(move || {
            let _ = tx.push(Price { amount: 42.5, currency: "USD".into() });
            tx.close();
        });
        Ok(())
    }

    async fn ticks(&self, out: EveryStream<f64>) -> Result<(), Error> {
        for i in 1..=10 {
            out.send(i as f64).await?;
        }
        out.close();
        Ok(())
    }

    async fn rows(&self, out: Stream<Table<Row>>) -> Result<(), Error> {
        let mut b = TableBuilder::<Row>::new();
        b.push(&Row { id: 1.0, label: "live".into() });
        out.send(b.finish()).await?;
        out.close();
        Ok(())
    }

    async fn raw(&self, out: Stream<Bytes>) -> Result<(), Error> {
        out.send(Bytes::from(&b"opaque payload"[..])).await?;
        out.close();
        Ok(())
    }
}
```

- **`Stream<T>` (`latest-value`):** Never holds the producer back. `out.push(value)` overwrites any undelivered sample in place from any thread. While the window is visible, each host paces commits to its own display frame source (`CADisplayLink` on iOS and macOS, `Choreographer` on Android, GTK's frame clock on Linux, DWM's frame interval on Windows, `requestAnimationFrame` on the web), committing at most once per display frame. When the app or window is hidden or windowless, hosts flush on a coalesced fallback (50 ms native, 100 ms web) so the newest value still arrives without queuing up.
- **`EveryStream<T>` (`every-value`):** Delivers every sample in order immediately, holding the producer back when the bounded credit window fills until the screen drains it. Call `send(..).await` on the library's turn thread (`send_blocking` is for background threads and returns an error if called on the turn thread).
- **Large payloads:** `Stream<Table<Row>>` crosses to Exact by borrowed handle without copying on native hosts (and copies once out of WebAssembly linear memory on the web). `Stream<Bytes>` crosses from the library to the engine by borrowed handle on native hosts and always encodes as standard base64 text into a `string` Contract resource (checked at build time; the form never depends on whether the bytes happen to be valid UTF-8).
- **The end:** Dropping or closing the stream ends it, and the screen keeps the last value. A stream that ends without a value fails its resource.
- **Tests:** A stream may stay open. `exact test` goes on once the stream has shown a value and then sent nothing for 100 ms, or has sent nothing for two seconds after it opened. A value that follows a timer or a reply arrives with it.

## Wake your own resources

Call `exact_app::refresh("sourceName")` to re-run one resource owned by this library, `exact_app::refresh_all()` to re-run every resource it owns, or clone `exact_app::refresher()` (`Send + Sync`) to trigger a refresh from a background thread on every host and the web:

```rust
use exact_app::{refresh, refresh_all, refresher};

refresh("prices");
refresh_all();

let handle = refresher();
std::thread::spawn(move || {
    handle.refresh("prices");
});
```

Requests naming a source owned by another library or by `app.ts` are ignored.

## Report a failure

Return `Err(Error::code("E_EMPTY", "A name is required"))`. Contract reads both parts with `failure(..)`, as in the examples above. `?` turns an error of a request or of JSON into an `Error`.

If the code panics, only `app.rs` stops. The calls that were waiting fail, and the next call starts it again with a new struct. `exact_app::after_failure()` then returns `true`.

If a call had already sent something, its failure has the code `E_UNKNOWN`: the server may have received it. Exact never sends it again by itself. Ask the server before you do.

## Use other crates

Put a `Cargo.toml` with your dependencies beside `app.rs`:

```toml Cargo.toml
[dependencies]
itoa = "1"

[target.'cfg(target_os = "ios")'.dependencies]
objc2 = "0.6"
```

Exact adds the rest, so the file can hold only `[dependencies]` and dependencies for a target. `exact check` and `exact dev` write `Cargo.lock`. Commit it, because a release needs it.

## Use threads and the system

On a Mac, an iPhone, Android, Linux and Windows, `app.rs` is ordinary native code. It can start threads, open sockets and call the system's own libraries. `exact_app::thread(|| ..).await?` runs a closure on another thread and gives you its result, while other calls go on.

`grants` cover what the code asks Exact to do, such as `http::get`. They do not confine what native code or its crates do by themselves, so choose crates as you would for any native app.

On the web, `app.rs` runs on the page's own thread, without threads or sockets. A long calculation holds the page until it ends.

## Call Rust from TypeScript

`app.ts` can call a Rust function directly and get its result at once. Name the function after `direct:`. It takes numbers, booleans, strings, `Rows<'_, T>` or `Table<T>`, and returns a number, a boolean, a record of them, or a `Table<T>` (handed back to `app.ts` as the same zero-copy table handle `exact:table` reads).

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

```rust app.rs
use exact_app::Rows;
use exact_types::{Order, Total};

exact_app::export!(direct: total);

fn total(orders: Rows<'_, Order>, least: f64) -> Total {
    let mut total = Total {
        amount: 0.0,
        orders: 0.0,
    };
    for order in orders {
        if order.price() >= least {
            total.amount += order.price() * order.quantity();
            total.orders += 1.0;
        }
    }
    total
}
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

The app shows **2 orders, 55**. `table.Order` fills a table once, and Rust reads it in place on each call. To export both kinds from one file, write `exact_app::export!(App: trips, addTrip; total);`.

## Where it runs

| Host | `app.rs` | What you need |
| --- | --- | --- |
| Mac, iPhone, Apple Watch, widgets (iPhone, Apple Watch, Mac), Android, web | Yes | [Rust](https://rust-lang.org/tools/install) and the host's usual Exact tools |
| Linux | Yes | Rust, a C compiler (`cc`), GTK 4 (`libgtk-4-1 >= 4.14`), and `libsoup-3.0-0` when `app.json` grants `net.fetch` (pre-installed on GNOME/GTK desktops and declared automatically in `.deb` packages) |
| Windows | Yes | Rust and Visual Studio's "Desktop development with C++" build tools (MSVC). Standalone `app.rs` builds need no `clang-cl`; combining `app.rs` with `app.ts` also needs `clang-cl` (`CC_x86_64_pc_windows_msvc`) when building a host from source |
| `exact test`, `exact test web` | Yes | Rust (hostless `exact test` builds and runs `app.rs` natively) |

On Linux, requests use a pooled `libsoup-3.0` client (loaded dynamically only when `net.fetch` is granted) with HTTP/2, system certificates and GNOME/environment proxy settings. On Windows, requests use Windows' asynchronous WinHTTP client (linked only when `net.fetch` is granted) with HTTP/2, system certificates and Windows proxy settings.

### Widgets and Apple Watch

When an app declares a `watch` entry or `widgets` with a `refresh` source exported by `app.rs`, Exact links the compiled app code library into the watch app and into the iPhone, Apple Watch, and Mac widget extensions. The watch app and widget extensions get the full library session — including `http`, tables, and concurrent calls — without artificial Exact limits.

WidgetKit enforces its own operating-system limits on every widget extension:

- **Reload budget:** WidgetKit caps timeline reloads per widget (typically 40–70 reloads per day under normal use) and ignores further reload requests until the budget replenishes ([Keeping a widget up to date](https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date)).
- **Execution time and networking:** Timeline reloads run briefly in the background; extensions must complete requests promptly or hand long downloads to background `URLSession` tasks ([Making network requests in a widget extension](https://developer.apple.com/documentation/widgetkit/making-network-requests-in-a-widget-extension)).
- **Extension memory:** Widget extensions have a tight system memory limit (approximately 30 MB on iOS and watchOS); exceeding it terminates the extension ([Creating a widget extension](https://developer.apple.com/documentation/widgetkit/creating-a-widget-extension)).

### Answers fixed at build time

For web pages rendered at build time (`render=build` or `web.url_states`), Exact compiles `app.rs` for the build machine and calls its sources during the build. It refuses a source that sends an HTTP request, keeps state between calls, or names a clock such as `SystemTime::now()`. It cannot notice code that asks the system in another way, for example through a crate that reads a file or the time: the page would keep the build machine's answer. Render such a page on the client.

Everywhere else, `app.rs` runs on the person's own device, also when its answers never change.

### Combining `app.rs` with other Exact features

`app.rs` works alongside Exact's other features wherever the host supports them:

- **Collections:** Declare `collection` beside `app.rs` on macOS, iOS, Android, Linux, and `exact test`. Rust sources read collection rows and answer mutations that Contract writes back through the engine, without requiring `app.ts`.
- **Canvases and drawings:** Combine `app.rs` with 2D `export_draw!` crates, Rust 3D `worlds`, `surfaces`, `@exact/shader` on the web, and `host.linux.drawing` on Linux.
- **Signed updates:** Use `delivery.json` (and `host.linux.updates` on Linux) beside `app.rs`. Updates replace Contract screens and `app.ts` over the air while keeping the installed compiled library. An installed app refuses an update when the compiled source text, exported types, grants or dependencies differ from those it was built with. A changed comment is enough, so publish updates for an installed version from the commit that version was built from.
- **Background tasks and live activities:** Declare `background_tasks` and live activity `press` handlers answered directly by `app.rs` on iOS without linking a JavaScript engine. Compiled handlers run through the single windowless runner with arguments, reply bytes, the active plan (including delivered updates when `delivery.json` is present), all app services the app uses (timers, secrets, files, and `net.fetch` HTTP), iOS's task budget, and cancellation when `expirationHandler` runs or authorization is lost.
- **Modules:** Combine `app.rs` with native `modules/`, `rust.module.package` query crates, web `modules: ["app-sources"]`, and `host.macos.store` (`store.rs`). Each source belongs to one owner.
- **Data actors:** Use `dataActor` in `app.ts` beside `app.rs` (including direct `exact:app` and `exact:table` calls) on macOS, iOS, the web, and `exact test`.
- **Build-time web pages:** Mix `render=build` routes backed by pure `app.rs` sources with `render=client` routes backed by impure `app.rs` sources in the same web app.

### Publishing to app stores

- **iOS App Store and App Drop:** `exact build ios --release --profile app-store` (from source or via `toolchain/mobile_worker.py ios` and `--store-input`) and `exact build ios --profile app-drop` link compiled app code into an `.xcarchive` or `.ipa` and preserve its DWARF line-table symbols in `.app.dSYM` and `symbols.zip`.
- **Google Play:** `toolchain/mobile_worker.py android` and `exact build android --release --profile play --store-input ...` package a 16 KiB-aligned `libexact_app_code.so` and unstripped `.dbg` symbol metadata in the `.aab` and `symbols.zip` for every ABI declared in `host.android.abis` (`arm64-v8a`, `armeabi-v7a`).
- **Mac App Store:** `exact build macos --release --profile app-store` statically links compiled app code (no nested `AppCode.dylib`), extracts compiled library DWARF into `.dSYM.zip`, and applies the App Sandbox with `com.apple.security.network.client` only when `net.fetch` is granted (without `network.server`).

### Platform and packaging limits

- Prebuilt host packs (`--host-pack`) on Apple hosts and Windows cannot link compiled app code; omit `--host-pack` to build from source.
- Features a host does not offer at all remain unavailable on that host (for example, collections on static web and Windows, `dataActor` on Android, on Windows, and on Linux beside compiled code, and 2D `export_draw!` canvases on macOS).
- `exact dev` cannot run an app on a physical iPhone (use the Simulator, or build for the phone). `exact dev android` runs from an installed Exact toolchain without a source checkout.
