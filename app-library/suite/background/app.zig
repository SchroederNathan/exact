//! Zig gap program for `background` (LLP 1279 step 5).
const exact = @import("exact_app");

pub const exact_sources = .{ "scheduleWork", "readWork", "cancelWork", "bgTick" };

pub const App = struct {
    pub fn scheduleWork(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
    pub fn readWork(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
    pub fn cancelWork(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
    pub fn bgTick(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
};
