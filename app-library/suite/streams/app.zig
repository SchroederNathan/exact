//! Zig gap program for `streams` (LLP 1279 step 5c).
const exact = @import("exact_app");
const types = @import("exact_types");

pub const exact_sources = .{ "prices", "ticks", "tableStream", "bytesStream", "countTo", "silent" };

pub const App = struct {
    pub fn prices(_: *App, call: *exact.Call) void {
        call.answer(types.Price{ .amount = 0.0, .currency = "unsupported" });
    }
    pub fn countTo(_: *App, call: *exact.Call, _: []const u8) void {
        call.answer(@as(f64, 0.0));
    }
    pub fn silent(_: *App, call: *exact.Call) void {
        call.answer(@as(f64, 0.0));
    }
    pub fn ticks(_: *App, call: *exact.Call) void {
        call.answer(@as(f64, 0.0));
    }
    pub fn tableStream(_: *App, call: *exact.Call) void {
        var b = exact.TableBuilder(types.Row).init(call.turnAllocator());
        defer b.deinit();
        var t = b.finish() catch return;
        defer t.release();
        call.answer(t);
    }
    pub fn bytesStream(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
};
