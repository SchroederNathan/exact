//! Zig gap program for `files` (LLP 1279 step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"fileOp"};

pub const App = struct {
    pub fn fileOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.answer("unsupported");
    }
};
