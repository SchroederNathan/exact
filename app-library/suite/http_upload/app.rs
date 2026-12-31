use exact_app::{files, http, spawn, Error};

#[derive(Default)]
struct UploadApp;

exact_app::export!(UploadApp: uploadOp);

impl UploadApp {
    async fn upload_op(&self, op: String) -> Result<String, Error> {
        match op.as_str() {
            "stream" => {
                let (tx, body) = http::body_channel();
                spawn(async move {
                    let _ = tx.send(b"{\"part\":\"A-").await;
                    let _ = tx.send(b"B\"}").await;
                    tx.close();
                });
                let reply = http::post("https://api.example.test/stream-up")
                    .body_stream(body)
                    .send()
                    .await?;
                Ok(format!(
                    "{}:{}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                ))
            }
            "file" => {
                files::private::write("up.txt", b"{\"v\":123456}").await?;
                let reply = http::put("https://api.example.test/file-up")
                    .body_file("up.txt")
                    .send()
                    .await?;
                Ok(format!(
                    "{}:{}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                ))
            }
            "range" => {
                let reply = http::put("https://api.example.test/range-up")
                    .body_file_range("up.txt", 5, 6)
                    .send()
                    .await?;
                Ok(format!(
                    "{}:{}",
                    reply.status,
                    String::from_utf8_lossy(&reply.body)
                ))
            }
            "download" => {
                let saved = http::get("https://api.example.test/download")
                    .save_to_file("saved.txt")
                    .await?;
                let content = files::private::read_string("saved.txt")
                    .await?
                    .unwrap_or_default();
                Ok(format!("{}:{content}", saved.bytes_written))
            }
            other => Err(Error::code("E_BAD_OP", other)),
        }
    }
}
