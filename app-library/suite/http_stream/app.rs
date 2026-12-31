use exact_app::{http, Error};
use std::cell::RefCell;

#[derive(Default)]
struct StreamApp {
    kept: RefCell<Option<http::StreamReply>>,
}

exact_app::export!(StreamApp: streamOp);

impl StreamApp {
    async fn stream_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "open" => {
                let mut reply = http::get("https://api.example.test/stream").open().await?;
                let mode = reply.header("x-mode").unwrap_or("").to_owned();
                let first = reply.chunk().await?.unwrap_or_default();
                let first_str = String::from_utf8_lossy(&first).into_owned();
                let status = reply.status;
                *self.kept.borrow_mut() = Some(reply);
                Ok(format!("{status}:{mode}:{first_str}"))
            }
            "next" => {
                let mut reply = self
                    .kept
                    .borrow_mut()
                    .take()
                    .ok_or_else(|| Error::code("E_STATE", "no open stream"))?;
                let part = reply.chunk().await?.unwrap_or_default();
                let text = String::from_utf8_lossy(&part).into_owned();
                *self.kept.borrow_mut() = Some(reply);
                Ok(text)
            }
            "rest" => {
                let mut reply = self
                    .kept
                    .borrow_mut()
                    .take()
                    .ok_or_else(|| Error::code("E_STATE", "no open stream"))?;
                let mut out = String::new();
                while let Some(part) = reply.chunk().await? {
                    out.push_str(&String::from_utf8_lossy(&part));
                }
                Ok(format!("{out}:eof"))
            }
            "whole" => {
                let reply = http::get("https://api.example.test/stream").send().await?;
                Ok(format!(
                    "{}:{}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                ))
            }
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
