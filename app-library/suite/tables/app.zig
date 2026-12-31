const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "makeItems", "echoItems", "sumItems" };

pub const App = struct {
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

    pub fn echoItems(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        call.answer(items);
    }

    pub fn sumItems(_: *App, call: *exact.Call, items: exact.Table(types.Item)) void {
        const rows = items.rows() catch {
            call.fail("E_TABLE", "invalid items table");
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
