//! Zig gap stub for `http_upload` (LLP 1279 D1, step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"uploadOp"};

pub const App = struct {
    pub fn uploadOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.fail("E_UNSUPPORTED", "http_upload gap in Zig");
    }
};
