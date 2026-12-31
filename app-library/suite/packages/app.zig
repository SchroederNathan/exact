//! Zig gap program for `packages` (LLP 1279 step 5c).
const exact = @import("exact_app");

pub const exact_sources = .{ "probePackages", "probeRefusal" };

pub const App = struct {
    pub fn probePackages(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
    pub fn probeRefusal(_: *App, call: *exact.Call) void {
        call.answer("unsupported");
    }
};
