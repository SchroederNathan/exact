const std = @import("std");
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "makeLarge", "measureLarge" };

const ONE_MIB: usize = 1024 * 1024;

pub const App = struct {
    pub fn makeLarge(_: *App, call: *exact.Call, count: f64) void {
        const n: usize = @intFromFloat(count);
        const arena = call.turnAllocator();
        var b = exact.TableBuilder(types.Chunk).init(arena);
        defer b.deinit();
        const body = arena.alloc(u8, ONE_MIB) catch {
            call.fail("E_MEMORY", "out of memory");
            return;
        };
        for (0..n) |i| {
            @memset(body, @as(u8, 'A') + @as(u8, @intCast(i % 26)));
            b.push(.{ .id = @floatFromInt(i), .body = body }) catch {
                call.fail("E_TABLE", "failed to push chunk");
                return;
            };
        }
        var tbl = b.finish() catch {
            call.fail("E_TABLE", "failed to build large table");
            return;
        };
        defer tbl.release();
        call.answer(tbl);
    }

    pub fn measureLarge(_: *App, call: *exact.Call, chunks: exact.Table(types.Chunk)) void {
        const rows = chunks.rows() catch {
            call.fail("E_TABLE", "invalid chunks table");
            return;
        };
        var id_sum: i64 = 0;
        var total_bytes: usize = 0;
        for (0..rows.len()) |i| {
            const row = rows.get(i);
            id_sum += @intFromFloat(row.id());
            const body = row.body();
            total_bytes += body.len;
            const want: u8 = 'A' + @as(u8, @intCast(i % 26));
            if (body.len == 0 or body[0] != want or body[body.len - 1] != want) {
                call.answer("bad");
                return;
            }
        }
        const out = std.fmt.allocPrint(
            call.turnAllocator(),
            "{d}:{d}:ok",
            .{ id_sum, total_bytes },
        ) catch {
            call.fail("E_MEMORY", "out of memory");
            return;
        };
        call.answer(out);
    }
};
