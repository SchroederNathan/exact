use exact_app::{sleep, Bytes, Error, EveryStream, Stream, Table, TableBuilder};
use exact_types::{Price, Row};
use std::{sync::Mutex, time::Duration};

#[derive(Default)]
struct StreamsApp {
    feed: Mutex<Option<Stream<Price>>>,
}

exact_app::export!(StreamsApp: prices, ticks, tableStream, bytesStream, countTo, silent);

impl StreamsApp {
    async fn prices(&self, out: Stream<Price>) -> Result<(), Error> {
        out.send(Price {
            amount: 10.0,
            currency: "USD".into(),
        })
        .await?;
        sleep(Duration::from_millis(5)).await;
        out.send(Price {
            amount: 20.0,
            currency: "USD".into(),
        })
        .await?;
        out.send(Price {
            amount: 30.0,
            currency: "USD".into(),
        })
        .await?;
        // The feed stays open, as a live one does.
        *self.feed.lock().unwrap() = Some(out);
        Ok(())
    }

    async fn ticks(&self, out: EveryStream<f64>) -> Result<(), Error> {
        for n in 1..=5 {
            out.send(n as f64).await?;
        }
        out.close();
        Ok(())
    }

    async fn count_to(&self, id: String, out: EveryStream<f64>) -> Result<(), Error> {
        for n in 1..=id.len() + 2 {
            out.send(n as f64).await?;
        }
        Ok(())
    }

    async fn silent(&self, _out: Stream<f64>) -> Result<(), Error> {
        Ok(())
    }

    async fn table_stream(&self, out: Stream<Table<Row>>) -> Result<(), Error> {
        let mut b1 = TableBuilder::<Row>::new();
        b1.push(&Row {
            id: 1.0,
            label: "alpha".into(),
        });
        out.send(b1.finish()).await?;
        sleep(Duration::from_millis(5)).await;
        let mut b2 = TableBuilder::<Row>::new();
        b2.push(&Row {
            id: 1.0,
            label: "alpha".into(),
        });
        b2.push(&Row {
            id: 2.0,
            label: "beta".into(),
        });
        out.send(b2.finish()).await?;
        out.close();
        Ok(())
    }

    async fn bytes_stream(&self, out: Stream<Bytes>) -> Result<(), Error> {
        out.send(Bytes::from(&b"first"[..])).await?;
        sleep(Duration::from_millis(5)).await;
        out.send(Bytes::from(&b"stream-bytes-ok"[..])).await?;
        out.close();
        Ok(())
    }
}
