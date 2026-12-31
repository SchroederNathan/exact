use exact_app::{life, Error};

#[derive(Default)]
struct LifeApp;

exact_app::export!(LifeApp: lifeStatus, probeBgTask);

impl LifeApp {
    async fn life_status(&self) -> Result<String, Error> {
        let _stream = exact_app::life();
        Ok(match life::state() {
            life::State::Foreground => "foreground".into(),
            life::State::Background => "background".into(),
        })
    }

    async fn probe_bg_task(&self) -> Result<String, Error> {
        match life::begin_background_task("flush").await {
            Ok(task) => {
                if task.id() == 0 {
                    return Err(Error::code("E_BAD_TASK", "missing task id"));
                }
                task.end();
                Ok("life-ok".into())
            }
            Err(err) if err.code == "E_UNSUPPORTED" && err.message.contains("background") => {
                Ok("life-ok".into())
            }
            Err(err) => Err(err),
        }
    }
}
