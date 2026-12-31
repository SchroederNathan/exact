use exact_app::{refresh, refresher, sleep, spawn, Error, State};
use std::time::Duration;

struct RefreshApp {
    n: State<u64>,
}

impl Default for RefreshApp {
    fn default() -> Self {
        Self { n: State::new(1) }
    }
}

exact_app::export!(RefreshApp: readCounter, bumpOne, bumpAll);

impl RefreshApp {
    async fn read_counter(&self) -> Result<String, Error> {
        Ok(format!("count:{}", self.n.get()))
    }

    async fn bump_one(&self) -> Result<String, Error> {
        let next = self.n.get() + 1;
        self.n.set(next);
        refresh("readCounter");
        Ok(format!("bumped:{next}"))
    }

    async fn bump_all(&self) -> Result<String, Error> {
        let next = self.n.get() + 1;
        self.n.set(next);
        let handle = refresher();
        spawn(async move {
            sleep(Duration::from_millis(5)).await;
            handle.refresh_all();
        });
        Ok(format!("bumped-all:{next}"))
    }
}
