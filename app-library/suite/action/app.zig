//! Typed Zig 0.15.2 suite program for `action` (LLP 1279 D2, D6).
const std = @import("std");
const exact = @import("exact_app");

pub const exact_sources = .{"saveItem"};

pub const App = struct {
    pub fn saveItem(_: *App, call: *exact.Call, item: []const u8) void {
        if (std.mem.eql(u8, item, "bad")) {
            call.fail("E_REFUSED", "bad item");
            return;
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "saved:{s}", .{item}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(out);
    }
};
