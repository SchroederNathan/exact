//! Zig gap program for `platform` (LLP 1279 step 5c).
const exact = @import("exact_app");

pub const exact_sources = .{ "probePlatform" };

pub const App = struct {
    pub fn probePlatform(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
};
