//! The connections that the host opens for `event_streams` (LLP 1016.000 D12).
use crate::Session;
use exact_core_engine::{StreamCommand, StreamInput};
use exact_engine_api::Engine;

impl Session {
    /// The commands of the engine, after the turns that a new stream needs. Each one is a kind and
    /// a connection. Kind 0 opens it, and gives its silent limit and the wait before it in
    /// milliseconds, then a length and the request: the address and each header's name and value,
    /// with a zero byte between them. Kind 1 asks for the next bytes, and 2 closes the connection.
    pub fn take_streams(&mut self, now_ms: u64) -> Vec<u8> {
        let mut frame = Vec::new();
        loop {
            let turn = self.engine.next_turn_index();
            for command in self.engine.take_stream_commands() {
                encode(command, &mut frame);
            }
            if self.engine.next_turn_index() == turn {
                return frame;
            }
            self.pump_loader(now_ms);
        }
    }

    /// Run what one input of connection `id` causes.
    pub fn stream_input(&mut self, id: u64, input: StreamInput<'_>, now_ms: u64) {
        self.engine.stream_input(id, input, now_ms as f64);
        self.pump_loader(now_ms);
    }
}

fn encode(command: StreamCommand, frame: &mut Vec<u8>) {
    let mut head = |kind: u8, id: u64| {
        frame.push(kind);
        frame.extend(id.to_le_bytes());
    };
    match command {
        StreamCommand::Start {
            id,
            url,
            headers,
            idle_ms,
            wait_ms,
        } => {
            head(0, id);
            let mut request = url;
            for (name, value) in &headers {
                request.extend(["\0", name, "\0", value]);
            }
            for number in [idle_ms, wait_ms, request.len() as u32] {
                frame.extend(number.to_le_bytes());
            }
            frame.extend(request.as_bytes());
        }
        StreamCommand::Read(id) => head(1, id),
        StreamCommand::Stop(id) => head(2, id),
    }
}
