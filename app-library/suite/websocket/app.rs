use exact_app::{socket, Error};
use std::cell::RefCell;

#[derive(Default)]
struct WsApp {
    kept: RefCell<Option<socket::Socket>>,
}

exact_app::export!(WsApp: wsOp);

impl WsApp {
    async fn ws_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "open" => {
                let sock = socket::connect("wss://chat.example.test/live")
                    .protocol("chat.v1")
                    .await?;
                let proto = sock.protocol().to_owned();
                let first = match sock.recv().await? {
                    Some(socket::Message::Text(t)) => t,
                    other => return Err(Error::code("E_MSG", format!("unexpected: {other:?}"))),
                };
                *self.kept.borrow_mut() = Some(sock);
                Ok(format!("{proto}:{first}"))
            }
            "exchange" => {
                let sock = self
                    .kept
                    .borrow_mut()
                    .take()
                    .ok_or_else(|| Error::code("E_STATE", "no open socket"))?;
                sock.send_text("ping-from-app").await?;
                let second = match sock.recv().await? {
                    Some(socket::Message::Text(t)) => t,
                    other => return Err(Error::code("E_MSG", format!("unexpected: {other:?}"))),
                };
                *self.kept.borrow_mut() = Some(sock);
                Ok(second)
            }
            "close" => {
                let sock = self
                    .kept
                    .borrow_mut()
                    .take()
                    .ok_or_else(|| Error::code("E_STATE", "no open socket"))?;
                let info = sock.close(4001, "done").await?;
                Ok(format!("closed:{}:{}", info.code, info.reason))
            }
            "denied" => match socket::connect("wss://evil.example.test/nope").await {
                Ok(_) => Err(Error::code("E_UNEXPECTED", "denied socket succeeded")),
                Err(_) => Ok("denied".into()),
            },
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
