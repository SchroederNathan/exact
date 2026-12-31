const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "makeItems", "rememberItems", "readKept" };

pub const App = struct {
    held: ?exact.Table(types.Item) = null,

    pub fn deinit(self: *App, _: std.mem.Allocator) void {
        if (self.held) |*h| h.release();
        self.held = null;
    }

    pub fn makeItems(_: *App, call: *exact.Call, count: f64, tag: []const u8) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        var b = exact.TableBuilder(types.Item).init(arena);
        defer b.deinit();
        for (0..n) |i| {
            const label = std.fmt.allocPrint(arena, "{s}-{d}", .{ tag, i }) catch {
                call.fail("E_MEMORY", "out of memory");
                return;
            };
            b.push(.{
                .id = @floatFromInt(i),
                .active = (i % 2) == 0,
                .label = label,
            }) catch {
                call.fail("E_TABLE", "failed to push item");
                return;
            };
        }
        var tbl = b.finish() catch {
            call.fail("E_TABLE", "failed to build table");
            return;
        };
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn rememberItems(self: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        if (self.held) |*old| old.release();
        self.held = items.retain();
        const out = std.fmt.allocPrint(call.turnAllocator(), "kept:{d}", .{items.len()}) catch {
            call.fail("E_MEMORY", "out of memory");
            return;
        };
        call.answer(out);
    }

    pub fn readKept(self: *App, call: *exact.Call, _: f64) void {
        const tbl = self.held orelse {
            call.answer("empty");
            return;
        };
        const rows = tbl.rows() catch {
            call.fail("E_TABLE", "invalid kept table");
            return;
        };
        if (rows.len() == 0) {
            call.answer("empty");
            return;
        }
        var sum: f64 = 0;
        for (0..rows.len()) |i| sum += rows.get(i).id();
        const first = rows.get(0).label();
        const last = rows.get(rows.len() - 1).label();
        const out = std.fmt.allocPrint(
            call.turnAllocator(),
            "{d}:{d}:{s}:{s}",
            .{ rows.len(), @as(i64, @intFromFloat(sum)), first, last },
        ) catch {
            call.fail("E_MEMORY", "out of memory");
            return;
        };
        call.answer(out);
    }
};
