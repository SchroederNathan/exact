use super::{Answer, SendDone};
use exact_engine_api::FailureKind;
use std::sync::mpsc::{sync_channel, SyncSender};

pub(crate) struct Stream {
    channel: exact_auth_door::ActorBody,
    task: Option<Box<dyn Send>>,
    parts: Option<SyncSender<Vec<u8>>>,
    pub(crate) bearer: Option<String>,
    held: Vec<u8>,
}

impl Stream {
    pub(crate) fn new(
        (channel, task): (exact_auth_door::ActorBody, Box<dyn Send>),
        headers: &[(String, String)],
    ) -> Self {
        let bearer = headers.iter().find_map(|(name, value)| {
            name.eq_ignore_ascii_case("Authorization")
                .then(|| value.strip_prefix("Bearer "))
                .flatten()
        });
        Self {
            channel,
            task: Some(task),
            parts: None,
            bearer: bearer.map(str::to_owned),
            held: Vec::new(),
        }
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> bool {
        let Some(parts) = &self.parts else {
            return false;
        };
        let Some(bearer) = self.bearer.as_deref().map(str::as_bytes) else {
            return parts.send(bytes.to_vec()).is_ok();
        };
        // Keep only a suffix that could become the credential in the next callback.
        let mut block = std::mem::take(&mut self.held);
        block.extend_from_slice(bytes);
        if block.windows(bearer.len()).any(|w| w == bearer) {
            self.parts = None;
            return false;
        }
        let keep = (1..=block.len().min(bearer.len() - 1))
            .rev()
            .find(|&n| block.ends_with(&bearer[..n]))
            .unwrap_or(0);
        self.held = block.split_off(block.len() - keep);
        if block.len() <= 64 * 1024 {
            return block.is_empty() || parts.send(block).is_ok();
        }
        block
            .chunks(64 * 1024)
            .all(|part| parts.send(part.to_vec()).is_ok())
    }

    // Each retry shares the channel. A challenge must leave it empty for the retry.
    pub(crate) fn head(&mut self, reply: Answer, answer: SendDone) -> bool {
        if !matches!(reply, Answer::Response { status, .. } if status != 401) {
            answer(reply);
            return false;
        }
        let (parts, body) = sync_channel(4);
        let task = self.task.take().unwrap();
        if self.channel.send((body, task)).is_err() {
            answer(Answer::Failed {
                kind: FailureKind::Refused,
                message: "Account request cancelled".into(),
            });
            return false;
        }
        self.parts = Some(parts);
        answer(reply);
        true
    }

    pub(crate) fn finish(self) {
        if let Some(parts) = self.parts {
            if !self.held.is_empty() {
                let _ = parts.send(self.held);
            }
            let _ = parts.send(Vec::new());
        }
    }
}
