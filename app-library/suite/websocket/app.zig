//! Zig gap stub for `websocket` (LLP 1279 D1, step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"wsOp"};

pub const App = struct {
    pub fn wsOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.fail("E_UNSUPPORTED", "websocket gap in Zig");
    }
};
