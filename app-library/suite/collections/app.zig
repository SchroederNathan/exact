//! Typed Zig 0.15.2 suite program for `collections` (LLP 1279 D2, D6).
const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "normalize", "summarize", "tagNote" };

pub const App = struct {
    pub fn normalize(_: *App, call: *exact.Call, draft: []const u8) void {
        const clean = std.mem.trim(u8, draft, " \t\r\n");
        if (std.mem.eql(u8, clean, "bad")) {
            call.fail("E_REFUSED", "bad note");
            return;
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "note:{s}", .{clean}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(out);
    }

    pub fn summarize(_: *App, call: *exact.Call, chosen: []const u8) void {
        if (chosen.len == 0) {
            call.answer("none");
            return;
        }
        const out = std.fmt.allocPrint(call.turnAllocator(), "picked:{s}", .{chosen}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(out);
    }

    pub fn tagNote(_: *App, call: *exact.Call, note: types.Note) void {
        const title = std.fmt.allocPrint(call.turnAllocator(), "{s}-ok", .{note.title}) catch {
            call.fail("E_OOM", "out of memory");
            return;
        };
        call.answer(types.Note{ .id = note.id, .title = title });
    }
};
