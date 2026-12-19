use super::store;
use exact_engine_api::Reply;
use exact_plan::Value;

pub(super) fn fetch(store: &mut store::Store, split: usize, start: usize) -> Vec<Value> {
    let args = Value::list(vec![
        Value::Number(split as f64),
        Value::Number(start as f64),
    ]);
    let Reply::Called(Ok(bytes)) = store.call("mailWindow", &args.to_bytes()) else {
        panic!("mail window call failed")
    };
    let Value::List(rows) = Value::from_bytes(&bytes).unwrap() else {
        panic!()
    };
    rows.to_vec()
}

pub(super) fn valid_page(rows: &[Value], first: usize) -> bool {
    rows.len() == 200
        && rows.iter().enumerate().all(|(i, row)| {
            let Value::Record(fields) = row else {
                return false;
            };
            fields.first() == Some(&Value::Number((first + i) as f64))
        })
}
