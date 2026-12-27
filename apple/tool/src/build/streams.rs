//! Link the reader of `event_streams` (LLP 1016.000 D3).
use super::core_product::Selected;
use std::path::PathBuf;

pub const SOURCE: &str = "apple/streams/EventStreams.swift";
pub const SOCKET_SOURCE: &str = "apple/streams/SocketStream.swift";

/// Whether a row of `Manifest::native_streams` opens a WebSocket.
pub fn sockets(rows: &str) -> bool {
    rows.lines().any(|row| row.ends_with(" socket"))
}

impl Selected {
    pub(super) fn link_streams(
        &self,
        prefix: &str,
        header: &mut String,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        if !self.config.event_streams.is_empty() {
            let rows = &self.config.event_streams;
            register(prefix, rows, header, registry);
            sources.push(crate::root().join(SOURCE));
            if sockets(rows) {
                sources.push(crate::root().join(SOCKET_SOURCE));
            }
        }
    }
}

pub fn register(prefix: &str, rows: &str, header: &mut String, registry: &mut String) {
    *header += &format!(
        "bool {prefix}take_streams(void *, void *, void (*)(void *, uint32_t, uint64_t, uint32_t, uint32_t, const uint8_t *, size_t));\n\
         bool {prefix}stream_input(void *, uint64_t, uint32_t, uint16_t, const uint8_t *, size_t, double);\n"
    );
    *registry += &format!(
        "let takeEventStreams = {prefix}take_streams\nlet sendEventStream = {prefix}stream_input\n"
    );
    if !sockets(rows) {
        *registry += "@inline(__always) func webSocket(_: EventStreams, _: UInt64, _: Duration) -> StreamConnection? { nil }\n";
    }
}
