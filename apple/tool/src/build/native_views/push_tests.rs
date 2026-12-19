//! A reusable iOS host gets its answer from the selected registration.
use super::*;

#[test]
fn push_requires_selected_ios_calls_even_with_an_installed_host() {
    let emit = |packages: &Packages, mode, mac| {
        let mut text = String::new();
        packages.emit_registration(&mut text, mode, mac);
        text
    };
    let mut packages = Packages::default();
    let installed = Composition::Installed(Path::new("sdk"));
    let selected = "func exactReceivesPush() -> Bool { true }";
    let refused = "func exactReceivesPush() -> Bool { false }";
    assert!(!emit(&packages, Composition::Embedded, false).contains("exactReceivesPush"));
    assert!(emit(&packages, installed, false).contains(refused));
    packages.remote_notifications = true;
    assert!(!packages.receives_push());
    packages.calls = true;
    assert!(emit(&packages, Composition::Embedded, false).contains(selected));
    for mode in [Composition::Development, installed] {
        let output = emit(&packages, mode, false);
        assert!(output.contains(&format!("@inline(never) public {selected}")));
        assert!(!emit(&packages, mode, true).contains("exactReceivesPush"));
    }
    packages.remote_notifications = false;
    packages.enable_installed_abi();
    assert!(emit(&packages, Composition::Development, false).contains(refused));
}

#[test]
fn an_ios_registration_provider_requires_the_push_grant() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/alerts");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires notifications.push\n  async token() -> string\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use token from "local/alerts"
component App:
  mutation value as shape string
  action register:
    send value = token()
  view:
    button "Register" press=register
"#,
    )
    .unwrap();
    let mut manifest = serde_json::json!({
        "app":{"id":"dev.exact.alerts","name":"Alerts"},"packages":["local/alerts"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert!(!ios(&plan, root).unwrap().remote_notifications);
    manifest["grants"] = serde_json::json!(["notifications.push"]);
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    assert!(!ios(&plan, root).unwrap().remote_notifications);
    plan = contract::compile_path(&entry).unwrap();
    assert!(ios(&plan, root).unwrap().remote_notifications);
    manifest["grants"] = serde_json::json!([]);
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    assert!(ios(&plan, root)
        .err()
        .unwrap()
        .contains("notifications.push"));
}

#[cfg(target_os = "macos")]
#[test]
fn remote_tap_checks_the_trigger_envelope_and_bounded_receipt_window() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("main.swift");
    let mut code =
        include_str!("../../../../../modules/apple-runtime/RemoteNotifications.swift").to_owned();
    code.push_str(
        r#"
func tap(_ info: [AnyHashable: Any], remote: Bool = true, opened: Bool = true,
         id: String = "receipt", date: Int = 1) -> ExactRemoteTap? {
  ExactRemoteTap(remote: remote, opened: opened, request: id,
            date: Date(timeIntervalSince1970: Double(date)), info: info)
}
let top = ["navigate": " /workflows/r#job-j "]
let body = ["navigate": "/nested"]
precondition(tap(top)?.location == " /workflows/r#job-j ")
precondition(tap(top, remote: false) == nil && tap(top, opened: false) == nil)
precondition(tap(["exact": top, "session": 44, "body": body]) == nil)
precondition(tap(["experienceId": 6, "body": body]) == nil)
for key in ["experienceId", "scopeKey"] {
  let envelope: [AnyHashable: Any] = [key: "app", "body": body]
  precondition(tap(envelope)?.location == "/nested")
  var withTop = envelope
  withTop["navigate"] = top["navigate"]
  precondition(tap(withTop)?.location == top["navigate"])
  for bad in [NSNull(), false, 0, " \n", ["nested"]] as [Any] {
    var data = envelope
    data["navigate"] = bad
    precondition(tap(data) == nil)
  }
}
var seen = TapReceipts()
let first = tap(top)!
precondition(seen.accept(first))
precondition(!seen.accept(tap(body)!))
precondition(seen.accept(tap(top, id: "other")!))
for n in 2...127 { precondition(seen.accept(tap(top, date: n)!)) }
precondition(!seen.accept(first))
precondition(seen.accept(tap(top, date: 128)!))
precondition(seen.accept(first))

@MainActor func testRegistration() {
  let registration = ExactRemoteNotifications()
  let firstTap = tap(["navigate": "/first"])!
  precondition(registration.location(for: firstTap) == "/first")
  precondition(registration.location(for: firstTap) == nil)
  var starts = 0
  var answers: [Int: [Data]] = [:]
  var failures: [Int] = []
  var retired = Set<Int>()
  func join(_ id: Int) -> (@MainActor @Sendable () -> Void)? {
    registration.attach(
      live: { !retired.contains(id) },
      complete: { result in
        switch result {
        case .success(let token): answers[id, default: []].append(token)
        case .failure: failures.append(id)
        }
      },
      start: { starts += 1 })
  }
  let first = Data([0, 127, 255])
  let next = Data([17])
  let cancel = join(1)!
  precondition(join(2) != nil && starts == 1)
  cancel()
  registration.finish(.success(first))
  registration.finish(.success(next))
  precondition(answers == [2: [first]])
  let abandon = join(3)!
  abandon()
  precondition(join(4) == nil && starts == 2)
  registration.finish(.success(first))
  precondition(join(5) != nil && starts == 3)
  retired.insert(5)
  precondition(join(6) == nil)
  registration.finish(.failure(URLError(.cancelled)))
  precondition(failures.isEmpty && answers == [2: [first]])
  precondition(join(7) != nil && join(8) != nil)
  retired.insert(7)
  registration.finish(.failure(URLError(.timedOut)))
  precondition(failures == [8])
  precondition(join(9) != nil && starts == 5)
  registration.finish(.success(next))
  precondition(answers == [2: [first], 9: [next]])
}
MainActor.assumeIsolated { testRegistration() }
"#,
    );
    fs::write(&source, code).unwrap();
    crate::run("xcrun", &["swift".to_owned(), source.display().to_string()]).unwrap();
}
