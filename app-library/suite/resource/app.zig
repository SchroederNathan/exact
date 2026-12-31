//! Typed Zig 0.15.2 suite program for `resource` (LLP 1279 D2, D6).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"greet"};

pub const App = struct {
    pub fn greet(_: *App, call: *exact.Call, key: []const u8) void {
        if (std.mem.eql(u8, key, "bad")) {
            call.fail("E_REFUSED", "bad key");
            return;
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "hello:{s}", .{key}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(out);
    }
};
