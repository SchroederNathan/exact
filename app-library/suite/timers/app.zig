//! Zig gap program for `timers` (LLP 1279 step 5).
const exact = @import("exact_app");

pub const exact_sources = .{ "waitFor", "raceTimeout", "checkClock" };

pub const App = struct {
    pub fn waitFor(_: *App, call: *exact.Call, _: f64) void {
        call.answer("unsupported");
    }
    pub fn raceTimeout(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
    pub fn checkClock(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
};
