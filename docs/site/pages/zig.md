# Write app logic in Zig

An app's `app.zig` holds Zig functions that Contract calls by name, as it calls [`app.ts`](typescript.md) and [`app.rs`](rust.md). Exact compiles `app.zig` to machine code on macOS, iOS, watchOS, widgets, Android, Linux, and Windows, and to WebAssembly on the web. An app with `app.zig` and no `app.ts` contains no JavaScript engine.

Use it when you want Zig's explicit allocators, comptime generic tables and JSON codecs, small freestanding WebAssembly binaries, or existing Zig modules. An app can combine `app.zig` with `app.ts` and other compiled languages; each source or direct function lives in one file.

`app.zig` changes only with a new release of the app. If a function has to change in an [update over the air](../../@main/toolchain/guides/app.md#opt-a-build-into-signed-updates), write that function in `app.ts`.

## Write a function

In this example, one resource lists trips, a second one summarizes them over a zero-copy table, and a button adds a trip.

Create `app.json`, `app.contract`, and `app.zig` in a new folder called `trips`.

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

```zig app.zig
const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "trips", "summarize", "addTrip" };

pub const App = struct {
    added: std.ArrayList(types.Trip) = .empty,

    pub fn deinit(self: *App, alloc: std.mem.Allocator) void {
        for (self.added.items) |t| alloc.free(t.name);
        self.added.deinit(alloc);
    }

    pub fn trips(self: *App, call: *exact.Call) void {
        var b = exact.TableBuilder(types.Trip).init(call.turnAllocator());
        defer b.deinit();
        b.push(.{ .name = "Harbor", .km = 4.0, .minutes = 14.0 }) catch return;
        b.push(.{ .name = "Forest", .km = 18.0, .minutes = 52.0 }) catch return;
        for (self.added.items) |t| b.push(t) catch return;
        var tbl = b.finish() catch {
            call.fail("E_TABLE", "failed to build trips");
            return;
        };
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn summarize(_: *App, call: *exact.Call, table: exact.Table(types.Trip), least: f64) void {
        const rows = table.open() catch {
            call.fail("E_TABLE", "invalid table");
            return;
        };
        var out = types.Summary{ .count = 0.0, .km = 0.0, .fastest = "none" };
        var best: f64 = 0.0;
        for (0..rows.len()) |i| {
            const trip = rows.get(i);
            if (trip.km() < least) continue;
            out.count += 1.0;
            out.km += trip.km();
            const speed = trip.km() / trip.minutes();
            if (speed > best) {
                best = speed;
                out.fastest = trip.name();
            }
        }
        call.answer(out);
    }

    pub fn addTrip(self: *App, call: *exact.Call, name: []const u8, km: f64) void {
        const clean = std.mem.trim(u8, name, " \t\r\n");
        if (clean.len == 0) {
            call.fail("E_EMPTY", "A name is required");
            return;
        }
        const owned = exact.allocator.dupe(u8, clean) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        self.added.append(exact.allocator, .{ .name = owned, .km = km, .minutes = 30.0 }) catch {
            exact.allocator.free(owned);
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(types.Saved{ .name = owned });
    }
};
```

You need Zig `0.15.2` (Exact checks the version and refuses mismatches without downloading a compiler; install from `https://ziglang.org/download/` or set `EXACT_ZIG`) and a clone of the Exact repository. After [building the CLI](start.md), run:

```sh
target/debug/exact dev macos ../trips
```

The window shows **Trips: 2, 22 km, fastest: Forest**. Select **Only long trips** to see **Trips: 1, 18 km**. Select **Add 12 km** with an empty field to see **Not saved: E_EMPTY**. When you save an edit of `app.zig`, the app restarts with the new code on the same screen.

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

- `@import("exact_app")` provides the Zig SDK and `@import("exact_types")` is generated from `app.contract`.
- `pub const exact_sources = .{ "trips", "summarize", "addTrip" };` starts in column 1 and names each source as Contract spells it.
- Each source is a method on `pub const App` receiving `*exact.Call` and answering immediately with `call.answer(value)` or asynchronously from a callback.
- `exact check` type-checks `app.zig` against `exact_types` using `zig build-lib -fno-emit-bin`.

## Match the types

| Contract | Zig `0.15.2` |
| --- | --- |
| `string` | `[]const u8` |
| `number` | `f64` |
| `bool` | `bool` |
| `unit` | `void` |
| `T?` | `?T` |
| `type Trip = { .. }` | `pub const Trip = struct { .. }`, with Contract field names and defaults |
| `enum Size = Small \| Large` | `pub const Size = enum(u32) { small, large }` |
| `enum Draft = Clean \| Editing(text: string)` | `pub const Draft = union(enum) { Clean: void, Editing: struct { .. } }` |
| `T[]` (flat record) | `exact.Table(T)` as both parameter and result (zero-copy IBSL v1) |
| `T[]` (other element) | `[]const T` |

`exact.Table(T)` is reference-counted and thread-safe. Table parameters passed into a source or direct function are borrowed for that call; call `const kept = table.retain()` to keep a table past the call or pass it to `std.Thread`, and pair every `retain()` or `TableBuilder(T).finish()` with `defer tbl.release()` (except a direct function's return value, which transfers ownership to Exact). `try table.open()` opens zero-copy `exact.Rows(T)` in place, `call.answer(table)` borrows and returns without a copy on native hosts (passing a received table straight through without copying), and closing the runtime waits for background threads to release any retained tables. Build a table of any size on native hosts (up to 16 MiB on the web) with `exact.TableBuilder(T)`.

## Keep values between calls

`App` is created when the library opens (calling `App.init(rt)` if declared, otherwise `.{}`) and torn down with `App.deinit(alloc)` when the session closes or the person signs out of an Exact-managed account. Use `call.turnAllocator()` for per-turn scratch allocations and `exact.allocator` for state that outlives a turn. Do not store per-account state in file-level `var`s.

## Send a request

List each server under `grants` in `app.json`. Zig 0.15.2 uses explicit state and typed callbacks without `async`:

```zig
fn onNotes(call: *exact.Call, reply: exact.HttpReply, _: ?*anyopaque) void {
    if (!reply.ok) {
        call.fail("E_HTTP", reply.err_msg);
        return;
    }
    switch (reply.jsonDecode([]const types.Note, call.turnAllocator())) {
        .ok => |items| {
            var b = exact.TableBuilder(types.Note).init(call.turnAllocator());
            defer b.deinit();
            for (items) |n| b.push(n) catch {
                call.fail("E_TABLE", "failed to push note");
                return;
            };
            var tbl = b.finish() catch {
                call.fail("E_TABLE", "failed to finish notes");
                return;
            };
            defer tbl.release();
            call.answer(tbl);
        },
        .err => |e| call.fail(e.code, e.message),
    }
}

pub fn notes(_: *App, call: *exact.Call) void {
    var req = exact.http.get(NOTES_URL);
    req.send(call, null, onNotes, null);
}
```

- `exact.http.get`, `post`, `put`, `patch`, `del`, and `request(method, url)` build requests with `.header(k, v)`, `.bearer(token)`, `.body(bytes)`, `.jsonBody(val)`, `.timeoutMs(ms)`, and `.noTimeout()`.
- `req.send(call, ctx, onReply, onDrop)` ties a request to `call`. If the caller drops `call`, Exact cancels in-flight requests and runs `onDrop` and any `call.onDrop(ctx, cb)` cleanup hooks.
- `req.spawn(call.runtime(), ctx, onReply, onDrop)` starts session-owned work that outlives the calling source and stops when the library closes.
- `reply.jsonDecode(T, alloc)` and `exact.json.encode(alloc, val)` implement strict RFC 8259 JSON with Contract defaults, duplicate-key refusal, and RFC 6901 error paths (`E_JSON`).

## Sibling files, modules, and flags

Sibling `.zig` files in the app directory can be imported directly with `@import("helper.zig")`. Configure named Zig modules, C sources, include directories, static archives, and compiler flags under `"code.zig"` in `app.json`:

```json app.json
{
  "code": {
    "zig": {
      "libraries": [
        { "name": "pricing", "path": "vendor/pricing.zig" },
        "lib/libcalc.a"
      ],
      "includes": ["include"],
      "flags": ["-freference-trace"]
    }
  }
}
```

Host keys (`macos`, `ios`, `watchos`, `android`, `linux`, `windows`, `web`) append to the top-level lists for that host.

## Call Zig from TypeScript

Export synchronous direct functions with `pub const exact_direct = .{"total"};`. They accept `f64`, `bool`, `[]const u8`, `exact.Rows(types.Record)`, and `exact.Table(types.Record)`, and return `f64`, `bool`, `exact.Table(types.Record)`, a flat record, or an error union `!T`. Returning `exact.Table(types.Record)` hands the table to Exact without copying on native hosts (`drop_view`):

```zig app.zig
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_direct = .{"total"};

pub fn total(orders: exact.Rows(types.Order), least: f64) types.Total {
    var out = types.Total{ .amount = 0.0, .orders = 0.0 };
    for (0..orders.len()) |i| {
        const order = orders.get(i);
        if (order.price() >= least) {
            out.amount += order.price() * order.quantity();
            out.orders += 1.0;
        }
    }
    return out;
}
```

Returning an error from `!T` throws a JavaScript error in `app.ts`.

## Where it runs

| Host | `app.zig` |
| --- | --- |
| Mac, iPhone, Apple Watch, widgets, Android, Linux, Windows, web | Yes |
| `exact test`, `exact test web` | Yes |
