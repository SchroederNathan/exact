//! `exactTime()` is a device fact: any component reads the app's one clock.
use crate::exact_runner::{DataError, DataSource, Event, Kernel, Runner, Value};
use exact_engine_api::Verdict;

const APP: &str = r#"routes nav:
  home "/" Home:
    day "/day/:id" Day

component App:
  view:
    main:
      outlet

component Home:
  resource clock = exactTime()
  view:
    column:
      text `${clock.epochAtZero}` testId="home"
      for id in ["a", "b"] key=id:
        Row(id=id)

component Row(id: string):
  resource clock = exactTime()
  view:
    text `${clock.utcOffset}` testId=id

component Day(id: string):
  resource clock = exactTime()
  state saved = 0
  action save:
    saved = clock.epochAtZero + performanceNow()
  view:
    button "Save" press=save testId="save"
    text `${id} ${clock.utcOffset} ${saved}` testId="day"
"#;

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("the clock reached data: {source}")
    }
}

#[test]
fn a_screen_and_a_row_read_the_apps_clock() {
    let plan = contract::compile(APP).unwrap();
    assert_eq!(plan.resources.len(), 3, "one for each component");
    let kernel = Kernel::with_monospace();
    let mut runner = Runner::boot(plan, NoData, kernel, Default::default(), "/day/x").unwrap();
    assert_eq!(runner.engine.set_time(5000.0, 60.0), Verdict::Accepted);
    let save = runner.kernel().find_by_test_id("save")[0];
    runner.dispatch(save, Event::Press).unwrap();
    let text = |id: &str| {
        let key = runner.kernel().find_by_test_id(id)[0];
        let node = runner.kernel().node_by_key(key).unwrap();
        node.props
            .str(exact_kernel_style::PropId::Text)
            .unwrap()
            .to_string()
    };
    assert_eq!(text("home"), "5000");
    assert_eq!(text("a"), "60");
    assert_eq!(text("b"), "60");
    assert_eq!(text("day"), "x 60 5000");
}

#[test]
fn a_screen_is_told_what_to_do_with_a_fact_it_cannot_read() {
    for (read, said) in [
        ("exactTime() when id != \"\"", "Remove `when` from `clock`"),
        (
            "exactDelivery()",
            "Declare `clock` in the root, and `provide` its value",
        ),
    ] {
        let source = format!(
            "routes nav:\n  home \"/\":\n    day \"/day/:id\" Day\ntype Fact = {{ version: string }}\ncomponent App:\n  view:\n    outlet\ncomponent Day(id: string):\n  resource clock = {read}{}\n  view:\n    text id\n",
            if read.starts_with("exactTime") { "" } else { " as shape Fact" }
        );
        let error = contract::compile(&source).unwrap_err();
        assert_eq!(error.id, "lower-resource-for-source", "{error}");
        assert!(error.message.contains(said), "{error}");
    }
}
