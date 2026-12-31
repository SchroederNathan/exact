use exact_app::{files, http, Error};

#[derive(Default)]
struct TransferApp;

exact_app::export!(TransferApp: transferOp);

impl TransferApp {
    async fn transfer_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "start" => {
                let mut events = http::transfer_events();
                let info = http::background_download(
                    "https://api.example.test/archive.bin",
                    "archive.bin",
                )
                .id("bg-1")
                .start()
                .await?;
                if info.state == http::TransferState::Completed {
                    return Ok(format!(
                        "{}:{}:{}",
                        info.id,
                        info.status.unwrap_or(200),
                        info.bytes_done
                    ));
                }
                while let Some(ev) = events.next().await {
                    match ev {
                        http::TransferEvent::Completed {
                            id,
                            status,
                            bytes_done,
                            ..
                        } if id == "bg-1" => {
                            return Ok(format!("{id}:{status}:{bytes_done}"));
                        }
                        http::TransferEvent::Failed { id, error } if id == "bg-1" => {
                            return Err(Error::code("E_TRANSFER", error));
                        }
                        _ => {}
                    }
                }
                Err(Error::code("E_TRANSFER", "transfer stream ended"))
            }
            "find" => {
                let found = http::background_transfer("bg-1")
                    .await?
                    .ok_or_else(|| Error::code("E_MISSING", "bg-1 missing after reload"))?;
                let list = http::background_transfers().await?;
                if !list.iter().any(|t| t.id == "bg-1") {
                    return Err(Error::code("E_MISSING", "bg-1 missing from list"));
                }
                let state = match found.state {
                    http::TransferState::Completed => "completed",
                    http::TransferState::Running => "running",
                    http::TransferState::Queued => "queued",
                    http::TransferState::Failed => "failed",
                    http::TransferState::Cancelled => "cancelled",
                };
                let body = files::private::read_string("archive.bin")
                    .await?
                    .unwrap_or_default();
                Ok(format!("found:{state}:{body}"))
            }
            "cancel" => {
                let _ = http::background_download("https://api.example.test/slow.bin", "slow.bin")
                    .id("bg-2")
                    .start()
                    .await?;
                let ok = http::cancel_background_transfer("bg-2").await?;
                if !ok {
                    return Err(Error::code("E_CANCEL", "cancel returned false"));
                }
                let found = http::background_transfer("bg-2").await?;
                if found.as_ref().map(|t| t.state) != Some(http::TransferState::Cancelled) {
                    return Err(Error::code("E_CANCEL", "transfer not marked cancelled"));
                }
                Ok("cancelled".into())
            }
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
