//! Zig gap stub for `http_transfer` (LLP 1279 D1, step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"transferOp"};

pub const App = struct {
    pub fn transferOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.fail("E_UNSUPPORTED", "http_transfer gap in Zig");
    }
};
