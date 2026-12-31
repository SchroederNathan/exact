use exact_app::{background, files, Error};
use std::time::Duration;

#[derive(Default)]
struct BackgroundApp;

exact_app::export!(BackgroundApp: scheduleWork, readWork, cancelWork, bgTick);

impl BackgroundApp {
    async fn schedule_work(&self) -> Result<String, Error> {
        let avail = background::availability().await?;
        let spec = background::TaskSpec::refresh("bgTick")
            .earliest(Duration::from_millis(5000))
            .requires_network(true);
        background::register("sync", &spec).await?;
        Ok(format!("scheduled:{}", avail.lifetime))
    }

    async fn read_work(&self) -> Result<String, Error> {
        Ok(files::private::read_string("bg-status.txt")
            .await?
            .unwrap_or_else(|| "pending".into()))
    }

    async fn cancel_work(&self) -> Result<String, Error> {
        background::unregister("sync").await?;
        Ok("cancelled".into())
    }

    async fn bg_tick(&self) -> Result<String, Error> {
        files::private::write("bg-status.txt", b"bg-done").await?;
        Ok("done".into())
    }
}
