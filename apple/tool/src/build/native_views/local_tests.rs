use super::*;
use std::fs;

const READING_TYPES: &str = "type Reading = { value: number? }
type Report = {
  id: string,
  label: string?,
  flag: bool?,
  reading: Reading?,
  samples: number[]?,
  values: option<number>[],
}
";

#[test]
fn ios_check_and_build_identify_the_missing_photo_purpose() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/scanner");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Scanner.swift"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires photos.library\n  view photo-card:\n    prop index: number\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use photo-card from "local/scanner"
component App:
  view:
    photo-card index=1 width=100 height=100
"#,
    )
    .unwrap();
    let mut manifest = serde_json::json!({
        "app":{"name":"Reader","id":"org.example.reader"},
        "packages":["local/scanner"],"grants":["photos.library"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let check = crate::admit_ios_plan(&plan, root, false).unwrap_err();
    let [issue] = check.as_slice() else {
        panic!("{check:?}");
    };
    let key = "apple.permissions.NSPhotoLibraryUsageDescription";
    assert_eq!(issue.key.as_deref(), Some(key));
    assert!(issue.message.contains("photos.library"));
    let hint = issue.guidance.as_deref().unwrap();
    assert!(hint.contains("app.json") && hint.contains(key), "{hint}");

    let options = crate::build::Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let build = crate::build::build_app_core_from(options, "reader", &entry)
        .unwrap_err()
        .outcome();
    let [finding] = build.findings.as_slice() else {
        panic!("{:?}", build.findings);
    };
    assert_eq!(finding.class, exact_diag::Class::Finding);
    assert_eq!(finding.actual, issue.key);
    assert_eq!(finding.expected, issue.guidance);
    assert_eq!(finding.message, issue.message);

    manifest["apple"]["permissions"]["NSPhotoLibraryUsageDescription"] = "Read a test album".into();
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    crate::admit_ios_plan(&plan, root, false).unwrap();
}

#[test]
fn ios_encodes_every_field_of_records_with_options() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/meter");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    fs::write(root.join("app.json"), r#"{"packages":["local/meter"]}"#).unwrap();
    fs::write(
        dir.join("module.contract"),
        format!("{READING_TYPES}module:\n  async report() -> Report\n"),
    )
    .unwrap();
    let schema = local::load(root, "local/meter", Target::Ios).unwrap();
    let mut bindings = String::new();
    super::super::calls::adapter(&schema, "LocalMeter", "Meter", &mut bindings);
    for key in [
        "value", "id", "label", "flag", "reading", "samples", "values",
    ] {
        assert!(
            bindings.contains(&format!("encode(self.{key}, forKey: .{key})")),
            "{bindings}"
        );
    }
}

#[test]
fn selects_a_live_provider_and_emits_an_ordered_subscription() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/first");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.live","name":"Live"},"packages":["local/first"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  stream samples: string lossless(10)\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use samples from "local/first"
component App:
  resource latest = samples() as shape string
  view:
    text latest
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let local = ios(&plan, root).unwrap();
    assert!(local.providers[0].bindings.contains("AsyncStream<String>"));
    assert!(local.calls);
    assert!(!local.background_calls);
}

#[test]
fn background_calls_selects_only_eligible_local_operations() {
    let cases = [
        (
            "stream-only",
            "module:\n  stream samples: string lossless(10)\n",
            "use samples from \"local/pkg\"\ncomponent App:\n  resource latest = samples() as shape string\n  view:\n    text latest\n",
            false,
        ),
        (
            "async-op",
            "module:\n  async fetch() -> string\n",
            "use fetch from \"local/pkg\"\ncomponent App:\n  mutation out as shape string\n  action run:\n    send out = fetch()\n  view:\n    button \"Go\" press=run\n",
            true,
        ),
        (
            "present-op",
            "module:\n  present scan() -> string\n",
            "use scan from \"local/pkg\"\ncomponent App:\n  mutation out as shape string\n  action run:\n    send out = scan()\n  view:\n    button \"Go\" press=run\n",
            true,
        ),
    ];
    for (label, module_src, app_src, expect_bg) in cases {
        let app = tempfile::tempdir().unwrap();
        let root = app.path();
        let dir = root.join("modules/pkg");
        fs::create_dir_all(dir.join("ios")).unwrap();
        fs::write(dir.join("ios/Provider.swift"), "").unwrap();
        fs::write(dir.join("module.contract"), module_src).unwrap();
        fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"dev.exact.bg","name":"BG"},"packages":["local/pkg"]}"#,
        )
        .unwrap();
        let entry = root.join("app.contract");
        fs::write(&entry, app_src).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let pkg = ios(&plan, root).unwrap();
        assert!(pkg.calls, "{label}: foreground calls should be enabled");
        assert_eq!(
            pkg.background_calls, expect_bg,
            "{label}: unexpected background_calls selection"
        );
    }
}

#[test]
fn permission_requires_an_app_declared_purpose_for_the_selected_grant() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/camera");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires media.camera\n  present scan() -> string\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use scan from "local/camera"
component App:
  mutation answer as shape string
  action capture:
    send answer = scan()
  view:
    button "Scan" press=capture
"#,
    )
    .unwrap();
    let mut manifest = serde_json::json!({"app":{"name":"Scan","id":"test.scan"},"packages":["local/camera"],"grants":["media.camera"]});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let refused = resolve(&plan, root, Target::Ios).err().unwrap();
    assert!(refused.contains("NSCameraUsageDescription"), "{refused}");
    manifest["apple"] =
        serde_json::json!({"permissions":{"NSCameraUsageDescription":"Scan item codes."}});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let package = resolve(&plan, root, Target::Ios).unwrap();
    assert_eq!(
        package.purposes["NSCameraUsageDescription"],
        "Scan item codes."
    );
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires auth.redirect\n  present scan() -> string\n",
    )
    .unwrap();
    manifest["grants"] = serde_json::json!(["auth.redirect"]);
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let refused = resolve(&plan, root, Target::Ios).err().unwrap();
    assert!(refused.contains("urlSchemes"), "{refused}");
    manifest["host"] = serde_json::json!({"ios":{"urlSchemes":["appauth"]}});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let package = resolve(&plan, root, Target::Ios).unwrap();
    assert!(package.callbacks.contains("appauth") && package.purposes.is_empty());
    manifest["protocol_handlers"] = serde_json::json!([
        {"protocol":"sample","url":"/p/%s"},
        {"protocol":"appauth","url":"/unexpected/%s"}
    ]);
    fs::create_dir_all(dir.join("macos")).unwrap();
    fs::write(dir.join("macos/Provider.swift"), "").unwrap();
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let ios = resolve(&plan, root, Target::Ios).unwrap();
    assert_eq!(ios.url_schemes(), ["sample", "appauth"]);
    assert!(!ios.routes.contains_key("appauth"));
    let fallback = resolve(&plan, root, Target::Macos).unwrap();
    assert_eq!(fallback.callbacks.len(), 2);
    assert!(fallback.routes.is_empty());
    manifest["host"]["macos"] = serde_json::json!({"urlSchemes":["appauth"]});
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let mac = resolve(&plan, root, Target::Macos).unwrap();
    assert_eq!(mac.url_schemes(), ios.url_schemes());
    assert_eq!(mac.routes, ios.routes);
}

#[test]
fn only_reachable_providers_supply_views_on_the_selected_host() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.providers"},"packages":["local/first","local/other","local/unused"]}"#).unwrap();
    assert!(resolve(&plan, root, Target::Ios)
        .unwrap()
        .providers
        .is_empty());
    for slug in ["first", "other"] {
        let dir = root.join("modules").join(slug);
        let package = format!("local/{slug}");
        let tag = format!("local-s5-{slug}-map-view");
        plan.add_view(&tag, (&package, &package), false, &[], "");
        fs::create_dir_all(dir.join("ios")).unwrap();
        fs::write(
            dir.join("module.contract"),
            "module:\n  view map-view:\n    prop city: string\n",
        )
        .unwrap();
        fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    }
    let providers = resolve(&plan, root, Target::Ios).unwrap();
    assert_eq!(providers.providers.len(), 2);
    assert!(providers.independent_providers());
    let sibling = root.join("modules/other/ios/Provider.swift");
    fs::write(&sibling, "import LocalFirst").unwrap();
    assert!(!providers.independent_providers());
    fs::remove_file(&sibling).unwrap();
    assert!(!providers.independent_providers());
    fs::write(sibling, "").unwrap();
    assert!(providers.providers[0].bindings.contains("FirstModule.self"));
    assert!(providers.providers[1].bindings.contains("OtherModule.self"));
    assert!(resolve(&plan, root, Target::Macos).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            root.join("app.json"),
            root.join("modules/first/ios/Other.swift"),
        )
        .unwrap();
        assert!(resolve(&plan, root, Target::Ios).is_err());
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a transitive SwiftPM graph and runs two AppKit providers"]
fn isolated_swift_targets_share_one_runtime_and_retire_each_mount() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.providers"},"packages":["local/one","local/two"],
           "grants":["media.camera","auth.redirect"],
           "apple":{"permissions":{"NSCameraUsageDescription":"Scan item codes."}},
           "protocol_handlers":[{"protocol":"appauth","url":"/authorize?url=%s"}]}"#,
    )
    .unwrap();
    for (name, title) in [("one", "One"), ("two", "Two")] {
        let package = format!("local/{name}");
        plan.add_view(
            &local::view_tag(&package, "tap-view"),
            (&package, &package),
            false,
            &[],
            "",
        );
        let dir = app.join("modules").join(name);
        let sdk = dir.join("macos/SDK").join(format!("{title}Reader"));
        let sources = sdk.join("Sources").join(format!("{title}Reader"));
        fs::create_dir_all(&sources).unwrap();
        if name == "one" {
            let shared = sdk.join("Dependencies/Shared/Sources/Shared");
            fs::create_dir_all(&shared).unwrap();
            fs::write(shared.join("Marker.txt"), title).unwrap();
            fs::write(
                shared.join("Shared.swift"),
                "import Foundation\npublic func marker() -> Bundle { Bundle.module }",
            )
            .unwrap();
            fs::write(
                sdk.join("Dependencies/Shared/Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"Shared", products:[.library(name:"Shared",targets:["Shared"])],
  targets:[.target(name:"Shared",resources:[.copy("Marker.txt")])])
"#,
            )
            .unwrap();
            fs::write(
                sdk.join("Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"Reader", products:[.library(name:"Reader",targets:["Reader"])],
  dependencies:[.package(path:"Dependencies/Shared")],
  targets:[.target(name:"Reader",dependencies:[.product(name:"Shared",package:"Shared")])])
"#
                .replace("Reader", &format!("{title}Reader")),
            )
            .unwrap();
        } else {
            fs::write(
                sdk.join("Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"TwoReader", products:[.library(name:"TwoReader",targets:["TwoReader"])],
  targets:[.target(name:"TwoReader")])
"#,
            )
            .unwrap();
        }
        fs::write(
            sources.join("Reader.swift"),
            format!("public func readLabel() -> String {{ \"{title}\" }}"),
        )
        .unwrap();
        fs::write(
            dir.join("module.contract"),
            format!(
                "{READING_TYPES}module:
  requires media.camera
  requires auth.redirect
  async read(label: string) -> string
  async echo(value: bytes) -> bytes
  async reading(value: number?) -> Reading
  async report(input: Report) -> Report
  stream progress: string latest-value
  view tap-view:
    prop label: string
    event changed(value: string)
    command focus() once
"
            ),
        )
        .unwrap();
        fs::write(
            dir.join("macos/Provider.swift"),
            r#"import AppKit
import ExactAppModules
import NAMEReader
import struct ExactModules.CallContext
final class NAMEImpl: LocalNAME_TapView {
    let box = NSView()
    override var view: NSView { box }
    override func destroy() { events.message("retired") }
    override func update(_ props: Props) { precondition(props.label == "initial") }
    override func perform(_ command: Command) throws {
      switch command { case .focus: try emitChanged("focus") }
    }
}
final class NAMEModule: ExactModule {
    override class var views: [String: ExactNativeFactory] {
        [NAMEImpl.tag: NAMEImpl.factory { _,events in NAMEImpl(events: events) }]
    }
    func progress(context: CallContext) -> AsyncStream<String> {
      AsyncStream { continuation in
        continuation.yield("first")
        continuation.yield("last")
        continuation.finish()
      }
    }
    func reading(context: CallContext, args: LocalNAME_ReadingArgs) async throws -> Reading {
      Reading(value: args.value)
    }
    func report(context: CallContext, args: LocalNAME_ReportArgs) async throws -> Report {
      args.input
    }
    func echo(context: CallContext, args: LocalNAME_EchoArgs) async throws -> [UInt8] { args.value }
    func read(context: CallContext, args: LocalNAME_ReadArgs) async throws -> String {
      precondition(args.label != "retired", "retired operation invoked")
      return readLabel() + args.label
    }
}
"#
            .replace("NAME", title),
        )
        .unwrap();
    }
    let packages = macos(&plan, app).unwrap();
    let mut sources = vec![];
    let sdk = crate::run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let links = packages
        .attach(
            &Build {
                out: app,
                cache: app,
                resources: app,
                sdk: &sdk,
                sdk_name: "macosx",
                triple: "arm64-apple-macos14",
                has_exact_modules: false,
            },
            &mut sources,
        )
        .unwrap();
    assert!(app.join("ExactModules.json").is_file());
    assert!(app.join("Shared_Shared.bundle").is_dir());
    let main = app.join("Exercise.swift");
    fs::write(&main,r##"import AppKit
import LocalOne
import LocalTwo
import enum ExactModules.ModuleCallError
import struct ExactModules.CallContext
typealias SceneNativeEvent = ExactNativeAction
@MainActor final class SessionView: NSView {
    let session = UnsafeMutableRawPointer(bitPattern: 1)
    func take() { fatalError("reply after retirement") }
}
func exact_app_modules_take(
    _ session: UnsafeMutableRawPointer, _ owner: UnsafeMutableRawPointer,
    _ activated: Bool,
    _ issue: (UnsafeMutableRawPointer?, UInt64, UInt64, UInt64, UInt64, Bool,
              UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int) -> Void,
    _ cancel: (UnsafeMutableRawPointer?, UInt64) -> Void
) {
    let name: StaticString = "local/one.read"
    let args: StaticString = #"{"label":"retired"}"#
    issue(owner, 42, 1, 1, 1, false, name.utf8Start, name.utf8CodeUnitCount,
          args.utf8Start, args.utf8CodeUnitCount)
}
func exact_app_modules_live(_ session: UnsafeMutableRawPointer, _ id: UInt64) -> Bool { false }
func exact_app_modules_publish(_ session: UnsafeMutableRawPointer, _ id: UInt64,
    _ data: UnsafePointer<UInt8>?, _ size: Int) -> Bool { fatalError("late sample") }
func exact_app_modules_reply(_ session: UnsafeMutableRawPointer, _ id: UInt64, _ ok: Bool,
    _ data: UnsafePointer<UInt8>?, _ size: Int) -> Bool { fatalError("late reply") }
@main struct Exercise {
  @MainActor static func main() async throws {
    let host = NSView()
    let manager = AppModuleHost.owned(by: host)
    let context = CallContext(sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app, userActivation: false, foreground: true)
    let module = manager.module(LocalOneProvider())!
    let bytes = try await LocalOneInvoke(module, "read", context, Data(#"{"label":"!"}"#.utf8))
    precondition(String(decoding: bytes, as: UTF8.self) == #""One!""#)
    func checkRecord(_ reply: Data, _ expected: Data) throws {
      let actual = try JSONSerialization.jsonObject(with: reply) as! NSDictionary
      let record = try JSONSerialization.jsonObject(with: expected) as! NSDictionary
      precondition(actual == record)
    }
    for reading in [#"{"value":42}"#, #"{"value":null}"#] {
      let input = Data(reading.utf8)
      let reply = try await LocalOneInvoke(module, "reading", context, input)
      try checkRecord(reply, input)
    }
    for report in [
      #"{"id":"a","label":null,"flag":null,"reading":null,"samples":null,"values":[1,null]}"#,
      #"{"id":"b","label":"","flag":false,"reading":{"value":null},"samples":[0],"values":[]}"#
    ] {
      let input = Data(#"{"input":\#(report)}"#.utf8)
      let reply = try await LocalOneInvoke(module, "report", context, input)
      try checkRecord(reply, Data(report.utf8))
    }
    let echo = try await LocalOneInvoke(module, "echo", context, Data(#"{"value":"YWJj"}"#.utf8))
    precondition(String(decoding: echo, as: UTF8.self) == #""YWJj""#)
    do {
      _ = try await LocalOneInvoke(module, "echo", context, Data(#"{"value":"AB=="}"#.utf8))
      fatalError("noncanonical base64 was accepted")
    } catch {}
    let sdk = ExactSDKHost(anchor: host)
    let owner = module.context
    let request = CallContext(sessionId: 1, generation: 7, owner: 1, requestId: 2, origin: .userGesture, userActivation: true, foreground: true)
    let other = CallContext(sessionId: 1, generation: 7, owner: 2, requestId: 3, origin: .userGesture, userActivation: true, foreground: true)
    sdk.begin(request, live: { true })
    sdk.begin(other, live: { true })
    sdk.bind(owner, request, grants: [])
    sdk.bind(owner, other, grants: [])
    do {
      _ = try await owner.request(.camera,for:request)
      fatalError("camera request skipped grant check")
    } catch {}
    do {
      let _: String = try await owner.present(request) { _,_ in fatalError("presentation without a window") }
      fatalError("headless presentation")
    } catch {}
    let started=AsyncStream<Void>.makeStream()
    var pending: ExactSDKReply<String>?
    var revoked = 0
    let task = Task { @MainActor in
      try await owner.withSDKResult(request, facility: "reader") { (reply: ExactSDKReply<String>) in
        pending = reply
        started.continuation.yield(())
        return { revoked += 1 }
      }
    }
    for await _ in started.stream { break }
    precondition(pending != nil)
    do {
      let _: String = try await owner.withSDKResult(other, facility: "reader") { _ in fatalError("overlap") }
      fatalError("duplicate facility reservation")
    } catch {}
    sdk.retire(2)
    let cancelled = await task.result
    if case .success = cancelled { fatalError("retired result delivered") }
    precondition(revoked == 1 && pending!.send("late") == false)
    let answer: String = try await owner.withSDKResult(other, facility: "reader") { reply in
      precondition(reply.send("fresh") && !reply.send("duplicate"))
      return {}
    }
    precondition(answer == "fresh")
    do {
      let _: String = try await owner.withSDKResult(other, facility:"reader") { reply in
        precondition(reply.send("already queued"))
        sdk.retire(3)
        return {}
      }
      fatalError("result resumed after retirement")
    } catch ModuleCallError.cancelled(let id) { precondition(id == 3) }
    sdk.begin(other, live: { true })
    sdk.bind(owner, other, grants: [])
    do {
      let _: String = try await owner.withSDKResult(other, facility:"reader") { reply in
        precondition(reply.fail(ModuleCallError.busy(resource: "late")))
        sdk.retire(3)
        return {}
      }
      fatalError("error resumed after retirement")
    } catch ModuleCallError.cancelled(let id) { precondition(id == 3) }
    sdk.close()
    var samples = [String]()
    let latest=ExactLatestSamples<String>(module.context) { samples.append($0) }
    latest.offer("first")
    latest.offer("second")
    precondition(samples.isEmpty)
    latest.flush()
    latest.offer("third")
    latest.finish(flushing:true)
    latest.offer("late")
    latest.flush()
    precondition(samples == ["second","third"])
    let stopped=ExactLatestSamples<String>(module.context) { samples.append($0) }
    stopped.offer("cancelled")
    stopped.finish(flushing:false)
    stopped.flush()
    precondition(samples == ["second","third"])
    let terminal=try await LocalOneInvoke(module, "progress", context,Data()) { sample in
      samples.append(String(decoding:sample,as:UTF8.self))
      return true
    }
    precondition(samples.last == #""last""# && terminal == Data(#""last""#.utf8))
    let mount = NativeMount()
    var received = [String]()
    func show(_ name: String, _ generation: UInt32) {
      try! mount.configure(owner: host, parent: host, node: 1, generation: generation, payload: "local-s3-\(name)-tap-view\0{\"@exact:id\":\"panel\",\"label\":\"initial\"}") {
        _, value in received.append(value)
      }
    }
    show("one", 0)
    mount.instance!.events.message("uncommitted")
    precondition(received.isEmpty)
    manager.applied(false)
    precondition(host.subviews.isEmpty)
    show("one", 1)
    manager.applied(true)
    let old = mount.instance!
    let focus = manager.capture(tag: "local-s3-one-tap-view", id: "panel", command: "focus", args: [:])
    precondition(focus())
    show("one", 1)
    precondition(old === mount.instance)
    show("one", 2)
    manager.applied(true)
    precondition(old !== mount.instance && !focus())
    old.events.message("late")
    show("two", 2)
    manager.applied(true)
    let next = mount.instance!
    next.events.message("fresh")
    mount.teardown()
    next.events.message("late")
    AppModuleHost.detach(from: host)
    let event = try JSONSerialization.jsonObject(with: Data(received[0].utf8)) as! [String: Any]
    precondition(event["exact:event"] as? String == "changed" && event["args"] as? [String] == ["focus"])
    precondition(received.dropFirst() == ["fresh"] && host.subviews.isEmpty)
    precondition(manager.module(LocalTwoProvider()) == nil)
    let retired = SessionView()
    retired.pumpAppModules()
    let late = AppModuleHost.attached(to: retired)!
    await late.requests[42]!.value
    precondition(late.requests.isEmpty)
    AppModuleHost.detach(from: retired)

    let first = NSView(), second = NSView()
    let a = NativeMount(), b = NativeMount()
    let tag = "local-s3-one-tap-view"
    var deliveries: [Int] = []
    func bind(_ mount: NativeMount, _ owner: NSView, _ id: String, _ node: UInt32) {
      try! mount.configure(owner: owner, parent: owner, node: node, generation: 1,
          payload: tag + "\0{\"@exact:id\":\"\(id)\",\"label\":\"initial\"}") {
        _,_ in deliveries.append(Int(node))
      }
      AppModuleHost.owned(by: owner).applied(true)
    }
    func target(_ owner: NSView, _ id: String) -> () -> Bool {
      AppModuleHost.owned(by: owner).capture(tag: tag, id: id, command: "focus", args: [:])
    }
    bind(a, first, "box", 1)
    bind(b, second, "box", 2)
    let before = target(first, "box")
    precondition(before() && target(second, "box")() && deliveries == [1,2])
    bind(a, first, "renamed", 1)
    precondition(!before() && !target(first, "box")(), "old ID still accepted")
    let current = target(first, "renamed")
    precondition(current() && deliveries == [1,2,1])
    bind(b, first, "renamed", 2)
    precondition(!target(second, "box")() && !current() && !target(first, "renamed")(), "ambiguous ID")
    b.teardown()
    precondition(target(first, "renamed")() && deliveries == [1,2,1,1])
    a.teardown()
    AppModuleHost.detach(from: first)
    AppModuleHost.detach(from: second)
  }
}
"##).unwrap();
    let bin = app.join("exercise");
    let mut command = strings(&[
        "swiftc",
        "-target",
        "arm64-apple-macos14",
        "-parse-as-library",
        "-I",
        &app.display().to_string(),
        "-o",
        &bin.display().to_string(),
    ]);
    sources.push(root().join("apple/native-views/LatestSamples.swift"));
    sources.push(main);
    command.extend(sources.iter().map(|p| p.display().to_string()));
    command.extend(links);
    run_swift(&command, app).unwrap();
    crate::run(bin.to_str().unwrap(), &[]).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "executes the Swift frame dispatcher with a reentrant session shutdown"]
fn cancelling_a_timer_or_frame_prevents_queued_callbacks() {
    let app = tempfile::tempdir().unwrap();
    let file = app.path().join("Frames.swift");
    let source = include_str!("../../../../../modules/apple-runtime/ExactAppModules.swift");
    fs::write(
        &file,
        source.to_owned()
            + r#"
extension ExactModuleContext {
    func verify() async {
        var fired = [String]()
        let timer = after(60000) { fired.append("timer") }
        timers.values.first!.fire()
        timer.stop()
        let frame = frames { _ in fired.append("frame") }
        frame.stop()
        fireFrames(timestamp: 1)
        await withCheckedContinuation { continuation in
            Task { @MainActor in continuation.resume() }
        }
        precondition(fired.isEmpty, "delivered after stop: \(fired)")
        var count = 0
        let tickets = (0..<2).map { _ in
            frames { _ in
                count += 1
                self.close()
            }
        }
        withExtendedLifetime(tickets) { fireFrames(timestamp: 1) }
        precondition(count == 1, "callback ran after the owner closed")
    }
}
@main struct Exercise {
    @MainActor static func main() async { await ExactModuleContext().verify() }
}
"#,
    )
    .unwrap();
    let bin = app.path().join("frames");
    run_swift(
        &strings(&[
            "swiftc",
            "-swift-version",
            "6",
            "-parse-as-library",
            "-target",
            "arm64-apple-macos14",
            file.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
        app.path(),
    )
    .unwrap();
    crate::run(bin.to_str().unwrap(), &[]).unwrap();
}
