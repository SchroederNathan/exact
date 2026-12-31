//! Zig gap stub for `http_stream` (LLP 1279 D1, step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"streamOp"};

pub const App = struct {
    pub fn streamOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.fail("E_UNSUPPORTED", "http_stream gap in Zig");
    }
};
