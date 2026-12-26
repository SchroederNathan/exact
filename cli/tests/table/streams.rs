use super::run;

/// Linux has no streams. Every other native host has one sample for each, and refuses such a plan
/// at launch.
#[test]
fn a_module_stream_read_for_each_screen_or_row_is_refused_where_it_is_declared() {
    const HOME: &str = "component Home:
  resource last = steps() as shape Steps
  view:
    text last.status
";
    let check = |host: &str, root: &str| {
        let app = format!("use {{ steps, Steps }} from \"local/meter\"\n{root}");
        let provider = b"compile_error!(\"only a build compiles Rust\");".as_slice();
        let (out, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app.as_bytes()),
                (
                    "app.json",
                    br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
                ),
                (
                    "modules/meter/module.contract",
                    b"type Steps = { status: string }\nmodule:\n  stream steps: Steps latest-value\n",
                ),
                ("modules/meter/rust/lib.rs", provider),
                ("modules/meter/windows/lib.rs", provider),
                ("modules/meter/web/index.mjs", b"export async function* steps() {}\n"),
            ],
        );
        let found = out
            .findings
            .into_iter()
            .find(|f| f.message.contains("resources.repeated-stream"));
        found.map(|f| (f.range.unwrap().line, f.message))
    };
    let routed = format!(
        "routes nav:\n  home \"/\" Home\n  notfound render=build\ncomponent App:\n  view:\n    column:\n      outlet\n{HOME}"
    );
    let rows = format!(
        "component App:\n  state ids = [1, 2]\n  view:\n    column:\n      for id in ids key=id:\n        Home()\n{HOME}"
    );
    let root = HOME.replace("Home", "App");
    for host in ["ios", "macos", "android", "windows"] {
        for (app, line) in [(&routed, 10), (&rows, 9)] {
            let (at, message) = check(host, app).unwrap_or_else(|| panic!("{host}: {app}"));
            assert_eq!(at, line, "{host}: {message}");
            assert!(message.contains("in the root component"), "{message}");
        }
        assert_eq!(check(host, &root), None, "{host}");
    }
    assert_eq!(check("web", &routed), None);
}
