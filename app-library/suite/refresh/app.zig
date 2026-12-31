//! Zig gap program for `refresh` (LLP 1279 step 5c).
const exact = @import("exact_app");

pub const exact_sources = .{ "readCounter", "bumpOne", "bumpAll" };

pub const App = struct {
    pub fn readCounter(_: *App, call: *exact.Call) void {
        call.answer("count:1");
    }
    pub fn bumpOne(_: *App, call: *exact.Call) void {
        call.answer("bumped:2");
    }
    pub fn bumpAll(_: *App, call: *exact.Call) void {
        call.answer("bumped-all:3");
    }
};
