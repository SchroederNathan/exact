//! Zig 0.15.2 SDK and runtime for compiled app code beside `app.contract` (LLP 1279 D1, D4, D6).
//! Uses Zig's explicit-state, allocator, and typed-callback idiom (without `async`).
//! Compiles natively (macOS, iOS, Android, hostless) and to freestanding wasm32 with zero imports
//! beyond `exact.read` and `exact.wake`.

const std = @import("std");
const builtin = @import("builtin");

pub const json = @import("exact_json.zig");
pub const slab = @import("exact_slab.zig");

pub const Rows = slab.Rows;

// --- ABI constants (matching app-library/tables/capabilities.toml) ---
pub const LIBRARY_VERSION: u32 = 1;
pub const SESSION: u64 = 0;
pub const WASM_LIMIT_RECORDS: usize = 4096;
pub const WASM_LIMIT_BYTES: usize = 16 * 1024 * 1024;

pub const EXPORT_SOURCE: f64 = 1;
pub const EXPORT_FUNCTION: f64 = 2;

pub const EV_OPENED: i32 = 1;
pub const EV_CALL: i32 = 2;
pub const EV_DROPPED: i32 = 3;
pub const EV_REPLY: i32 = 4;
pub const EV_REPLY_FAILED: i32 = 5;
pub const EV_KEPT: i32 = 6;

pub const WORK_ANSWER: f64 = 1;
pub const WORK_FAIL: f64 = 2;
pub const WORK_SEND: f64 = 3;
pub const WORK_KEEP: f64 = 4;
pub const WORK_RELEASE: f64 = 5;
pub const WORK_AGAIN: f64 = 6;
pub const WORK_REOPEN: f64 = 7;
pub const WORK_ANSWER_VIEW: f64 = 8;
pub const WORK_ANSWER_HANDLE: f64 = 9;

// --- C ABI structs matching app-library/abi/include/exact_library.h ---
pub const Bytes = extern struct {
    data: ?[*]const u8,
    length: usize,

    pub fn slice(self: Bytes) []const u8 {
        if (self.length == 0) return &.{};
        return self.data.?[0..self.length];
    }
};

pub const View = extern struct {
    handle: u64,
    bytes: Bytes,
};

pub const Batch = extern struct {
    records: Bytes,
    views: ?[*]const View,
    view_count: usize,
};

pub const Host = extern struct {
    opening: u64,
    context: ?*anyopaque,
    wake: ?*const fn (?*anyopaque, u64) callconv(.c) void,
};

pub const Platform = extern struct {
    java_vm: ?*anyopaque,
    class_loader: ?*anyopaque,
};

pub const DirectArg = extern union {
    view: View,
    bytes: Bytes,
    number: f64,
    boolean: u8,
};

pub const DirectFn = *const fn (?[*]const DirectArg, ?*anyopaque) callconv(.c) i32;

pub const Library = extern struct {
    version: u32,
    size: u32,
    exports: Bytes,
    functions: ?[*]const ?*const anyopaque,
    function_count: usize,
    open: *const fn (?*const Host) callconv(.c) ?*anyopaque,
    turn: *const fn (?*anyopaque, ?*const Batch, ?*Batch) callconv(.c) i32,
    release: *const fn (?*anyopaque) callconv(.c) void,
    close: *const fn (?*anyopaque) callconv(.c) void,
    drop_view: ?*const fn (u64) callconv(.c) void = null,
};

// --- Native libc-backed allocator (no Zig sysroot needed on macOS/iOS/Android) & wasm_allocator ---
const is_wasm = builtin.cpu.arch == .wasm32;

const wasm_imports = if (is_wasm) struct {
    extern "exact" fn read(handle: u64, from: usize, length: usize, into: [*]u8) i32;
    extern "exact" fn wake(opening: u64) void;
} else struct {};

const c_alloc_impl = if (!is_wasm) struct {
    extern fn malloc(n: usize) callconv(.c) ?*anyopaque;
    extern fn free(p: ?*anyopaque) callconv(.c) void;

    fn allocFn(_: *anyopaque, len: usize, alignment: std.mem.Alignment, _: usize) ?[*]u8 {
        const align_bytes = @max(alignment.toByteUnits(), @sizeOf(usize));
        const total = std.math.add(usize, len, align_bytes + @sizeOf(usize)) catch return null;
        const raw = malloc(total) orelse return null;
        const base = @intFromPtr(raw);
        const aligned = (base + @sizeOf(usize) + align_bytes - 1) & ~(align_bytes - 1);
        const header: *usize = @ptrFromInt(aligned - @sizeOf(usize));
        header.* = base;
        return @ptrFromInt(aligned);
    }
    fn resizeFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) bool {
        return false;
    }
    fn remapFn(_: *anyopaque, _: []u8, _: std.mem.Alignment, _: usize, _: usize) ?[*]u8 {
        return null;
    }
    fn freeFn(_: *anyopaque, buf: []u8, _: std.mem.Alignment, _: usize) void {
        const aligned = @intFromPtr(buf.ptr);
        const header: *usize = @ptrFromInt(aligned - @sizeOf(usize));
        free(@ptrFromInt(header.*));
    }

    const vtable: std.mem.Allocator.VTable = .{
        .alloc = allocFn,
        .resize = resizeFn,
        .remap = remapFn,
        .free = freeFn,
    };
} else struct {};

pub const allocator: std.mem.Allocator = if (is_wasm)
    std.heap.wasm_allocator
else
    .{ .ptr = undefined, .vtable = &c_alloc_impl.vtable };

fn wasmWakeTrampoline(_: ?*anyopaque, opening: u64) callconv(.c) void {
    if (is_wasm) wasm_imports.wake(opening);
}

fn readViewBytes(alloc: std.mem.Allocator, v: View) ![]const u8 {
    if (v.bytes.length == 0) return &.{};
    if (is_wasm) {
        const buf = try alloc.alloc(u8, v.bytes.length);
        if (wasm_imports.read(v.handle, 0, v.bytes.length, buf.ptr) != 0) {
            alloc.free(buf);
            return error.ViewReadFailed;
        }
        return buf;
    } else {
        return v.bytes.slice();
    }
}

// --- Public SDK types: Header, HttpReply, HttpRequest, Table(T), Kept(T), Call, Runtime ---
pub const Header = struct {
    name: []const u8,
    value: []const u8,
};

pub const HttpReply = struct {
    ok: bool,
    status: u16,
    headers: []const Header,
    body: []const u8,
    err_msg: []const u8,

    pub fn header(self: HttpReply, name: []const u8) ?[]const u8 {
        for (self.headers) |h| {
            if (std.ascii.eqlIgnoreCase(h.name, name)) return h.value;
        }
        return null;
    }

    pub fn jsonDecode(self: HttpReply, comptime T: type, alloc: std.mem.Allocator) json.Result(T) {
        return json.decode(T, alloc, self.body);
    }
};

pub const HttpCb = *const fn (*Call, HttpReply, ?*anyopaque) void;
pub const SpawnHttpCb = *const fn (*Runtime, HttpReply, ?*anyopaque) void;
pub const DropCb = *const fn (?*anyopaque) void;

pub const HttpRequest = struct {
    method: []const u8,
    url: []const u8,
    headers: std.ArrayList(Header) = .empty,
    owned_headers: std.ArrayList([]u8) = .empty,
    body_bytes: ?[]const u8 = null,
    body_owned: bool = false,
    has_timeout: bool = false,
    timeout_ms: u64 = 0,
    build_err: ?[]const u8 = null,
    alloc: std.mem.Allocator = allocator,

    pub fn deinit(self: *HttpRequest) void {
        self.headers.deinit(self.alloc);
        for (self.owned_headers.items) |s| self.alloc.free(s);
        self.owned_headers.deinit(self.alloc);
        if (self.body_owned) {
            if (self.body_bytes) |b| self.alloc.free(b);
            self.body_bytes = null;
            self.body_owned = false;
        }
    }

    pub fn header(self: *HttpRequest, name: []const u8, value: []const u8) *HttpRequest {
        self.headers.append(self.alloc, .{ .name = name, .value = value }) catch {
            self.build_err = "out of memory";
        };
        return self;
    }

    pub fn bearer(self: *HttpRequest, token: []const u8) *HttpRequest {
        const v = std.fmt.allocPrint(self.alloc, "Bearer {s}", .{token}) catch {
            self.build_err = "out of memory";
            return self;
        };
        self.owned_headers.append(self.alloc, v) catch {
            self.alloc.free(v);
            self.build_err = "out of memory";
            return self;
        };
        return self.header("Authorization", v);
    }

    pub fn body(self: *HttpRequest, bytes: []const u8) *HttpRequest {
        if (self.body_owned) {
            if (self.body_bytes) |b| self.alloc.free(b);
            self.body_owned = false;
        }
        self.body_bytes = bytes;
        return self;
    }

    pub fn jsonBody(self: *HttpRequest, val: anytype) *HttpRequest {
        switch (json.encode(self.alloc, val)) {
            .ok => |encoded| {
                if (self.body_owned) {
                    if (self.body_bytes) |b| self.alloc.free(b);
                }
                self.body_bytes = encoded;
                self.body_owned = true;
                var has_ct = false;
                for (self.headers.items) |h| {
                    if (std.ascii.eqlIgnoreCase(h.name, "content-type")) {
                        has_ct = true;
                        break;
                    }
                }
                if (!has_ct) _ = self.header("Content-Type", "application/json");
            },
            .err => |e| self.build_err = e.message,
        }
        return self;
    }

    pub fn timeoutMs(self: *HttpRequest, ms: u64) *HttpRequest {
        self.has_timeout = true;
        self.timeout_ms = if (ms > 0) ms else 1;
        return self;
    }

    pub fn noTimeout(self: *HttpRequest) *HttpRequest {
        self.has_timeout = true;
        self.timeout_ms = 0;
        return self;
    }

    pub fn send(
        self: *HttpRequest,
        call: *Call,
        ctx: ?*anyopaque,
        on_reply: HttpCb,
        on_drop: ?DropCb,
    ) void {
        defer self.deinit();
        if (self.build_err) |msg| {
            on_reply(call, .{
                .ok = false,
                .status = 0,
                .headers = &.{},
                .body = &.{},
                .err_msg = msg,
            }, ctx);
            return;
        }
        call.rt.queueHttp(call.id, self, on_reply, null, on_drop, ctx);
    }

    pub fn spawn(
        self: *HttpRequest,
        rt: *Runtime,
        ctx: ?*anyopaque,
        on_reply: SpawnHttpCb,
        on_drop: ?DropCb,
    ) void {
        defer self.deinit();
        if (self.build_err) |msg| {
            on_reply(rt, .{
                .ok = false,
                .status = 0,
                .headers = &.{},
                .body = &.{},
                .err_msg = msg,
            }, ctx);
            return;
        }
        rt.queueHttp(SESSION, self, null, on_reply, on_drop, ctx);
    }
};

pub const http = struct {
    pub fn request(method: []const u8, url: []const u8) HttpRequest {
        return .{ .method = method, .url = url };
    }
    pub fn get(url: []const u8) HttpRequest {
        return request("GET", url);
    }
    pub fn post(url: []const u8) HttpRequest {
        return request("POST", url);
    }
    pub fn put(url: []const u8) HttpRequest {
        return request("PUT", url);
    }
    pub fn patch(url: []const u8) HttpRequest {
        return request("PATCH", url);
    }
    pub fn del(url: []const u8) HttpRequest {
        return request("DELETE", url);
    }
};

const Shared = struct {
    host: Host,
    turning: bool = false,
    held_list: ?*HeldTable = null,
    free_handles: std.ArrayList(u64) = .empty,
    mu: if (!is_wasm) std.Thread.Mutex else void = if (!is_wasm) .{} else {},
    cv: if (!is_wasm) std.Thread.Condition else void = if (!is_wasm) .{} else {},

    fn lock(self: *Shared) void {
        if (!is_wasm) self.mu.lock();
    }
    fn unlock(self: *Shared) void {
        if (!is_wasm) self.mu.unlock();
    }
    fn broadcast(self: *Shared) void {
        if (!is_wasm) self.cv.broadcast();
    }
    fn wait(self: *Shared) void {
        if (!is_wasm) self.cv.wait(&self.mu);
    }
};

pub const HeldTable = struct {
    shared: *Shared,
    handle: u64,
    bytes: Bytes,
    wasm_copy: ?[]u8 = null,
    refs: usize = 1,
    pending_keep: bool = true,
    kept_sent: bool = false,
    next: ?*HeldTable = null,

    fn acquire(rt: *Runtime, view: View) *HeldTable {
        const sh = rt.shared;
        sh.lock();
        defer sh.unlock();
        var cur = sh.held_list;
        while (cur) |h| : (cur = h.next) {
            if (h.handle == view.handle) {
                h.refs += 1;
                return h;
            }
        }
        const h = allocator.create(HeldTable) catch @trap();
        h.* = .{
            .shared = sh,
            .handle = view.handle,
            .bytes = view.bytes,
            .next = sh.held_list,
        };
        sh.held_list = h;
        return h;
    }

    pub fn retain(self: *HeldTable) *HeldTable {
        self.shared.lock();
        self.refs += 1;
        self.shared.unlock();
        return self;
    }

    pub fn release(self: *HeldTable) void {
        const sh = self.shared;
        sh.lock();
        if (self.refs > 1) {
            self.refs -= 1;
            sh.unlock();
            return;
        }
        var prev: ?*HeldTable = null;
        var cur = sh.held_list;
        while (cur) |node| : (cur = node.next) {
            if (node == self) {
                if (prev) |p| p.next = node.next else sh.held_list = node.next;
                break;
            }
            prev = node;
        }
        var wake_now = false;
        if (self.kept_sent) {
            sh.free_handles.append(allocator, self.handle) catch @trap();
            wake_now = !sh.turning;
        }
        const host = sh.host;
        if (sh.held_list == null) sh.broadcast();
        sh.unlock();
        if (self.wasm_copy) |copy| allocator.free(copy);
        allocator.destroy(self);
        if (wake_now) {
            if (is_wasm) {
                wasm_imports.wake(host.opening);
            } else if (host.wake) |w| {
                w(host.context, host.opening);
            }
        }
    }

    pub fn slice(self: *HeldTable) []const u8 {
        if (self.bytes.length == 0) return &.{};
        if (is_wasm) {
            if (self.wasm_copy) |copy| return copy;
            const copy = allocator.alloc(u8, self.bytes.length) catch @trap();
            if (wasm_imports.read(self.handle, 0, self.bytes.length, copy.ptr) != 0) {
                allocator.free(copy);
                return &.{};
            }
            self.wasm_copy = copy;
            return copy;
        }
        return self.bytes.slice();
    }
};

pub fn Table(comptime T: type) type {
    return struct {
        const Self = @This();
        pub const exact_is_table = true;
        pub const RowType = T;

        owned: ?*slab.SlabBuf = null,
        held: ?*HeldTable = null,

        pub fn fromView(rt: *Runtime, view: View) Self {
            return .{ .held = HeldTable.acquire(rt, view) };
        }

        pub fn fromOwned(buf: *slab.SlabBuf) Self {
            return .{ .owned = buf };
        }

        pub fn fromSlice(alloc: std.mem.Allocator, items: []const T) !Self {
            var b = TableBuilder(T).init(alloc);
            errdefer b.deinit();
            for (items) |item| try b.push(item);
            return b.finish();
        }

        pub fn fromDirect(v: View) !Self {
            const raw = v.bytes.slice();
            if (raw.len < slab.SLAB_HEADER_BYTES) return error.InvalidTable;
            _ = try slab.openHeader(raw, T.exact_table_meta);
            if (v.handle != 0) {
                const buf: *slab.SlabBuf = @ptrFromInt(@as(usize, @intCast(v.handle)));
                if (buf.bytes.len != raw.len or buf.bytes.ptr != raw.ptr) return error.InvalidTable;
                return .{ .owned = buf.retain() };
            }
            const buf = try slab.SlabBuf.fromBytes(allocator, raw, T.exact_table_meta);
            return .{ .owned = buf };
        }

        pub fn intoDirectView(self: *Self) !View {
            if (self.owned) |buf| {
                self.owned = null;
                return .{
                    .handle = @intFromPtr(buf),
                    .bytes = .{ .data = buf.bytes.ptr, .length = buf.bytes.len },
                };
            }
            if (self.held) |h| {
                const buf = try slab.SlabBuf.fromBytes(allocator, h.slice(), T.exact_table_meta);
                h.release();
                self.held = null;
                return .{
                    .handle = @intFromPtr(buf),
                    .bytes = .{ .data = buf.bytes.ptr, .length = buf.bytes.len },
                };
            }
            return error.InvalidTable;
        }

        pub fn isValid(self: Self) bool {
            return self.owned != null or self.held != null;
        }

        pub fn retain(self: Self) Self {
            return .{
                .owned = if (self.owned) |b| b.retain() else null,
                .held = if (self.held) |h| h.retain() else null,
            };
        }

        pub fn release(self: *Self) void {
            if (self.owned) |b| {
                b.release();
                self.owned = null;
            }
            if (self.held) |h| {
                h.release();
                self.held = null;
            }
        }

        pub fn bytes(self: Self) []const u8 {
            if (self.owned) |b| return b.bytes;
            if (self.held) |h| return h.slice();
            return &.{};
        }

        pub fn rows(self: Self) !Rows(T) {
            return Rows(T).open(self.bytes());
        }

        pub fn open(self: Self) !Rows(T) {
            return self.rows();
        }

        pub fn len(self: Self) usize {
            const r = self.rows() catch return 0;
            return r.len();
        }

        pub fn toSlice(self: Self, alloc: std.mem.Allocator) ![]T {
            const r = try self.rows();
            return r.toSlice(alloc);
        }
    };
}

pub fn TableBuilder(comptime T: type) type {
    return struct {
        const Self = @This();
        inner: slab.SlabBuilder(T),

        pub fn init(alloc: std.mem.Allocator) Self {
            return .{ .inner = slab.SlabBuilder(T).init(alloc) };
        }

        pub fn deinit(self: *Self) void {
            self.inner.deinit();
        }

        pub fn push(self: *Self, row: T) !void {
            return self.inner.push(row);
        }

        pub fn finish(self: *Self) !Table(T) {
            const buf = try self.inner.finishBuf(allocator);
            return Table(T).fromOwned(buf);
        }
    };
}

const DropHook = struct {
    fn_ptr: DropCb,
    ctx: ?*anyopaque,
};

pub const Call = struct {
    id: u64,
    rt: *Runtime,
    answered: bool = false,
    drops: std.ArrayList(DropHook) = .empty,

    pub fn runtime(self: *Call) *Runtime {
        return self.rt;
    }

    pub fn turnAllocator(self: *Call) std.mem.Allocator {
        return self.rt.turn_arena.allocator();
    }

    pub fn onDrop(self: *Call, ctx: ?*anyopaque, cb: DropCb) void {
        self.drops.append(allocator, .{ .fn_ptr = cb, .ctx = ctx }) catch @trap();
    }

    pub fn answer(self: *Call, val: anytype) void {
        const T = @TypeOf(val);
        if (comptime (@typeInfo(T) == .@"struct" and @hasDecl(T, "exact_is_table"))) {
            self.answerTable(val);
            return;
        }
        if (self.answered) return;
        self.answered = true;
        var buf: std.ArrayList(u8) = .empty;
        var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
        w.listHeader(3) catch @trap();
        w.f64Val(WORK_ANSWER) catch @trap();
        w.f64Val(@floatFromInt(self.id)) catch @trap();
        slab.writeValue(&w, val) catch @trap();
        self.rt.pushWork(.{ .call_id = self.id, .kind = .record, .record = buf });
        self.rt.unlinkCall(self.id, false);
    }

    pub fn answerTable(self: *Call, tbl: anytype) void {
        if (self.answered) return;
        if (tbl.owned) |owned| {
            self.answered = true;
            var buf: std.ArrayList(u8) = .empty;
            var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
            w.listHeader(3) catch @trap();
            w.f64Val(WORK_ANSWER_VIEW) catch @trap();
            w.f64Val(@floatFromInt(self.id)) catch @trap();
            self.rt.pushWork(.{
                .call_id = self.id,
                .kind = .answer_view,
                .record = buf,
                .owned_table = owned.retain(),
            });
            self.rt.unlinkCall(self.id, false);
        } else if (tbl.held) |held| {
            self.answered = true;
            var buf: std.ArrayList(u8) = .empty;
            var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
            w.listHeader(3) catch @trap();
            w.f64Val(WORK_ANSWER_HANDLE) catch @trap();
            w.f64Val(@floatFromInt(self.id)) catch @trap();
            w.f64Val(@floatFromInt(held.handle)) catch @trap();
            self.rt.pushWork(.{
                .call_id = self.id,
                .kind = .answer_handle,
                .record = buf,
                .held_table = held.retain(),
            });
            self.rt.unlinkCall(self.id, false);
        } else {
            self.fail("E_TABLE", "cannot answer with an empty table handle");
        }
    }

    pub fn fail(self: *Call, code: []const u8, message: []const u8) void {
        if (self.answered) return;
        self.answered = true;
        var buf: std.ArrayList(u8) = .empty;
        var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
        w.listHeader(4) catch @trap();
        w.f64Val(WORK_FAIL) catch @trap();
        w.f64Val(@floatFromInt(self.id)) catch @trap();
        w.textVal(code) catch @trap();
        w.textVal(message) catch @trap();
        self.rt.pushWork(.{ .call_id = self.id, .kind = .record, .record = buf });
        self.rt.unlinkCall(self.id, false);
    }
};

const PendingReq = struct {
    call_id: u64,
    req_id: u64,
    on_call_reply: ?HttpCb,
    on_spawn_reply: ?SpawnHttpCb,
    on_drop: ?DropCb,
    ctx: ?*anyopaque,
};

const WorkKind = enum {
    record,
    send,
    answer_view,
    answer_handle,
};

const WorkItem = struct {
    call_id: u64,
    req_id: u64 = 0,
    kind: WorkKind = .record,
    record: std.ArrayList(u8),
    body: ?[]u8 = null,
    has_timeout: bool = false,
    timeout_ms: u64 = 0,
    owned_table: ?*slab.SlabBuf = null,
    held_table: ?*HeldTable = null,

    fn deinit(self: *WorkItem) void {
        self.record.deinit(allocator);
        if (self.body) |b| allocator.free(b);
        if (self.owned_table) |t| t.release();
        if (self.held_table) |h| h.release();
    }
};

pub const DispatchFn = *const fn (*Runtime, *Call, []const u8, *slab.ValReader, []const View) bool;
pub const AppOpenFn = *const fn (*Runtime) ?*anyopaque;
pub const AppCloseFn = *const fn (?*anyopaque, std.mem.Allocator) void;

pub const Hooks = struct {
    app_open: ?AppOpenFn = null,
    app_close: ?AppCloseFn = null,
    dispatch: ?DispatchFn = null,
};

pub const Runtime = struct {
    shared: *Shared,
    hooks: Hooks,
    app_ptr: ?*anyopaque = null,
    after_failure: bool = false,
    reopen_flag: bool = false,
    turn_seq: u64 = 0,
    next_req: u64 = 1,
    calls: std.ArrayList(*Call) = .empty,
    reqs: std.ArrayList(PendingReq) = .empty,
    work_queue: std.ArrayList(WorkItem) = .empty,
    turn_arena: std.heap.ArenaAllocator,
    // Output buffers alive until release().
    out_records: std.ArrayList(u8) = .empty,
    out_views: std.ArrayList(View) = .empty,
    out_bodies: std.ArrayList([]u8) = .empty,
    out_slabs: std.ArrayList(*slab.SlabBuf) = .empty,

    pub fn afterFailure(self: *const Runtime) bool {
        return self.after_failure;
    }

    pub fn reopen(self: *Runtime) void {
        self.reopen_flag = true;
    }

    pub fn app(self: *Runtime, comptime AppT: type) *AppT {
        return @ptrCast(@alignCast(self.app_ptr.?));
    }

    fn findCall(self: *Runtime, call_id: u64) ?*Call {
        for (self.calls.items) |c| {
            if (c.id == call_id) return c;
        }
        return null;
    }

    fn unlinkCall(self: *Runtime, call_id: u64, run_drops: bool) void {
        for (self.calls.items, 0..) |c, i| {
            if (c.id == call_id) {
                _ = self.calls.orderedRemove(i);
                if (run_drops) {
                    var j = c.drops.items.len;
                    while (j > 0) {
                        j -= 1;
                        const h = c.drops.items[j];
                        h.fn_ptr(h.ctx);
                    }
                }
                c.drops.deinit(allocator);
                allocator.destroy(c);
                return;
            }
        }
    }

    fn dropCall(self: *Runtime, call_id: u64) void {
        var wi: usize = 0;
        while (wi < self.work_queue.items.len) {
            if (self.work_queue.items[wi].call_id == call_id) {
                var w = self.work_queue.orderedRemove(wi);
                w.deinit();
            } else {
                wi += 1;
            }
        }
        var ri: usize = 0;
        while (ri < self.reqs.items.len) {
            if (self.reqs.items[ri].call_id == call_id) {
                const p = self.reqs.orderedRemove(ri);
                if (p.on_drop) |f| f(p.ctx);
            } else {
                ri += 1;
            }
        }
        self.unlinkCall(call_id, true);
    }

    fn pushWork(self: *Runtime, item: WorkItem) void {
        self.work_queue.append(allocator, item) catch @trap();
    }

    fn queueHttp(
        self: *Runtime,
        call_id: u64,
        req: *HttpRequest,
        on_call_reply: ?HttpCb,
        on_spawn_reply: ?SpawnHttpCb,
        on_drop: ?DropCb,
        ctx: ?*anyopaque,
    ) void {
        const req_id = self.next_req;
        self.next_req += 1;
        self.reqs.append(allocator, .{
            .call_id = call_id,
            .req_id = req_id,
            .on_call_reply = on_call_reply,
            .on_spawn_reply = on_spawn_reply,
            .on_drop = on_drop,
            .ctx = ctx,
        }) catch @trap();

        var rec: std.ArrayList(u8) = .empty;
        var w = slab.ValWriter{ .buf = &rec, .alloc = allocator };
        w.listHeader(8) catch @trap();
        w.f64Val(WORK_SEND) catch @trap();
        w.f64Val(@floatFromInt(call_id)) catch @trap();
        w.f64Val(@floatFromInt(req_id)) catch @trap();
        w.textVal(req.method) catch @trap();
        w.textVal(req.url) catch @trap();
        w.listHeader(@intCast(req.headers.items.len)) catch @trap();
        for (req.headers.items) |h| {
            w.listHeader(2) catch @trap();
            w.textVal(h.name) catch @trap();
            w.textVal(h.value) catch @trap();
        }
        var body_copy: ?[]u8 = null;
        if (req.body_bytes) |b| {
            const copy = allocator.alloc(u8, b.len) catch @trap();
            if (b.len > 0) @memcpy(copy, b);
            body_copy = copy;
        }
        self.pushWork(.{
            .call_id = call_id,
            .req_id = req_id,
            .kind = .send,
            .record = rec,
            .body = body_copy,
            .has_timeout = req.has_timeout,
            .timeout_ms = req.timeout_ms,
        });
    }

    pub fn openImpl(host: ?*const Host, hooks: Hooks) ?*anyopaque {
        const h = host orelse return null;
        const sh = allocator.create(Shared) catch return null;
        sh.* = .{ .host = h.* };
        const rt = allocator.create(Runtime) catch {
            allocator.destroy(sh);
            return null;
        };
        rt.* = .{
            .shared = sh,
            .hooks = hooks,
            .turn_arena = std.heap.ArenaAllocator.init(allocator),
        };
        return rt;
    }

    pub fn releaseImpl(raw: ?*anyopaque) void {
        const rt: *Runtime = @ptrCast(@alignCast(raw orelse return));
        rt.out_records.deinit(allocator);
        rt.out_records = .empty;
        rt.out_views.deinit(allocator);
        rt.out_views = .empty;
        for (rt.out_bodies.items) |b| allocator.free(b);
        rt.out_bodies.deinit(allocator);
        rt.out_bodies = .empty;
        for (rt.out_slabs.items) |s| s.release();
        rt.out_slabs.deinit(allocator);
        rt.out_slabs = .empty;
    }

    pub fn closeImpl(raw: ?*anyopaque) void {
        const rt: *Runtime = @ptrCast(@alignCast(raw orelse return));
        for (rt.reqs.items) |p| {
            if (p.on_drop) |f| f(p.ctx);
        }
        rt.reqs.deinit(allocator);
        while (rt.calls.items.len > 0) {
            rt.unlinkCall(rt.calls.items[0].id, true);
        }
        rt.calls.deinit(allocator);
        for (rt.work_queue.items) |*w| w.deinit();
        rt.work_queue.deinit(allocator);
        if (rt.hooks.app_close) |close_fn| close_fn(rt.app_ptr, allocator);
        rt.turn_arena.deinit();
        releaseImpl(raw);
        const sh = rt.shared;
        if (!is_wasm) {
            sh.lock();
            while (sh.held_list != null) sh.wait();
            sh.unlock();
        } else {
            while (sh.held_list) |h| {
                sh.held_list = h.next;
                if (h.wasm_copy) |copy| allocator.free(copy);
                allocator.destroy(h);
            }
        }
        sh.free_handles.deinit(allocator);
        allocator.destroy(sh);
        allocator.destroy(rt);
    }

    pub fn turnImpl(raw: ?*anyopaque, events_ptr: ?*const Batch, work_ptr: ?*Batch) i32 {
        const rt: *Runtime = @ptrCast(@alignCast(raw orelse return 2));
        const events = events_ptr orelse return 2;
        const work = work_ptr orelse return 2;
        work.* = .{
            .records = .{ .data = null, .length = 0 },
            .views = null,
            .view_count = 0,
        };
        rt.shared.lock();
        rt.shared.turning = true;
        rt.shared.unlock();
        defer {
            rt.turn_seq += 1;
            _ = rt.turn_arena.reset(.retain_capacity);
        }

        const ev_views: []const View = if (events.view_count > 0) events.views.?[0..events.view_count] else &.{};
        const arena = rt.turn_arena.allocator();

        if (events.records.length > 0) {
            var r = slab.ValReader{ .data = events.records.slice() };
            const count = r.readListLen() catch return 2;
            for (0..count) |_| {
                const fields = r.readListLen() catch return 2;
                if (fields < 1) return 2;
                const kind: i32 = @intFromFloat(r.readF64() catch return 2);
                switch (kind) {
                    EV_OPENED => {
                        if (fields != 2) return 2;
                        rt.after_failure = r.readBool() catch return 2;
                        if (rt.hooks.app_open) |open_fn| {
                            rt.app_ptr = open_fn(rt);
                        }
                    },
                    EV_CALL => {
                        if (fields != 5) return 2;
                        const call_id: u64 = @intFromFloat(r.readF64() catch return 2);
                        const source = r.readText() catch return 2;
                        const args_start = r.pos;
                        r.skip() catch return 2;
                        const args_end = r.pos;
                        const place_count = r.readListLen() catch return 2;
                        const tables = arena.alloc(View, place_count) catch return 2;
                        for (0..place_count) |t| {
                            const place: usize = @intFromFloat(r.readF64() catch return 2);
                            if (place >= ev_views.len) return 2;
                            tables[t] = ev_views[place];
                        }
                        const call = allocator.create(Call) catch return 2;
                        call.* = .{ .id = call_id, .rt = rt };
                        rt.calls.append(allocator, call) catch return 2;
                        var args_r = slab.ValReader{ .data = r.data[args_start..args_end] };
                        const ok = if (rt.hooks.dispatch) |d|
                            d(rt, call, source, &args_r, tables)
                        else
                            false;
                        if (!ok) call.fail("E_UNKNOWN", source);
                    },
                    EV_DROPPED => {
                        if (fields != 2) return 2;
                        const call_id: u64 = @intFromFloat(r.readF64() catch return 2);
                        rt.dropCall(call_id);
                    },
                    EV_REPLY => {
                        if (fields != 5) return 2;
                        const req_id: u64 = @intFromFloat(r.readF64() catch return 2);
                        const status: u16 = @intFromFloat(r.readF64() catch return 2);
                        const hcount = r.readListLen() catch return 2;
                        const hdrs = arena.alloc(Header, hcount) catch return 2;
                        for (0..hcount) |hi| {
                            const pair = r.readListLen() catch return 2;
                            if (pair != 2) return 2;
                            hdrs[hi] = .{
                                .name = r.readText() catch return 2,
                                .value = r.readText() catch return 2,
                            };
                        }
                        const place: usize = @intFromFloat(r.readF64() catch return 2);
                        if (place >= ev_views.len) return 2;
                        const body = readViewBytes(arena, ev_views[place]) catch return 2;
                        rt.deliverReply(req_id, .{
                            .ok = true,
                            .status = status,
                            .headers = hdrs,
                            .body = body,
                            .err_msg = "",
                        });
                    },
                    EV_REPLY_FAILED => {
                        if (fields != 3) return 2;
                        const req_id: u64 = @intFromFloat(r.readF64() catch return 2);
                        const reason = r.readText() catch return 2;
                        rt.deliverReply(req_id, .{
                            .ok = false,
                            .status = 0,
                            .headers = &.{},
                            .body = &.{},
                            .err_msg = reason,
                        });
                    },
                    EV_KEPT => {
                        if (fields != 3) return 2;
                        const handle: u64 = @intFromFloat(r.readF64() catch return 2);
                        const kept_ok = r.readBool() catch return 2;
                        if (!kept_ok) {
                            rt.shared.lock();
                            var cur = rt.shared.held_list;
                            while (cur) |h| : (cur = h.next) {
                                if (h.handle == handle) {
                                    h.kept_sent = false;
                                    break;
                                }
                            }
                            rt.shared.unlock();
                        }
                    },
                    else => {
                        for (1..fields) |_| r.skip() catch return 2;
                    },
                }
            }
        }

        // Flush work items into output batch. Native hosts impose no record-count or byte limit;
        // WebAssembly splits across turns under WASM_LIMIT_RECORDS / WASM_LIMIT_BYTES while
        // reserving room for pending auto-keeps.
        releaseImpl(raw);
        var w = slab.ValWriter{ .buf = &rt.out_records, .alloc = allocator };
        w.listHeader(0) catch return 2;
        var emitted: u32 = 0;
        var batch_bytes: usize = 5;
        var more = false;

        const room: usize = if (is_wasm) WASM_LIMIT_RECORDS - 1 else std.math.maxInt(u32) - 1;
        const max_bytes: usize = if (is_wasm) WASM_LIMIT_BYTES else std.math.maxInt(usize);
        var pending_keeps: usize = 0;
        if (is_wasm) {
            rt.shared.lock();
            var cur = rt.shared.held_list;
            while (cur) |h| : (cur = h.next) {
                if (h.pending_keep) pending_keeps += 1;
            }
            rt.shared.unlock();
        }
        const work_room = room -| pending_keeps;
        const keep_byte_reserve = pending_keeps * 24;

        // 1. Emit work_queue items (ANSWER, ANSWER_VIEW, ANSWER_HANDLE, FAIL, SEND).
        while (rt.work_queue.items.len > 0) {
            const item = &rt.work_queue.items[0];
            const extra_body: usize = switch (item.kind) {
                .send => if (item.body) |b| b.len else 0,
                .answer_view => if (is_wasm) (if (item.owned_table) |t| t.bytes.len else 0) else 0,
                else => 0,
            };
            const extra_bytes = item.record.items.len + extra_body + 32;
            const projected = batch_bytes + extra_bytes + keep_byte_reserve + 64;
            if (emitted >= work_room or projected > max_bytes) {
                if (emitted == 0) {
                    var dropped = rt.work_queue.orderedRemove(0);
                    defer dropped.deinit();
                    if (dropped.kind == .send) {
                        rt.deliverReply(dropped.req_id, .{
                            .ok = false,
                            .status = 0,
                            .headers = &.{},
                            .body = &.{},
                            .err_msg = "WebAssembly memory limit: payload exceeds 16 MiB batch limit",
                        });
                    } else {
                        const before = rt.out_records.items.len;
                        w.listHeader(4) catch return 2;
                        w.f64Val(WORK_FAIL) catch return 2;
                        w.f64Val(@floatFromInt(dropped.call_id)) catch return 2;
                        w.textVal("E_TOO_LARGE") catch return 2;
                        w.textVal("WebAssembly memory limit: payload exceeds 16 MiB batch limit") catch return 2;
                        batch_bytes += rt.out_records.items.len - before;
                        emitted += 1;
                    }
                    continue;
                }
                more = true;
                break;
            }
            var taken = rt.work_queue.orderedRemove(0);
            defer taken.deinit();
            const before = rt.out_records.items.len;
            rt.out_records.appendSlice(allocator, taken.record.items) catch return 2;
            switch (taken.kind) {
                .send => {
                    if (taken.body) |b| {
                        const place = rt.out_views.items.len;
                        rt.out_views.append(allocator, .{
                            .handle = 0,
                            .bytes = .{ .data = if (b.len > 0) b.ptr else null, .length = b.len },
                        }) catch return 2;
                        rt.out_bodies.append(allocator, b) catch return 2;
                        taken.body = null;
                        w.someVal() catch return 2;
                        w.f64Val(@floatFromInt(place)) catch return 2;
                        batch_bytes += b.len;
                    } else {
                        w.noneVal() catch return 2;
                    }
                    if (taken.has_timeout) {
                        w.someVal() catch return 2;
                        w.f64Val(@floatFromInt(taken.timeout_ms)) catch return 2;
                    } else {
                        w.noneVal() catch return 2;
                    }
                },
                .answer_view => {
                    const buf = taken.owned_table.?;
                    taken.owned_table = null;
                    const place = rt.out_views.items.len;
                    if (is_wasm) {
                        rt.out_views.append(allocator, .{
                            .handle = 0,
                            .bytes = .{ .data = buf.bytes.ptr, .length = buf.bytes.len },
                        }) catch return 2;
                        rt.out_slabs.append(allocator, buf) catch return 2;
                        batch_bytes += buf.bytes.len;
                    } else {
                        // Zero-copy transfer to Exact; Exact calls drop_view once.
                        rt.out_views.append(allocator, .{
                            .handle = @intFromPtr(buf),
                            .bytes = .{ .data = buf.bytes.ptr, .length = buf.bytes.len },
                        }) catch return 2;
                    }
                    w.f64Val(@floatFromInt(place)) catch return 2;
                },
                .answer_handle => {
                    // Release AFTER writing ANSWER_HANDLE: skips KEEP+RELEASE on same-turn
                    // passthrough, or emits RELEASE right after ANSWER_HANDLE if kept earlier.
                    if (taken.held_table) |h| {
                        taken.held_table = null;
                        h.release();
                    }
                },
                .record => {},
            }
            batch_bytes += rt.out_records.items.len - before;
            emitted += 1;
        }

        // 2. Collect auto-keeps (incoming tables still held past this turn) & pending releases.
        var auto_keeps: std.ArrayList(u64) = .empty;
        defer auto_keeps.deinit(allocator);
        var frees: std.ArrayList(u64) = .empty;
        defer frees.deinit(allocator);
        rt.shared.lock();
        {
            var cur = rt.shared.held_list;
            while (cur) |h| : (cur = h.next) {
                if (h.pending_keep) {
                    h.pending_keep = false;
                    h.kept_sent = true;
                    auto_keeps.append(allocator, h.handle) catch @trap();
                }
            }
            frees = rt.shared.free_handles;
            rt.shared.free_handles = .empty;
        }
        rt.shared.unlock();

        for (auto_keeps.items) |handle| {
            if (emitted >= room) break;
            w.listHeader(2) catch return 2;
            w.f64Val(WORK_KEEP) catch return 2;
            w.f64Val(@floatFromInt(handle)) catch return 2;
            emitted += 1;
        }

        var free_idx: usize = 0;
        while (free_idx < frees.items.len and emitted < room) : (free_idx += 1) {
            w.listHeader(2) catch return 2;
            w.f64Val(WORK_RELEASE) catch return 2;
            w.f64Val(@floatFromInt(frees.items[free_idx])) catch return 2;
            emitted += 1;
        }
        if (free_idx < frees.items.len) {
            more = true;
            rt.shared.lock();
            rt.shared.free_handles.appendSlice(allocator, frees.items[free_idx..]) catch @trap();
            rt.shared.unlock();
        }

        if (rt.reopen_flag) {
            rt.reopen_flag = false;
            w.listHeader(1) catch return 2;
            w.f64Val(WORK_REOPEN) catch return 2;
            emitted += 1;
        } else if (more) {
            w.listHeader(1) catch return 2;
            w.f64Val(WORK_AGAIN) catch return 2;
            emitted += 1;
        }

        rt.shared.lock();
        rt.shared.turning = false;
        const late_free = rt.shared.free_handles.items.len > 0;
        rt.shared.unlock();
        if (late_free and !more and emitted < (if (is_wasm) WASM_LIMIT_RECORDS else std.math.maxInt(u32))) {
            w.listHeader(1) catch return 2;
            w.f64Val(WORK_AGAIN) catch return 2;
            emitted += 1;
        }

        if (emitted > 0) {
            std.mem.writeInt(u32, rt.out_records.items[1..5], emitted, .little);
            work.records = .{ .data = rt.out_records.items.ptr, .length = rt.out_records.items.len };
            if (rt.out_views.items.len > 0) {
                work.views = rt.out_views.items.ptr;
                work.view_count = rt.out_views.items.len;
            }
        } else {
            rt.out_records.deinit(allocator);
            rt.out_records = .empty;
        }
        return 0;
    }

    fn deliverReply(self: *Runtime, req_id: u64, reply: HttpReply) void {
        var found: ?PendingReq = null;
        for (self.reqs.items, 0..) |p, i| {
            if (p.req_id == req_id) {
                found = self.reqs.orderedRemove(i);
                break;
            }
        }
        const hit = found orelse return;
        if (hit.call_id == SESSION) {
            if (hit.on_spawn_reply) |cb| cb(self, reply, hit.ctx);
            return;
        }
        if (self.findCall(hit.call_id)) |call| {
            if (hit.on_call_reply) |cb| cb(call, reply, hit.ctx);
        } else if (hit.on_drop) |f| {
            f(hit.ctx);
        }
    }
};

// --- Export encoding helper used by generated `exact_entry.zig` ---
pub const DirectExport = struct {
    name: []const u8,
    digest: []const u8,
    ptr: ?*const anyopaque,
};

pub fn encodeExports(sources: []const []const u8, direct: []const DirectExport) Bytes {
    var buf: std.ArrayList(u8) = .empty;
    var w = slab.ValWriter{ .buf = &buf, .alloc = allocator };
    w.listHeader(@intCast(sources.len + direct.len)) catch @trap();
    for (sources) |s| {
        w.listHeader(3) catch @trap();
        w.f64Val(EXPORT_SOURCE) catch @trap();
        w.textVal(s) catch @trap();
        w.textVal("") catch @trap();
    }
    for (direct) |d| {
        w.listHeader(3) catch @trap();
        w.f64Val(EXPORT_FUNCTION) catch @trap();
        w.textVal(d.name) catch @trap();
        w.textVal(d.digest) catch @trap();
    }
    return .{ .data = buf.items.ptr, .length = buf.items.len };
}

pub fn makeWasmHost(host: *const Host) Host {
    return .{
        .opening = host.opening,
        .context = host.context,
        .wake = wasmWakeTrampoline,
    };
}
