//! Typed Zig 0.15.2 suite program for `concurrent` (LLP 1279 D2, D6).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "fastCall", "slowCall", "fanOut", "startBg", "bgState" };

const FanState = struct {
    total: usize,
    done: usize = 0,
    failed: bool = false,
    bodies: []?[]u8,
};

const FanSlot = struct {
    state: *FanState,
    index: usize,
};

fn fanStateFree(raw: ?*anyopaque) void {
    const st: *FanState = @ptrCast(@alignCast(raw orelse return));
    for (st.bodies) |maybe| {
        if (maybe) |b| exact.allocator.free(b);
    }
    exact.allocator.free(st.bodies);
    exact.allocator.destroy(st);
}

fn fanSlotFree(raw: ?*anyopaque) void {
    const slot: *FanSlot = @ptrCast(@alignCast(raw orelse return));
    exact.allocator.destroy(slot);
}

fn onSlowReply(call: *exact.Call, reply: exact.HttpReply, _: ?*anyopaque) void {
    if (!reply.ok) {
        call.fail("E_HTTP", reply.err_msg);
        return;
    }
    call.answer(reply.body);
}

fn onFanReply(call: *exact.Call, reply: exact.HttpReply, raw: ?*anyopaque) void {
    const slot: *FanSlot = @ptrCast(@alignCast(raw.?));
    const st = slot.state;
    const idx = slot.index;
    exact.allocator.destroy(slot);

    if (st.failed) return;
    if (!reply.ok) {
        st.failed = true;
        call.fail("E_HTTP", reply.err_msg);
        fanStateFree(st);
        return;
    }
    st.bodies[idx] = exact.allocator.dupe(u8, reply.body) catch {
        st.failed = true;
        call.fail("E_OOM", "out of memory");
        fanStateFree(st);
        return;
    };
    st.done += 1;
    if (st.done < st.total) return;

    const arena = call.turnAllocator();
    const answer_str: []const u8 = blk: {
        if (st.total < 35) {
            break :blk std.fmt.allocPrint(arena, "{d}", .{st.total}) catch "oom";
        }
        const a = st.bodies[0] orelse "";
        const b = st.bodies[17] orelse "";
        const c = st.bodies[34] orelse "";
        var ok = true;
        for (0..17) |i| {
            if (!std.mem.eql(u8, st.bodies[i] orelse "", a)) ok = false;
        }
        for (17..34) |i| {
            if (!std.mem.eql(u8, st.bodies[i] orelse "", b)) ok = false;
        }
        for (34..st.total) |i| {
            if (!std.mem.eql(u8, st.bodies[i] orelse "", c)) ok = false;
        }
        if (!ok) break :blk "mismatch";
        break :blk std.fmt.allocPrint(arena, "{d}:{s}:{s}:{s}", .{ st.total, a, b, c }) catch "oom";
    };
    call.answer(answer_str);
    fanStateFree(st);
}

fn onBgReply(_: *exact.Runtime, reply: exact.HttpReply, raw: ?*anyopaque) void {
    const app: *App = @ptrCast(@alignCast(raw.?));
    if (reply.ok) {
        if (app.bg) |old| exact.allocator.free(old);
        app.bg = exact.allocator.dupe(u8, reply.body) catch null;
    }
}

pub const App = struct {
    bg: ?[]u8 = null,

    pub fn deinit(self: *App, alloc: std.mem.Allocator) void {
        if (self.bg) |b| alloc.free(b);
    }

    pub fn fastCall(_: *App, call: *exact.Call, n: f64) void {
        const i: i64 = @intFromFloat(n);
        const out = std.fmt.allocPrint(call.turnAllocator(), "fast:{d}", .{i}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(out);
    }

    pub fn slowCall(_: *App, call: *exact.Call, kind: []const u8) void {
        if (std.mem.eql(u8, kind, "bad")) {
            call.fail("E_REFUSED", "bad call");
            return;
        }
        var req = exact.http.get("https://api.example.test/slow");
        req.send(call, null, onSlowReply, null);
    }

    pub fn fanOut(_: *App, call: *exact.Call, count: f64) void {
        const total: usize = if (count > 0.0) @intFromFloat(count) else 0;
        if (total == 0) {
            call.answer("0");
            return;
        }
        const st = exact.allocator.create(FanState) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        const bodies = exact.allocator.alloc(?[]u8, total) catch {
            exact.allocator.destroy(st);
            call.fail("E_OOM", "out of memory");
            return;
        };
        @memset(bodies, null);
        st.* = .{ .total = total, .bodies = bodies };
        call.onDrop(st, fanStateFree);

        const arena = call.turnAllocator();
        for (0..total) |i| {
            const group: usize = if (i < 17) 0 else if (i < 34) 1 else 2;
            const url = std.fmt.allocPrint(arena, "https://api.example.test/fan/{d}/{d}", .{ group, i }) catch {
                st.failed = true;
                call.fail("E_OOM", "out of memory");
                fanStateFree(st);
                return;
            };
            const slot = exact.allocator.create(FanSlot) catch {
                st.failed = true;
                call.fail("E_OOM", "out of memory");
                fanStateFree(st);
                return;
            };
            slot.* = .{ .state = st, .index = i };
            var req = exact.http.get(url);
            req.send(call, slot, onFanReply, fanSlotFree);
        }
    }

    pub fn startBg(self: *App, call: *exact.Call) void {
        var req = exact.http.post("https://api.example.test/bg");
        _ = req.jsonBody("audit");
        req.spawn(call.runtime(), self, onBgReply, null);
        call.answer("started");
    }

    pub fn bgState(self: *App, call: *exact.Call, _: f64) void {
        call.answer(self.bg orelse "idle");
    }
};
