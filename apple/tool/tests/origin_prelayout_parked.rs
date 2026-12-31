#![cfg(target_os = "macos")]

//! Automated iOS Simulator lifecycle and W1 seeded-leak test for `LLP 1237.001` D1a:
//! compiles the real `apple/swift/OriginStartup.swift` verbatim for `iphonesimulator`
//! and exercises parked-ready arrival before positive layout, unpark mount without
//! double-pumping `exact_origin_pump` or resizing to `0x0`, mount-time resize-refusal
//! cleanup, and `sceneDidDisconnect` cleanup of a parked session. The returning
//! scene runs the collection's quick actions and restoration through the view's
//! opening code, recording each request to present a revision (LLP 1212.000 D4).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/own_simulator.rs"]
mod own_simulator;
use own_simulator::acquire_simulator;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

const HARNESS_SWIFT: &str = r#"
import Foundation
import UIKit

struct ExactOriginProgress: Equatable { let raw: Int32 }
let ExactOriginWaiting = ExactOriginProgress(raw: 0)
let ExactOriginReady = ExactOriginProgress(raw: 1)
let ExactOriginRefused = ExactOriginProgress(raw: 2)

struct ExactOriginRetry: Equatable { let raw: Int32 }
let ExactOriginNever = ExactOriginRetry(raw: 0)
let ExactOriginLater = ExactOriginRetry(raw: 1)
let ExactOriginBusy = ExactOriginRetry(raw: 2)

func measureStyledText() {}
func exact_origin_modules_take() {}
func exact_origin_modules_live() {}
func exact_origin_modules_issuer() {}
func exact_origin_modules_publish() {}
func exact_origin_modules_reply() {}
func exact_origin_modules_retire() {}
func attachRangeReader(_: SessionView, _: UnsafeMutableRawPointer) {}
func enableListPlacement(_: UnsafeMutableRawPointer) {}

@MainActor
final class StubState {
  var refuseRoot = false
  var beginCalls = 0
  var pumpCalls = 0
  var dropCalls = 0
  var freeCalls: [UnsafeMutableRawPointer] = []
  var resizeCalls: [(UnsafeMutableRawPointer, Float, Float, Float)] = []
  var resizeShouldSucceed = true
  var refuseSites = false
  var releases = 0
  var transfers = 0
  var deliveryAttached = false
  var openedURLs: [String] = []
  var witnesses: [String] = []
  var nextStatus: ExactOriginProgress = ExactOriginWaiting
  var nextSession: UnsafeMutableRawPointer?
  var savedSignal: ((UnsafeMutableRawPointer?, Int) -> Void)?
  var savedContext: UnsafeMutableRawPointer?
  var savedRelease: ((UnsafeMutableRawPointer?) -> Void)?
  var savedAttempt: Int = 0
  var disposedHosts = 0
  var sessionViewsCreated = 0

  func reset() {
    refuseRoot = false
    beginCalls = 0
    pumpCalls = 0
    dropCalls = 0
    freeCalls = []
    resizeCalls = []
    resizeShouldSucceed = true
    refuseSites = false
    releases = 0
    transfers = 0
    deliveryAttached = false
    openedURLs = []
    witnesses = []
    nextStatus = ExactOriginWaiting
    nextSession = nil
    savedSignal = nil
    savedContext = nil
    savedRelease = nil
    savedAttempt = 0
    disposedHosts = 0
    sessionViewsCreated = 0
  }
}

@MainActor let stub = StubState()

@MainActor
func originDeliveryPlan(_: OriginStartup) -> String? {
  stub.deliveryAttached = true
  return nil
}

@MainActor func transferOriginDelivery(_: OriginStartup, to: SessionView) { stub.transfers += 1 }

@MainActor
func closeOriginDelivery(_ owner: OriginStartup) {
  if !(owner is LocalScene) { stub.deliveryAttached = false }
}

@MainActor
func installOriginSites(_: OriginStartup, _: UnsafeMutableRawPointer) throws {
  if stub.refuseSites {
    check(stub.deliveryAttached, "expected delivery before installing sites")
    throw NSError(domain: "invalid source locations", code: 1)
  }
}

@MainActor
final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var font: Float = 0
  let identity: UInt64
  init(frame: CGRect, identity: UInt64, openAtCreation: Bool) {
    self.identity = identity
    super.init(frame: frame)
    stub.sessionViewsCreated += 1
  }
  required init?(coder: NSCoder) { fatalError("unused") }
  func resize(_ area: CGRect) -> Bool {
    if let s = session {
      stub.resizeCalls.append((s, Float(area.width), Float(area.height), font))
    }
    return stub.resizeShouldSucceed
  }
  OPEN_SESSION
  var restored: NSUserActivity?
  var frames: [NSUserActivity?] = []
  var firstFont: Float?
  func take() {
    if frames.isEmpty { firstFont = font }
    frames.append(restored)
  }
  func restoreWindowActivity(_ record: NSUserActivity) -> Bool {
    guard record.activityType == "saved" else { return false }
    restored = record
    take()
    return true
  }
  func exportWindowRestorationActivity() -> NSUserActivity? { current }
  let current = NSUserActivity(activityType: "current")
  var failure: String?
  func refuse(_ error: String) { failure = error }
  func sessionError() -> String { "resize refused by stub" }
  func dispose() {
    stub.disposedHosts += 1
    if let s = session {
      exact_session_free(s)
      session = nil
    }
  }
}

@MainActor
func originStartupWitness(_ vc: OriginStartup, _ event: String) {
  stub.witnesses.append(event)
}

@MainActor
func exact_origin_begin(
  _ plan: String, _ support: String, _ width: Float, _ height: Float,
  _ font: Float, _ measure: () -> Void, _ attempt: Int, _ context: UnsafeMutableRawPointer?,
  _ signal: @escaping (UnsafeMutableRawPointer?, Int) -> Void,
  _ release: @escaping (UnsafeMutableRawPointer?) -> Void
) -> OpaquePointer? {
  stub.beginCalls += 1
  stub.savedAttempt = attempt
  stub.savedContext = context
  stub.savedSignal = signal
  stub.savedRelease = release
  return OpaquePointer(bitPattern: 0x1000 + stub.beginCalls)
}

@MainActor
func exact_origin_pump(
  _ start: OpaquePointer, _ sessionOut: UnsafeMutablePointer<UnsafeMutableRawPointer?>
) -> ExactOriginProgress {
  stub.pumpCalls += 1
  if stub.nextStatus == ExactOriginReady {
    sessionOut.pointee = stub.nextSession
  }
  return stub.nextStatus
}

@MainActor
func exact_origin_deadline_ns(_ start: OpaquePointer) -> UInt64 { 60_000_000_000 }
@MainActor
func exact_origin_drop(_ start: OpaquePointer) {
  stub.dropCalls += 1
  if let rel = stub.savedRelease, let ctx = stub.savedContext {
    stub.savedRelease = nil
    stub.savedContext = nil
    rel(ctx)
  }
}
@MainActor
func exact_origin_retry(_ start: OpaquePointer) -> ExactOriginRetry {
  stub.savedSignal?(stub.savedContext, stub.savedAttempt)
  return ExactOriginBusy
}
@MainActor
func exact_origin_message(_ start: OpaquePointer) -> UnsafePointer<CChar> {
  UnsafePointer(("refused" as NSString).utf8String!)
}
@MainActor
func exact_origin_session_pump(_ raw: UnsafeMutableRawPointer) {}
@MainActor
func exact_origin_view_resize(
  _ raw: UnsafeMutableRawPointer, _ w: Float, _ h: Float, _ font: Float
) -> Bool {
  stub.resizeCalls.append((raw, w, h, font))
  return stub.resizeShouldSucceed
}
@MainActor
func exact_session_free(_ raw: UnsafeMutableRawPointer) {
  stub.freeCalls.append(raw)
}

@MainActor
func check(_ condition: Bool, _ message: String) {
  if !condition {
    fputs("FAIL: \(message)\n", stderr)
    exit(2)
  }
}

@MainActor
func drainMainQueue() {
  RunLoop.main.run(until: Date().addingTimeInterval(0.05))
}

@MainActor
func makeHostWindow(for vc: OriginStartup, size: CGSize) -> UIWindow {
  let window = UIWindow(frame: CGRect(origin: .zero, size: size))
  window.rootViewController = vc
  window.isHidden = false
  window.layoutIfNeeded()
  return window
}

@MainActor
func setLayoutSize(_ window: UIWindow, _ vc: OriginStartup, _ size: CGSize) {
  window.frame = CGRect(origin: .zero, size: size)
  vc.view.frame = CGRect(origin: .zero, size: size)
  window.setNeedsLayout()
  window.layoutIfNeeded()
}

@MainActor
func runScenarioA_ParkThenMount() {
  stub.reset()
  let vc = OriginStartup()
  let rawSession = UnsafeMutableRawPointer(bitPattern: 0xDEAD_BEEF)!
  stub.nextStatus = ExactOriginWaiting
  stub.nextSession = rawSession

  // 1. Initial positive layout triggers begin() and gets Waiting.
  let window = makeHostWindow(for: vc, size: CGSize(width: 390, height: 844))
  check(
    stub.beginCalls == 1 && stub.pumpCalls == 1,
    "expected initial begin+pump, got begin=\(stub.beginCalls) pump=\(stub.pumpCalls) area=\(vc.view.safeAreaLayoutGuide.layoutFrame)"
  )
  check(vc.mounted == nil && stub.sessionViewsCreated == 0, "must not mount on Waiting")

  // 2. Layout collapses to 0x0 before Ready arrives -> hasPositiveLayout becomes false.
  setLayoutSize(window, vc, .zero)

  // 3. Background worker signals Ready while layout is 0x0 -> MUST park, NOT mount or resize 0x0!
  stub.nextStatus = ExactOriginReady
  stub.savedSignal?(stub.savedContext, stub.savedAttempt)
  drainMainQueue()

  check(stub.pumpCalls == 2, "expected pump on wake, got \(stub.pumpCalls)")
  check(stub.witnesses == ["begin", "ready"], "expected single ready witness, got \(stub.witnesses)")
  check(vc.mounted == nil, "MUST NOT mount while layout is 0x0")
  check(stub.sessionViewsCreated == 0, "MUST NOT create SessionView while parked")
  check(stub.resizeCalls.isEmpty, "MUST NOT resize to 0x0 while parked")
  check(stub.dropCalls == 1, "start handle must be dropped after parking")

  // 4. Layout becomes positive (375x812 != 390x844) -> MUST unpark without re-calling exact_origin_pump!
  setLayoutSize(window, vc, CGSize(width: 375, height: 812))

  check(stub.pumpCalls == 2, "MUST NOT double-pump exact_origin_pump on unpark; got \(stub.pumpCalls)")
  check(vc.mounted != nil && stub.sessionViewsCreated == 1, "expected mounted SessionView after positive layout")
  let expectedArea = vc.view.safeAreaLayoutGuide.layoutFrame
  check(stub.resizeCalls.count == 1, "expected single mount-time resize, got \(stub.resizeCalls.count)")
  check(
    stub.resizeCalls[0].1 == Float(expectedArea.width)
      && stub.resizeCalls[0].2 == Float(expectedArea.height),
    "expected safe-area resize \(expectedArea.size), got \(stub.resizeCalls[0])"
  )
  check(stub.openedURLs == ["exact3:///"], "expected launch open url, got \(stub.openedURLs)")
  check(stub.witnesses == ["begin", "ready", "mounted"], "expected single ready then mounted, got \(stub.witnesses)")
  check(stub.freeCalls.isEmpty, "mounted session must not be freed")
  _ = window
}

@MainActor
func runScenarioB_DisconnectWhileParkedFreesSession() {
  stub.reset()
  let vc = OriginStartup()
  let parkedPtr = UnsafeMutableRawPointer(bitPattern: 0xCAFE_BABE)!
  stub.nextStatus = ExactOriginWaiting
  stub.nextSession = parkedPtr

  let window = makeHostWindow(for: vc, size: CGSize(width: 390, height: 844))
  setLayoutSize(window, vc, .zero)

  stub.nextStatus = ExactOriginReady
  stub.savedSignal?(stub.savedContext, stub.savedAttempt)
  drainMainQueue()
  check(vc.mounted == nil && stub.freeCalls.isEmpty, "session must be parked before disconnect")

  // Disconnect while parked -> MUST free parkedPtr cleanly!
  let dummyScene = unsafeBitCast(NSObject(), to: UIScene.self)
  vc.sceneDidDisconnect(dummyScene)
  check(
    stub.freeCalls.count == 1 && stub.freeCalls[0] == parkedPtr,
    "disconnect while parked MUST call exact_session_free(parkedPtr) once, got \(stub.freeCalls)"
  )
  check(vc.mounted == nil, "mounted must stay nil after disconnect")
  _ = window
}

@MainActor
func runScenarioC_ResizeRefusalOnUnparkDisposesHost() {
  stub.reset()
  let vc = LocalScene()
  let refusedPtr = UnsafeMutableRawPointer(bitPattern: 0xFEED_FACE)!
  stub.nextStatus = ExactOriginWaiting
  stub.nextSession = refusedPtr
  stub.resizeShouldSucceed = false

  let window = makeHostWindow(for: vc, size: CGSize(width: 390, height: 844))
  setLayoutSize(window, vc, .zero)

  stub.nextStatus = ExactOriginReady
  stub.savedSignal?(stub.savedContext, stub.savedAttempt)
  drainMainQueue()

  setLayoutSize(window, vc, CGSize(width: 375, height: 812))

  check(vc.mounted == nil, "refused resize must not leave mounted host")
  check(OriginScenes.current() == nil, "refused scene retained the shared writer")
  check(stub.transfers == 0, "refused host received delivery before disposal")
  check(stub.disposedHosts == 1, "refused resize must dispose SessionView")
  check(stub.freeCalls.count == 1 && stub.freeCalls[0] == refusedPtr, "refused resize must free session")
  check(stub.witnesses.last == "refused", "expected refused witness, got \(stub.witnesses)")
  _ = window
}

@MainActor
func refusedSitesReleaseTheSessionAndDelivery() {
  stub.reset()
  let vc = OriginStartup()
  let session = UnsafeMutableRawPointer(bitPattern: 0xFEED)!
  stub.nextSession = session
  stub.nextStatus = ExactOriginReady
  stub.refuseSites = true
  let window = makeHostWindow(for: vc, size: CGSize(width: 390, height: 844))
  defer { window.isHidden = true }
  check(stub.witnesses == ["begin", "ready", "refused"], "expected refusal before mount")
  check(stub.freeCalls == [session] && stub.dropCalls == 1, "release the session and start once")
  check(!stub.deliveryAttached, "site refusal left delivery attached")
}

@MainActor func openAppSession(
  _: SessionView, _: UnsafeMutableRawPointer, _ url: String, launching: Bool
) -> Bool {
  if url == "/unknown" { check(launching, "detached call opened link before adoption") }
  stub.openedURLs.append(url)
  return !stub.refuseRoot && url != "/unknown"
}
@MainActor func exact_session_open(_: UnsafeMutableRawPointer, _: UnsafePointer<UInt8>, _: Int) -> Bool {
  stub.openedURLs.append("/")
  return true
}
func appProtocolRoute(_ raw: String) -> String? {
  raw.replacingOccurrences(of: "notes://", with: "/")
}
func pumpAppTransport(_: SessionView) {}
func pumpIbexCarrier(_: SessionView) -> Bool { false }

typealias IconScreen = OriginStartup
func holdIconRow(_: IconScreen, _: UIApplicationShortcutItem) {}
func pressIconRow(_: IconScreen, _: UIApplicationShortcutItem) -> Bool { false }

// UIKit constructs the session and connection options. Lend their Objective-C getters.
@objcMembers final class Connection: NSObject {
  @objc(URL) var url = URL(string: "exact3:///other")!
  var delegate: UISceneDelegate?
  var stateRestorationActivity = NSUserActivity(activityType: "saved")
  var userActivities = Set<NSUserActivity>()
  @objc(URLContexts) var urlContexts = Set<UIOpenURLContext>()
  var shortcutItem: UIApplicationShortcutItem?
}
@MainActor final class AppDelegate: NSObject {
  var pendingSession: SessionView?
  func openPending(_ view: SessionView) -> SessionView? {
    if stub.refuseRoot { view.dispose(); return nil }
    pendingSession = view
    return view
  }
  func takeLaunchURL() -> String? { nil }
}
@MainActor final class UIApplication {
  static let shared = UIApplication()
  var delegate: Any? = AppDelegate()
  final class Scene {
    let delegate: UISceneDelegate
    init(_ delegate: LocalScene) { self.delegate = delegate }
    var session: Scene { self }
    let role = UISceneSession.Role.windowApplication
  }
  var connectedScenes = [Scene]()
  var openSessions: [Scene] { connectedScenes }
  var intents = [Int]()
  var activated: Scene?
  var destroyed: Scene?
  let supportsMultipleScenes = true
  func requestSceneSessionActivation(
    _ session: Scene?, userActivity: NSUserActivity?, options: Any?, errorHandler: Any?
  ) {
    check(userActivity == nil, "reuse reopened the destination")
    activated = session
  }
  func requestSceneSessionDestruction(
    _ session: Scene, options: Any?, errorHandler: Any?
  ) { destroyed = session }
}

func exact_origin_view_join(
  _ raw: UnsafeMutableRawPointer, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ measure: () -> Void
) -> UnsafeMutableRawPointer? { UnsafeMutableRawPointer(bitPattern: 0x5678) }
func exact_session_error(_: UnsafeMutableRawPointer, _: Int) {}
func exact_session_url(_ raw: UnsafeMutableRawPointer, _: Int) -> String {
  Int(bitPattern: raw) == 0x5678 ? "/note" : "/"
}
func stringBytes(_ body: (Int) -> String) -> String { body(0) }
func stringBytes(_ body: (Int) -> Void) -> String { fatalError() }
func exact_session_run(_: UnsafeMutableRawPointer) -> Bool { true }
@MainActor func exact_origin_view_take_window_intent(
  _: UnsafeMutableRawPointer, _ url: inout UnsafePointer<UInt8>?, _ length: inout Int,
  _: inout UnsafePointer<UInt8>?, _: inout Int, _ reuse: inout Bool, _: inout UInt64
) -> Int {
  let app = UIApplication.shared
  guard !app.intents.isEmpty else { return 0 }
  let place: StaticString = "/note"
  url = place.utf8Start
  length = place.utf8CodeUnitCount
  reuse = true
  return app.intents.removeFirst()
}

@MainActor func releaseCollectionDelivery(_: SessionView) { stub.releases += 1 }
@MainActor func closeCollectionDelivery(_: OriginScenes) { stub.deliveryAttached = false }

@MainActor func reuseAndClose() {
  stub.reset()
  stub.nextStatus = ExactOriginReady
  stub.nextSession = UnsafeMutableRawPointer(bitPattern: 0x1234)
  let app = UIApplication.shared
  let a = LocalScene(), b = LocalScene()
  let windows = [a, b].map { makeHostWindow(for: $0, size: UIScreen.main.bounds.size) }
  defer { windows.forEach { $0.isHidden = true } }
  app.connectedScenes = [.init(a), .init(b)]
  app.intents = [1, 2]
  OriginScenes.open(askedBy: a.mounted!)
  check(app.activated === app.connectedScenes[1], "reuse missed the existing scene")
  check(app.destroyed === app.connectedScenes[0], "close missed the requesting scene")
  let scene = unsafeBitCast(NSObject(), to: UIScene.self)
  a.sceneDidDisconnect(scene)
  check(stub.releases == 1 && stub.deliveryAttached, "first disconnect closed delivery")
  b.sceneDidDisconnect(scene)
  check(stub.releases == 2 && !stub.deliveryAttached, "last disconnect kept delivery")
  app.connectedScenes = []
}

@MainActor
func returningCollection() {
  enum Launch: CaseIterable { case restore, corrupt, link, shortcut }
  for launch in Launch.allCases {
    stub.reset()
    let vc = OriginStartup()
    let connection = Connection()
    if launch == .corrupt {
      connection.stateRestorationActivity = NSUserActivity(activityType: "corrupt")
    }
    if launch == .link {
      let link = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
      link.webpageURL = URL(string: "https://example.org/item")
      connection.userActivities.insert(link)
    }
    let scene = unsafeBitCast(NSObject(), to: UIWindowScene.self)
    connectOriginRoute(
      vc, unsafeBitCast(connection, to: UISceneSession.self),
      unsafeBitCast(connection, to: UIScene.ConnectionOptions.self))
    let record = connection.stateRestorationActivity
    let expected = launch == .link ? nil : record
    check(vc.stateRestorationActivity(for: scene) === expected, "activity before mount: \(launch)")
    if launch == .shortcut {
      let item = UIApplicationShortcutItem(
        type: "exact.button", localizedTitle: "New",
        localizedSubtitle: nil, icon: nil, userInfo: ["button": "New" as NSString])
      var accepted = false
      vc.windowScene(scene, performActionFor: item) { accepted = $0 }
      check(accepted, "shortcut refused")
      check(vc.stateRestorationActivity(for: scene) == nil, "shortcut left the old activity pending")
    }
    stub.nextStatus = ExactOriginReady
    stub.nextSession = UnsafeMutableRawPointer(bitPattern: 0x1234)
    let window = makeHostWindow(for: vc, size: CGSize(width: 390, height: 844))
    defer { window.isHidden = true }
    let host = vc.mounted!
    let saved = launch == .restore ? record : nil
    if launch == .link {
      check(stub.openedURLs == ["https://example.org/item"], "launch link opened \(stub.openedURLs)")
    }
    check(host.restored === saved, "wrong record after \(launch)")
    check(vc.stateRestorationActivity(for: scene) === host.current, "still saving old activity")
    check(host.frames.count == 1 && host.frames[0] === saved, "wrong first frame after \(launch)")
    let activity = NSUserActivity(activityType: "exact.window.open")
    activity.userInfo = ["exactUrl": "/note"]
    vc.scene(scene, continue: activity)
    check(stub.openedURLs.last == "/note", "activity missed the mounted view")
    activity.userInfo = ["exactUrl": ""]
    vc.scene(scene, continue: activity)
    check(stub.openedURLs.last == "/note", "empty activity replaced the route")
    connection.url = URL(string: "notes://other")!
    vc.scene(scene, openURLContexts: [unsafeBitCast(connection, to: UIOpenURLContext.self)])
    check(stub.openedURLs.last == "/other", "URL missed the mounted view")
  }
}

@MainActor func adoptPendingSession(_ app: AppDelegate, _ area: CGRect, font: Float) -> SessionView? {
  app.pendingSession?.font = font
  defer { app.pendingSession = nil }
  return app.pendingSession
}
func finishWindowlessTurn(_: SessionView) {}
func adoptLaunchedModules(_: OriginStartup, _: SessionView) {}

@MainActor func collectionCalls() {
  let app = AppDelegate()
  UIApplication.shared.delegate = app
  let scene = unsafeBitCast(NSObject(), to: UIScene.self)
  stub.reset()
  stub.nextStatus = ExactOriginRefused
  var failures = 0
  check(!openCollection(app) { failures += 1 }, "synchronous refusal accepted")
  check(failures == 0, "synchronous refusal also called the asynchronous handler")
  drainMainQueue()
  check(stub.beginCalls == 1, "busy opening retried after failure")
  let foreground = connectingOrigin(OriginStartup())
  foreground.window = UIWindow()
  foreground.begin()
  check(!openCollection(app) {}, "push queued behind a refused foreground open")
  foreground.sceneDidDisconnect(scene)

  stub.reset()
  stub.nextStatus = ExactOriginReady
  stub.nextSession = UnsafeMutableRawPointer(bitPattern: 0x4321)
  let parked = connectingOrigin(OriginStartup())
  parked.window = UIWindow()
  parked.begin(viewport: (UIScreen.main.bounds.size, 17))
  check(openCollection(app) { check(false, "parked call failed") }, "parked call refused")
  check(app.pendingSession != nil, "connected scene held a call until layout")
  parked.sceneDidDisconnect(scene)
  check(app.pendingSession != nil, "parked call still waiting for layout after disconnect")
  let returning = UIWindow(frame: UIScreen.main.bounds)
  parked.window = returning
  returning.rootViewController = parked
  returning.isHidden = false
  returning.layoutIfNeeded()
  parked.sceneDidDisconnect(scene)

  stub.reset()
  failures = 0
  check(openCollection(app) { failures += 1 }, "waiting call refused")
  let opening = connectingOrigin(OriginStartup())
  let visible = UIWindow(frame: UIScreen.main.bounds)
  opening.window = visible
  visible.rootViewController = opening
  visible.isHidden = false
  visible.layoutIfNeeded()
  stub.refuseRoot = true
  stub.nextStatus = ExactOriginReady
  stub.nextSession = UnsafeMutableRawPointer(bitPattern: 0x9876)
  stub.savedSignal?(stub.savedContext, stub.savedAttempt)
  drainMainQueue()
  check(failures == 1, "root refusal after layout failed the call \(failures) times")
  opening.sceneDidDisconnect(scene)
  visible.isHidden = true

  for destination in ["", "shortcut", "link"] {
    let shortcut = destination == "shortcut"
    let link = destination == "link"
    stub.reset()
    stub.nextStatus = ExactOriginReady
    stub.nextSession = UnsafeMutableRawPointer(bitPattern: 0x1234)
    var failed = false
    check(openCollection(app) { failed = true }, "synchronous ready refused")
    let host = app.pendingSession!
    host.font = 42
    let vc = connectingOrigin(OriginStartup())
    vc.window = UIWindow()
    vc.sceneDidDisconnect(scene)
    check(!failed && app.pendingSession === host, "lost the ready call before layout")
    check(connectingOrigin(OriginStartup()) === vc, "lost the writer on reconnect")
    let connection = Connection()
    if link {
      let context = Connection()
      context.url = URL(string: "notes://unknown")!
      connection.urlContexts.insert(unsafeBitCast(context, to: UIOpenURLContext.self))
    }
    if shortcut {
      connection.shortcutItem = UIApplicationShortcutItem(
        type: "exact.url", localizedTitle: "Inbox", localizedSubtitle: nil, icon: nil,
        userInfo: ["url": "exact3:///inbox" as NSString])
    }
    let options = unsafeBitCast(connection, to: UIScene.ConnectionOptions.self)
    let delegate = OriginStartup()
    connection.delegate = delegate
    let session = unsafeBitCast(connection, to: UISceneSession.self)
    delegate.scene(unsafeBitCast(connection, to: UIScene.self), willConnectTo: session, options: options)
    connectOriginRoute(vc, session, options)
    connectShortcut(vc, options)
    let window = UIWindow(frame: UIScreen.main.bounds)
    vc.window = window
    window.rootViewController = vc
    window.isHidden = false
    window.layoutIfNeeded()
    check(app.pendingSession == nil && vc.mounted === host, "window missed the call session")
    check(stub.witnesses == ["begin", "ready", "mounted"], "missing adoption witness")
    let expected = shortcut ? ["exact3:///inbox"] : link ? ["/unknown", "/"] : []
    check(stub.openedURLs == expected, "wrong launch URLs after adoption")
    check(host.restored === (shortcut || link ? nil : connection.stateRestorationActivity), "lost record")
    check(host.firstFont == vc.bodyFont, "first frame used the detached font")
    check(host.frames.count == 1 && stub.beginCalls == 1, "reopened at adoption")
    let owner = connection.delegate as! OriginStartup
    check(owner.stateRestorationActivity(for: scene) === host.current, "delegate lost restoration")
    let item = UIApplicationShortcutItem(
      type: "exact.url", localizedTitle: "Chat", localizedSubtitle: nil, icon: nil,
      userInfo: ["url": "exact3:///chat" as NSString])
    owner.windowScene(unsafeBitCast(scene, to: UIWindowScene.self), performActionFor: item) {
      check($0, "delegate refused shortcut")
    }
    check(stub.openedURLs.last == "exact3:///chat", "delegate lost shortcut")
    vc.sceneDidDisconnect(scene)
  }
}

@main
struct OriginPrelayoutTests {
  @MainActor
  static func main() {
    runScenarioA_ParkThenMount()
    runScenarioB_DisconnectWhileParkedFreesSession()
    runScenarioC_ResizeRefusalOnUnparkDisposesHost()
    refusedSitesReleaseTheSessionAndDelivery()
    reuseAndClose()
    returningCollection()
    collectionCalls()
    print("ORIGIN_PRELAYOUT_PARKED_TESTS_PASSED")
  }
}
"#;

fn compile_simulator_binary(dir: &Path, origin_startup_source: &str) -> PathBuf {
    let origin_path = dir.join("OriginStartup.swift");
    let harness_path = dir.join("Harness.swift");
    let bin_path = dir.join("origin_prelayout_sim");
    fs::write(&origin_path, origin_startup_source).expect("write OriginStartup.swift");
    let applier = include_str!("../../swift/Applier.swift");
    let open = &applier[applier.find("  func open(_ location:").unwrap()
        ..applier.find("  func refuse(_ message:").unwrap()];
    fs::write(&harness_path, HARNESS_SWIFT.replace("  OPEN_SESSION", open))
        .expect("write Harness.swift");

    let sdk_out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --show-sdk-path");
    assert!(
        sdk_out.status.success(),
        "iphonesimulator SDK unavailable: {}",
        String::from_utf8_lossy(&sdk_out.stderr)
    );
    let sdk = String::from_utf8_lossy(&sdk_out.stdout).trim().to_owned();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios16.0-simulator"
    } else {
        "x86_64-apple-ios16.0-simulator"
    };
    let compile = Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "swiftc",
            "-O",
            "-parse-as-library",
            "-sdk",
            &sdk,
            "-target",
            arch,
            origin_path.to_str().unwrap(),
            harness_path.to_str().unwrap(),
        ])
        .arg(repo_root().join("apple/intents/CollectionSession.swift"))
        .arg(repo_root().join("apple/restoration/OriginRecord.swift"))
        .arg(repo_root().join("apple/origin/OriginLinks.swift"))
        .arg(repo_root().join("apple/origin/OriginScenes.swift"))
        .arg(repo_root().join("apple/quick-actions/Collection.swift"))
        .arg("-o")
        .arg(&bin_path)
        .output()
        .expect("compile origin_prelayout_sim");
    assert!(
        compile.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    bin_path
}

#[test]
fn origin_startup_parks_ready_session_before_layout_and_frees_on_disconnect() {
    let source = fs::read_to_string(repo_root().join("apple/swift/OriginStartup.swift"))
        .expect("read OriginStartup.swift");
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = compile_simulator_binary(tmp.path(), &source);

    let Some(sim) = acquire_simulator() else {
        eprintln!(
            "no available iPhone Simulator runtime; verified iphonesimulator compilation only"
        );
        return;
    };
    let run = Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .output()
        .expect("simctl spawn origin_prelayout_sim");
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        run.status.success(),
        "origin_prelayout_sim failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains("ORIGIN_PRELAYOUT_PARKED_TESTS_PASSED"),
        "missing pass sentinel:\n{stdout}"
    );
}

#[test]
fn seeded_parked_session_leak_on_disconnect_is_refused() {
    let source = fs::read_to_string(repo_root().join("apple/swift/OriginStartup.swift"))
        .expect("read OriginStartup.swift");
    let seeded = source.replacen("exact_session_free(pending)", "_ = pending", 1);
    assert_ne!(
        seeded, source,
        "seed must drop exact_session_free(pending) in sceneDidDisconnect"
    );
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = compile_simulator_binary(tmp.path(), &seeded);

    let Some(sim) = acquire_simulator() else {
        return;
    };
    let run = Command::new("xcrun")
        .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
        .output()
        .expect("simctl spawn seeded origin_prelayout_sim");
    assert!(
        !run.status.success(),
        "seeded parked-session leak MUST fail the Simulator lifecycle harness"
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("disconnect while parked MUST call exact_session_free"),
        "expected seeded disconnect-leak failure message, got stderr:\n{stderr}"
    );
}
