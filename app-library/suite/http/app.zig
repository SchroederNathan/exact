//! Typed Zig 0.15.2 suite program for `http` (LLP 1279 D2, D6).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{ "loadProfile", "saveItem" };

fn onProfile(call: *exact.Call, reply: exact.HttpReply, _: ?*anyopaque) void {
    if (!reply.ok) {
        call.fail("E_HTTP", reply.err_msg);
        return;
    }
    call.answer(reply.body);
}

fn onSave(call: *exact.Call, reply: exact.HttpReply, raw: ?*anyopaque) void {
    if (!reply.ok) {
        call.fail("E_HTTP", reply.err_msg);
        return;
    }
    if (raw != null) {
        call.answer(reply.body);
        return;
    }
    const tag = reply.header("x-tag") orelse "";
    const out = std.fmt.allocPrint(call.turnAllocator(), "{d}:{s}:{s}", .{ reply.status, tag, reply.body }) catch {
        call.fail("E_OOM", "out of memory");
        return;
    };
    call.answer(out);
}

pub const App = struct {
    pub fn loadProfile(_: *App, call: *exact.Call) void {
        var req = exact.http.get("https://api.example.test/profile");
        req.send(call, null, onProfile, null);
    }

    pub fn saveItem(_: *App, call: *exact.Call, kind: []const u8) void {
        if (std.mem.eql(u8, kind, "denied")) {
            var req = exact.http.get("https://denied.example.test/nope");
            req.send(call, @ptrFromInt(1), onSave, null);
            return;
        }
        var req = exact.http.post("https://api.example.test/items");
        _ = req.header("X-Client", "suite").jsonBody("tea");
        req.send(call, null, onSave, null);
    }
};
