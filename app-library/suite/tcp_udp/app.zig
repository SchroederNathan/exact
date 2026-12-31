//! Zig gap stub for `tcp_udp` (LLP 1279 D1, step 5).
const exact = @import("exact_app");

pub const exact_sources = .{"netOp"};

pub const App = struct {
    pub fn netOp(_: *App, call: *exact.Call, _: []const u8) void {
        call.fail("E_UNSUPPORTED", "tcp_udp gap in Zig");
    }
};
