//! Zig gap program for `secrets` (LLP 1279 step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"secretOp"};

pub const App = struct {
    pub fn secretOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.answer("unsupported");
    }
};
