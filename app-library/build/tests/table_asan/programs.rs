//! Test app programs for `table_asan` across C11, C++20, Zig, Laser S, and Blood.

pub(crate) const APP_C: &str = r#"#include "exact_types.h"
#include <pthread.h>
#include <stdio.h>

typedef struct {
    ItemTable held;
    pthread_t worker;
    bool has_worker;
} App;

typedef struct {
    ItemTable tbl;
} ReadJob;

static void *read_worker(void *raw) {
    ReadJob *job = (ReadJob *)raw;
    ItemRows rows;
    if (ItemTable_open(job->tbl, &rows)) {
        volatile double acc = 0.0;
        for (int iter = 0; iter < 50; iter++) {
            for (size_t i = 0; i < ItemRows_len(rows); i++) {
                ItemRow r = ItemRows_get(rows, i);
                acc += ItemRow_id(r);
            }
        }
        (void)acc;
    }
    ItemTable_release(&job->tbl);
    free(job);
    return NULL;
}

static void app_close(App *app) {
    if (app->has_worker) {
        pthread_join(app->worker, NULL);
        app->has_worker = false;
    }
    ItemTable_release(&app->held);
}

static void makeItems(App *app, exact_call *call, double count, exact_str tag) {
    (void)app;
    size_t n = count > 0.0 ? (size_t)count : 0u;
    ItemBuilder b;
    ItemBuilder_init(&b, n);
    char buf[64];
    for (size_t i = 0; i < n; i++) {
        int m = snprintf(buf, sizeof(buf), "%.*s-%zu", (int)tag.len, tag.data ? tag.data : "", i);
        Item row = { (double)i, (i % 2u) == 0u, { buf, m > 0 ? (size_t)m : 0u } };
        if (!ItemBuilder_push(&b, &row)) {
            ItemBuilder_free(&b);
            exact_fail(call, "E_TABLE", "push failed");
            return;
        }
    }
    ItemTable tbl = ItemBuilder_finish(&b);
    exact_answer_makeItems(call, tbl);
    ItemTable_release(&tbl);
}

static void echoItems(App *app, exact_call *call, ItemTable items) {
    (void)app;
    exact_answer_echoItems(call, items);
}

static void keepItems(App *app, exact_call *call, ItemTable items) {
    ItemTable_release(&app->held);
    app->held = ItemTable_retain(items);
    ReadJob *job = (ReadJob *)malloc(sizeof(ReadJob));
    job->tbl = ItemTable_retain(items);
    if (app->has_worker) {
        pthread_join(app->worker, NULL);
        app->has_worker = false;
    }
    if (pthread_create(&app->worker, NULL, read_worker, job) == 0) {
        app->has_worker = true;
    } else {
        ItemTable_release(&job->tbl);
        free(job);
    }
    exact_answer_keepItems(call, exact_str_lit("kept"));
}

static void readKept(App *app, exact_call *call) {
    ItemRows rows;
    if (!ItemTable_is_valid(app->held) || !ItemTable_open(app->held, &rows)) {
        exact_answer_readKept(call, exact_str_lit("empty"));
        return;
    }
    double sum = 0.0;
    for (size_t i = 0; i < ItemRows_len(rows); i++) sum += ItemRow_id(ItemRows_get(rows, i));
    char buf[64];
    int m = snprintf(buf, sizeof(buf), "%zu:%lld", ItemRows_len(rows), (long long)sum);
    exact_answer_readKept(call, (exact_str){ buf, m > 0 ? (size_t)m : 0u });
}

static void echoKept(App *app, exact_call *call) {
    exact_answer_echoKept(call, app->held);
}

static void makeLarge(App *app, exact_call *call, double count) {
    (void)app;
    size_t n = count > 0.0 ? (size_t)count : 0u;
    size_t one_mib = 1024u * 1024u;
    char *body = (char *)malloc(one_mib);
    ChunkBuilder b;
    ChunkBuilder_init(&b, n);
    for (size_t i = 0; i < n; i++) {
        memset(body, 'A' + (int)(i % 26u), one_mib);
        Chunk row = { (double)i, { body, one_mib } };
        if (!ChunkBuilder_push(&b, &row)) {
            free(body);
            ChunkBuilder_free(&b);
            exact_fail(call, "E_TABLE", "push failed");
            return;
        }
    }
    free(body);
    ChunkTable tbl = ChunkBuilder_finish(&b);
    exact_answer_makeLarge(call, tbl);
    ChunkTable_release(&tbl);
}

static void measureLarge(App *app, exact_call *call, ChunkTable chunks) {
    (void)app;
    ChunkRows rows;
    if (!ChunkTable_open(chunks, &rows)) {
        exact_fail(call, "E_TABLE", "open failed");
        return;
    }
    long long id_sum = 0;
    size_t total_bytes = 0u;
    for (size_t i = 0; i < ChunkRows_len(rows); i++) {
        ChunkRow r = ChunkRows_get(rows, i);
        id_sum += (long long)ChunkRow_id(r);
        exact_str b = ChunkRow_body(r);
        total_bytes += b.len;
        char want = (char)('A' + (int)(i % 26u));
        if (b.len == 0u || b.data[0] != want || b.data[b.len - 1u] != want) {
            exact_answer_measureLarge(call, exact_str_lit("bad"));
            return;
        }
    }
    char buf[64];
    int m = snprintf(buf, sizeof(buf), "%lld:%zu:ok", id_sum, total_bytes);
    exact_answer_measureLarge(call, (exact_str){ buf, m > 0 ? (size_t)m : 0u });
}

static void on_wait_reply(exact_call *call, const exact_http_reply *reply, void *ud) {
    (void)reply;
    ItemTable *held = (ItemTable *)ud;
    ItemTable_release(held);
    free(held);
    exact_answer_holdAndWait(call, exact_str_lit("replied"));
}

static void on_wait_drop(void *ud) {
    ItemTable *held = (ItemTable *)ud;
    ItemTable_release(held);
    free(held);
}

static void holdAndWait(App *app, exact_call *call, ItemTable items) {
    (void)app;
    ItemTable *held = (ItemTable *)malloc(sizeof(ItemTable));
    *held = ItemTable_retain(items);
    exact_http_req req = exact_http_get("https://api.example.test/hold");
    exact_http_send_with_drop(call, &req, on_wait_reply, on_wait_drop, held);
}

static void trapWithTable(App *app, exact_call *call, ItemTable items) {
    (void)app;
    (void)items;
    exact_fail(call, "E_TRAP", "unused");
}

static ItemTable buildItems(double count) {
    size_t n = count > 0.0 ? (size_t)count : 0u;
    ItemBuilder b;
    ItemBuilder_init(&b, n);
    char buf[32];
    for (size_t i = 0; i < n; i++) {
        int m = snprintf(buf, sizeof(buf), "d-%zu", i);
        Item row = { (double)i, (i % 2u) == 0u, { buf, m > 0 ? (size_t)m : 0u } };
        ItemBuilder_push(&b, &row);
    }
    return ItemBuilder_finish(&b);
}

static ItemTable passItems(ItemTable t) {
    return ItemTable_retain(t);
}

static double sumItems(ItemRows rows) {
    double sum = 0.0;
    for (size_t i = 0; i < ItemRows_len(rows); i++) sum += ItemRow_id(ItemRows_get(rows, i));
    return sum;
}

EXACT_EXPORT_APP(App, NULL, app_close, makeItems, echoItems, keepItems, readKept, echoKept, makeLarge, measureLarge, holdAndWait, trapWithTable);
EXACT_EXPORT_DIRECT(buildItems, passItems, sumItems);
"#;

pub(crate) const APP_CPP: &str = r#"#include "exact_types.hpp"
#include <algorithm>
#include <stdexcept>
#include <thread>

struct App {
    exact::Table<Item> held;
    std::thread worker;

    ~App() {
        if (worker.joinable()) worker.join();
    }

    exact::Task<exact::Table<Item>> makeItems(double count, std::string tag) {
        size_t n = count > 0.0 ? static_cast<size_t>(count) : 0u;
        exact::TableBuilder<Item> b(n);
        for (size_t i = 0; i < n; i++) {
            b.push(Item{ static_cast<double>(i), (i % 2u) == 0u, tag + "-" + std::to_string(i) });
        }
        auto tbl = b.finish();
        if (!tbl) co_return tbl.error();
        co_return std::move(*tbl);
    }

    exact::Task<exact::Table<Item>> echoItems(exact::Table<Item> items) {
        co_return items;
    }

    exact::Task<std::string> keepItems(exact::Table<Item> items) {
        held = items;
        if (worker.joinable()) worker.join();
        exact::Table<Item> bg = items;
        worker = std::thread([bg = std::move(bg)]() {
            bg.rows([](exact::Rows<Item> rows) {
                volatile double acc = 0.0;
                for (int iter = 0; iter < 50; iter++) {
                    for (auto r : rows) acc += r.id();
                }
                (void)acc;
            });
        });
        co_return std::string("kept");
    }

    exact::Task<std::string> readKept() {
        if (!held) co_return std::string("empty");
        co_return held.rows([](exact::Rows<Item> rows) {
            double sum = 0.0;
            for (auto r : rows) sum += r.id();
            return std::to_string(rows.size()) + ":" + std::to_string(static_cast<long long>(sum));
        });
    }

    exact::Task<exact::Table<Item>> echoKept() {
        co_return held;
    }

    exact::Task<exact::Table<Chunk>> makeLarge(double count) {
        size_t n = count > 0.0 ? static_cast<size_t>(count) : 0u;
        exact::TableBuilder<Chunk> b(n);
        std::string body(1024u * 1024u, 'A');
        for (size_t i = 0; i < n; i++) {
            char ch = static_cast<char>('A' + (i % 26u));
            std::fill(body.begin(), body.end(), ch);
            b.push(Chunk{ static_cast<double>(i), body });
        }
        auto tbl = b.finish();
        if (!tbl) co_return tbl.error();
        co_return std::move(*tbl);
    }

    exact::Task<std::string> measureLarge(exact::Table<Chunk> chunks) {
        co_return chunks.rows([](exact::Rows<Chunk> rows) -> std::string {
            long long id_sum = 0;
            size_t bytes = 0u;
            for (size_t i = 0; i < rows.size(); i++) {
                auto r = rows[i];
                id_sum += static_cast<long long>(r.id());
                auto b = r.body();
                bytes += b.size();
                char want = static_cast<char>('A' + (i % 26u));
                if (b.empty() || b.front() != want || b.back() != want) return "bad";
            }
            return std::to_string(id_sum) + ":" + std::to_string(bytes) + ":ok";
        });
    }

    exact::Task<std::string> holdAndWait(exact::Table<Item> items) {
        auto keep = items;
        auto rep = co_await exact::http::get("https://api.example.test/hold").send();
        (void)rep;
        co_return std::to_string(keep.size());
    }

    exact::Task<std::string> trapWithTable(exact::Table<Item> items) {
        exact::TableBuilder<Item> b;
        b.push(Item{ 1.0, true, "throw" });
        auto keep = items;
        (void)keep;
        throw std::runtime_error("boom");
    }
};

static exact::Result<exact::Table<Item>> buildItems(double count) {
    size_t n = count > 0.0 ? static_cast<size_t>(count) : 0u;
    exact::TableBuilder<Item> b(n);
    for (size_t i = 0; i < n; i++) {
        b.push(Item{ static_cast<double>(i), (i % 2u) == 0u, "d-" + std::to_string(i) });
    }
    return b.finish();
}

static exact::Table<Item> passItems(exact::Table<Item> t) {
    return t;
}

static double sumItems(exact::Rows<Item> rows) {
    double sum = 0.0;
    for (auto r : rows) sum += r.id();
    return sum;
}

EXACT_EXPORT(App, makeItems, echoItems, keepItems, readKept, echoKept, makeLarge, measureLarge, holdAndWait, trapWithTable);
EXACT_EXPORT_DIRECT(buildItems, passItems, sumItems);
"#;

pub(crate) const APP_ZIG: &str = r#"const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{
    "makeItems",
    "echoItems",
    "keepItems",
    "readKept",
    "echoKept",
    "makeLarge",
    "measureLarge",
    "holdAndWait",
    "trapWithTable",
};
pub const exact_direct = .{ "buildItems", "passItems", "sumItems" };

fn readWorker(tbl_in: exact.Table(types.Item)) void {
    var tbl = tbl_in;
    defer tbl.release();
    const rows = tbl.rows() catch return;
    var acc: f64 = 0.0;
    for (0..50) |_| {
        for (0..rows.len()) |i| acc += rows.get(i).id();
    }
    std.mem.doNotOptimizeAway(&acc);
}

fn onWaitReply(call: *exact.Call, _: exact.HttpReply, ud: ?*anyopaque) void {
    if (ud) |raw| {
        const box: *exact.Table(types.Item) = @ptrCast(@alignCast(raw));
        box.release();
        exact.allocator.destroy(box);
    }
    call.answer("replied");
}

fn onWaitDrop(ud: ?*anyopaque) void {
    if (ud) |raw| {
        const box: *exact.Table(types.Item) = @ptrCast(@alignCast(raw));
        box.release();
        exact.allocator.destroy(box);
    }
}

pub const App = struct {
    held: ?exact.Table(types.Item) = null,
    worker: ?std.Thread = null,

    pub fn deinit(self: *App, _: std.mem.Allocator) void {
        if (self.worker) |w| {
            w.join();
            self.worker = null;
        }
        if (self.held) |*h| {
            h.release();
            self.held = null;
        }
    }

    pub fn makeItems(_: *App, call: *exact.Call, count: f64, tag: []const u8) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        var b = exact.TableBuilder(types.Item).init(arena);
        defer b.deinit();
        for (0..n) |i| {
            const label = std.fmt.allocPrint(arena, "{s}-{d}", .{ tag, i }) catch return;
            b.push(.{ .id = @floatFromInt(i), .active = (i % 2) == 0, .label = label }) catch return;
        }
        var tbl = b.finish() catch return;
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn echoItems(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        call.answer(items);
    }

    pub fn keepItems(self: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        if (self.held) |*old| old.release();
        self.held = items.retain();
        if (self.worker) |w| {
            w.join();
            self.worker = null;
        }
        const bg = items.retain();
        self.worker = std.Thread.spawn(.{}, readWorker, .{bg}) catch blk: {
            var drop_bg = bg;
            drop_bg.release();
            break :blk null;
        };
        call.answer("kept");
    }

    pub fn readKept(self: *App, call: *exact.Call) void {
        const held = self.held orelse {
            call.answer("empty");
            return;
        };
        const rows = held.rows() catch {
            call.answer("empty");
            return;
        };
        var sum: f64 = 0.0;
        for (0..rows.len()) |i| sum += rows.get(i).id();
        const out = std.fmt.allocPrint(
            call.turnAllocator(),
            "{d}:{d}",
            .{ rows.len(), @as(i64, @intFromFloat(sum)) },
        ) catch return;
        call.answer(out);
    }

    pub fn echoKept(self: *App, call: *exact.Call) void {
        if (self.held) |h| {
            call.answer(h);
        } else {
            call.fail("E_EMPTY", "no kept table");
        }
    }

    pub fn makeLarge(_: *App, call: *exact.Call, count: f64) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        const one_mib: usize = 1024 * 1024;
        const body = arena.alloc(u8, one_mib) catch return;
        var b = exact.TableBuilder(types.Chunk).init(arena);
        defer b.deinit();
        for (0..n) |i| {
            @memset(body, @as(u8, 'A') + @as(u8, @intCast(i % 26)));
            b.push(.{ .id = @floatFromInt(i), .body = body }) catch return;
        }
        var tbl = b.finish() catch return;
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn measureLarge(_: *App, call: *exact.Call, chunks: exact.Table(types.Chunk)) void {
        const rows = chunks.rows() catch return;
        var id_sum: i64 = 0;
        var total_bytes: usize = 0;
        for (0..rows.len()) |i| {
            const r = rows.get(i);
            id_sum += @intFromFloat(r.id());
            const body = r.body();
            total_bytes += body.len;
            const want: u8 = 'A' + @as(u8, @intCast(i % 26));
            if (body.len == 0 or body[0] != want or body[body.len - 1] != want) {
                call.answer("bad");
                return;
            }
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "{d}:{d}:ok", .{ id_sum, total_bytes }) catch return;
        call.answer(out);
    }

    pub fn holdAndWait(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        const box = exact.allocator.create(exact.Table(types.Item)) catch return;
        box.* = items.retain();
        var req = exact.http.get("https://api.example.test/hold");
        req.send(call, box, onWaitReply, onWaitDrop);
    }

    pub fn trapWithTable(_: *App, call: *exact.Call, _: exact.Table(types.Item)) void {
        call.fail("E_TRAP", "unused");
    }
};

pub fn buildItems(count: f64) !exact.Table(types.Item) {
    const n: usize = @intFromFloat(count);
    var b = exact.TableBuilder(types.Item).init(exact.allocator);
    defer b.deinit();
    var buf: [32]u8 = undefined;
    for (0..n) |i| {
        const label = std.fmt.bufPrint(&buf, "d-{d}", .{i}) catch unreachable;
        try b.push(.{ .id = @floatFromInt(i), .active = (i % 2) == 0, .label = label });
    }
    return try b.finish();
}

pub fn passItems(t: exact.Table(types.Item)) exact.Table(types.Item) {
    return t.retain();
}

pub fn sumItems(rows: exact.Rows(types.Item)) f64 {
    var sum: f64 = 0.0;
    for (0..rows.len()) |i| sum += rows.get(i).id();
    return sum;
}
"#;

pub(crate) const APP_LASER: &str = r#"use exact_app
use exact_types
use text

const EXACT_SOURCES = "makeItems, echoItems, keepItems, readKept, echoKept, makeLarge, measureLarge, holdAndWait, trapWithTable"
const EXACT_DIRECT = "buildItems, passItems, sumItems"

record App:
	held: ItemTable
	pending: ItemTable

fn makeItems(edit app: App, call: u64, count: f64, tag: u8[]):
	let n = u32(count)
	var b = ItemBuilder_new()
	for i in 0..<n:
		var label: u8[+]
		label.add_all(tag)
		label.add(45)
		label.add_number(i)
		ItemBuilder_push(edit b, Item(id: f64(i), active: (i % 2) == 0, label: take(edit label))) else:
			ItemBuilder_free(b)
			exact_fail(call, "E_TABLE", "push")
			return
	let tbl = ItemBuilder_finish(b) else:
		exact_fail(call, "E_TABLE", "finish")
		return
	answer_makeItems(call, tbl)
	ItemTable_release(tbl)

fn echoItems(edit app: App, call: u64, items: ItemTable):
	answer_echoItems(call, items)

fn keepItems(edit app: App, call: u64, items: ItemTable):
	if app.held.handle != 0:
		ItemTable_release(app.held)
	app.held = ItemTable_retain(items)
	answer_keepItems(call, "kept")

fn readKept(edit app: App, call: u64):
	let rows = ItemTable_open(app.held) else:
		answer_readKept(call, "empty")
		return
	let n = ItemRows_len(rows)
	var sum: f64 = 0.0
	for i in 0..<n:
		sum += ItemRows_id(rows, i)
	var out: u8[+]
	out.add_number(n)
	out.add(58)
	out.add_number(i64(sum))
	answer_readKept(call, out)

fn echoKept(edit app: App, call: u64):
	answer_echoKept(call, app.held)

fn makeLarge(edit app: App, call: u64, count: f64):
	let n = u32(count)
	var b = ChunkBuilder_new()
	for i in 0..<n:
		let ch = u8(65 + (i % 26))
		var body: u8[+]
		body.add_many(1048576, ch)
		ChunkBuilder_push(edit b, Chunk(id: f64(i), body: take(edit body))) else:
			ChunkBuilder_free(b)
			exact_fail(call, "E_TABLE", "push")
			return
	let tbl = ChunkBuilder_finish(b) else:
		exact_fail(call, "E_TABLE", "finish")
		return
	answer_makeLarge(call, tbl)
	ChunkTable_release(tbl)

fn measureLarge(edit app: App, call: u64, chunks: ChunkTable):
	let rows = ChunkTable_open(chunks) else:
		exact_fail(call, "E_TABLE", "open")
		return
	var id_sum: i64 = 0
	var total_bytes: u64 = 0
	for i in 0..<ChunkRows_len(rows):
		id_sum += i64(ChunkRows_id(rows, i))
		let body = ChunkRows_body(rows, i)
		total_bytes += u64(body.len)
		let want = u8(65 + (i % 26))
		if body.len == 0 or body[0] != want or body[body.len - 1] != want:
			answer_measureLarge(call, "bad")
			return
	var out: u8[+]
	out.add_number(id_sum)
	out.add(58)
	out.add_number(total_bytes)
	out.add_all(":ok")
	answer_measureLarge(call, out)

fn holdAndWait(edit app: App, call: u64, items: ItemTable):
	app.pending = ItemTable_retain(items)
	http_get("https://api.example.test/hold").send(call, 1, 0)

fn on_http(edit app: App, call: u64, tag: u64, ctx: u64, reply: HttpReply):
	ItemTable_release(app.pending)
	app.pending = ItemTable(handle: 0)
	answer_holdAndWait(call, "replied")

fn on_drop(edit app: App, tag: u64, ctx: u64):
	ItemTable_release(app.pending)
	ItemTable_release(app.pending)
	app.pending = ItemTable(handle: 0)

fn trapWithTable(edit app: App, call: u64, items: ItemTable):
	app.held = ItemTable_retain(items)
	var b = ItemBuilder_new()
	let _ = ItemBuilder_push(edit b, Item(id: 1.0, active: true, label: str("trap")))
	assert false

fn buildItems(count: f64) -> ItemTable or ExactErr:
	let n = u32(count)
	var b = ItemBuilder_new()
	for i in 0..<n:
		var label: u8[+]
		label.add_all("d-")
		label.add_number(i)
		try ItemBuilder_push(edit b, Item(id: f64(i), active: (i % 2) == 0, label: take(edit label)))
	return try ItemBuilder_finish(b)

fn passItems(t: ItemTable) -> ItemTable:
	return t

fn sumItems(rows: ItemRows) -> f64:
	var sum: f64 = 0.0
	for i in 0..<ItemRows_len(rows):
		sum += ItemRows_id(rows, i)
	return sum
"#;

pub(crate) const APP_BLOOD: &str = r#"namespace app

pub const EXACT_SOURCES: str = "makeItems, echoItems, keepItems, readKept, echoKept, makeLarge, measureLarge, holdAndWait, trapWithTable"
pub const EXACT_DIRECT: str = "buildItems, passItems, sumItems"

pub struct App {
    pub held: exact_types.ItemTable
    pub pending: exact_types.ItemTable
}

pub fn app_init() -> App {
    App {
        held: exact_types.ItemTable { handle: 0 },
        pending: exact_types.ItemTable { handle: 0 },
    }
}

pub fn makeItems(mut app: App, call: exact.Call, count: f64, tag: str) needs { exact.Host } {
    let n: u32 = if count > 0.0 { count.to_u32() } else { 0 }
    let b = exact_types.ItemBuilder_new()
    let i: u32 = 0
    while i < n {
        try {
            exact_types.ItemBuilder_push(mut b, exact_types.Item { id: i.to_f64(), active: (i % 2) == 0, label: "${tag}-${i}" })?
        } catch {
            e => { exact_types.ItemBuilder_free(b); exact.fail(call, e.code, e.message); return }
        }
        i = i + 1
    }
    let tbl = try { exact_types.ItemBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_makeItems(call, tbl)
    exact_types.ItemTable_release(tbl)
}

pub fn echoItems(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    exact_types.answer_echoItems(call, items)
}

pub fn keepItems(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    if app.held.handle != 0 { exact_types.ItemTable_release(app.held) }
    app.held = exact_types.ItemTable_retain(items)
    exact_types.answer_keepItems(call, "kept")
}

pub fn readKept(mut app: App, call: exact.Call) needs { exact.Host } {
    let rows = try { exact_types.ItemTable_open(app.held)? } catch {
        _ => { exact_types.answer_readKept(call, "empty"); return }
    }
    let n = exact_types.ItemRows_len(rows)
    let sum: f64 = 0.0
    let i: u32 = 0
    while i < n {
        sum = sum + exact_types.ItemRows_id(rows, i)
        i = i + 1
    }
    let whole: i64 = sum.to_i64()
    exact_types.answer_readKept(call, "${n}:${whole}")
}

pub fn echoKept(mut app: App, call: exact.Call) needs { exact.Host } {
    exact_types.answer_echoKept(call, app.held)
}

pub fn makeLarge(mut app: App, call: exact.Call, count: f64) needs { exact.Host } {
    let n: u32 = if count > 0.0 { count.to_u32() } else { 0 }
    let b = exact_types.ChunkBuilder_new()
    let i: u32 = 0
    while i < n {
        let ch: u8 = (65 + (i % 26)).to_u8()
        let buf = std.bytes.Bytes.with_capacity(1048576)
        buf.resize(1048576, ch)
        try {
            exact_types.ChunkBuilder_push(mut b, exact_types.Chunk { id: i.to_f64(), body: buf.into_str_lossy() })?
        } catch {
            e => { exact_types.ChunkBuilder_free(b); exact.fail(call, e.code, e.message); return }
        }
        i = i + 1
    }
    let tbl = try { exact_types.ChunkBuilder_finish(b)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    exact_types.answer_makeLarge(call, tbl)
    exact_types.ChunkTable_release(tbl)
}

pub fn measureLarge(mut app: App, call: exact.Call, chunks: exact_types.ChunkTable) needs { exact.Host } {
    let rows = try { exact_types.ChunkTable_open(chunks)? } catch {
        e => { exact.fail(call, e.code, e.message); return }
    }
    let n = exact_types.ChunkRows_len(rows)
    let id_sum: i64 = 0
    let total_bytes: u64 = 0
    let i: u32 = 0
    while i < n {
        id_sum = id_sum + exact_types.ChunkRows_id(rows, i).to_i64()
        let body = exact_types.ChunkRows_body(rows, i)
        let blen = body.len()
        total_bytes = total_bytes + blen
        let want: u8 = (65 + (i % 26)).to_u8()
        if blen == 0 || body.byte(0) != want || body.byte(blen - 1) != want {
            exact_types.answer_measureLarge(call, "bad")
            return
        }
        i = i + 1
    }
    exact_types.answer_measureLarge(call, "${id_sum}:${total_bytes}:ok")
}

pub fn holdAndWait(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    app.pending = exact_types.ItemTable_retain(items)
    exact.http_send(exact.http_get("https://api.example.test/hold"), call, 1, 0)
}

pub fn on_http(mut app: App, call: exact.Call, tag: u64, ctx: u64, reply: exact.HttpReply) needs { exact.Host } {
    let _ = (tag, ctx, reply)
    exact_types.ItemTable_release(app.pending)
    app.pending = exact_types.ItemTable { handle: 0 }
    exact_types.answer_holdAndWait(call, "replied")
}

pub fn on_drop(mut app: App, tag: u64, ctx: u64) needs { exact.Host } {
    let _ = (tag, ctx)
    exact_types.ItemTable_release(app.pending)
    exact_types.ItemTable_release(app.pending)
    app.pending = exact_types.ItemTable { handle: 0 }
}

pub fn trapWithTable(mut app: App, call: exact.Call, items: exact_types.ItemTable) needs { exact.Host } {
    let _ = call
    app.held = exact_types.ItemTable_retain(items)
    let b = exact_types.ItemBuilder_new()
    try { exact_types.ItemBuilder_push(mut b, exact_types.Item { id: 1.0, active: true, label: "trap" })? } catch { _ => () }
    assert false
}

pub fn buildItems(count: f64) -> exact_types.ItemTable needs { exact.Host } fails { exact.Error } {
    let n: u32 = if count > 0.0 { count.to_u32() } else { 0 }
    let b = exact_types.ItemBuilder_new()
    let i: u32 = 0
    while i < n {
        exact_types.ItemBuilder_push(mut b, exact_types.Item { id: i.to_f64(), active: (i % 2) == 0, label: "d-${i}" })?
        i = i + 1
    }
    exact_types.ItemBuilder_finish(b)?
}

pub fn passItems(t: exact_types.ItemTable) -> exact_types.ItemTable {
    t
}

pub fn sumItems(rows: exact_types.ItemRows) -> f64 needs { exact.Host } {
    let sum: f64 = 0.0
    let n = exact_types.ItemRows_len(rows)
    let i: u32 = 0
    while i < n {
        sum = sum + exact_types.ItemRows_id(rows, i)
        i = i + 1
    }
    sum
}
"#;
