import CoreGraphics
import Foundation

class UIResponder: NSObject {}
final class AppDelegate: UIResponder {
  var modules: AppModuleHost?
  var count: UInt64 = 0
  func allocateSessionId() -> UInt64 {
    count += 1
    return count
  }
  func sharedExactApp() -> Int { 1 }
}
enum UIScreen {
  static let main = UIScreenSize()
  struct UIScreenSize { let bounds = CGRect(x: 0, y: 0, width: 320, height: 480) }
}
final class SceneDelegate {
  var window: SceneDelegate? { self }
  var owned = true
  var delegate: AnyObject? { owned ? self : nil }
  var rootViewController: AnyObject? = ScreenController()
}
class UIViewController: UIResponder {}
final class ScreenController: UIViewController {
  var rootedLaunch = true
  let isPrimaryScene = true
  var view: ScreenController { self }
  var location = "/"
  var restorationActivity: String? = "previous"
  func handled(_ location: String) {}
  var sessions: [SessionView] = []
  var soleSession: SessionView? { sessions.first }
}
func mountPreview(_: ScreenController, _: SessionView) {}
func installAppTransport(_: ScreenController, _ view: SessionView) {
  view.transport = TransportOwner()
}
func installIbexCarrier(_: ScreenController, _ view: SessionView) { view.carrier = true }

func defersAppSession(_: SessionView.Type) -> Bool {
  ![.standalone, .failed].contains(UIApplication.shared.startup)
}

final class AppModuleHost {
  static func attached(to app: AppDelegate) -> AppModuleHost? { app.modules }
  static func move(from owner: AnyObject, to view: SessionView) {
    guard let app = owner as? AppDelegate, let host = app.modules else { return }
    app.modules = nil
    view.modules = host
  }
}
func followPage(_: ScreenController, _: SessionView) {}
func followPlacedWidgets(_: SessionView) {}
func followWatchState(_: SessionView) {}
func adoptLaunchedModules(_: ScreenController, _: SessionView) {}
func readyForClicks(_: SessionView) {}
func launchWhenMounted(
  _ screen: ScreenController, _ host: SessionView, _ launch: (ScreenController, SessionView) -> Void
) {
  launch(screen, host)
}
enum UIScene { static let willEnterForegroundNotification = Notification.Name("foreground") }
extension Wake {
  func recordInstalledWake(_: SessionView, _: @escaping () -> Void) {}
  func keepsCanvasClockOwnership() -> Bool { false }
  func allowsUnscopedCanvasWake() -> Bool { false }
}
func exact_session_live_clock(_: UnsafeMutableRawPointer, _ now: @escaping () -> Double) -> Bool {
  engine.clock = now
  return true
}
func exact_session_deadline(
  _: UnsafeMutableRawPointer, _: Double, _ at: inout Double, _: inout Double
) -> Bool {
  guard let due = engine.due else { return false }
  at = due
  return true
}
func exact_session_wake(_: UnsafeMutableRawPointer, _ now: Double) -> Bool {
  engine.next = "timer"
  engine.fired = now
  engine.due = nil
  return true
}
final class UIApplication {
  static let shared = UIApplication()
  var delegate: AnyObject? = AppDelegate()
  var connectedScenes: [SceneDelegate] = []
  enum State { case inactive, background }
  let applicationState = State.inactive
  static let willResignActiveNotification = Notification.Name("resign")
  static let didEnterBackgroundNotification = Notification.Name("background")
  enum Startup { case standalone, origin, account, canvas, failed }
  var startup = Startup.standalone
  var requests = 0
}
protocol ForegroundContinuableIntent {}
struct Intent: ForegroundContinuableIntent {}
extension ForegroundContinuableIntent {
  func continueInForeground(alwaysConfirm: Bool) async throws {
    try await requestToContinueInForeground()
  }
  func requestToContinueInForeground() async throws {
    UIApplication.shared.requests += 1
    throw ToolFailure.unavailable
  }
}
final class SessionView {
  var frame: CGRect
  var viewport: CGSize
  var font: Float = 17
  var window: AnyObject?
  var transport: TransportOwner?
  var carrier = false
  var modules: AppModuleHost?
  var actions = [String]()
  @MainActor func pumpAppModules() {
    if modules != nil, let action = engine.next {
      actions.append(action)
      engine.next = nil
    }
  }
  let session: UnsafeMutableRawPointer?
  init(
    frame: CGRect, identity: UInt64, openAtCreation: Bool, exactApp: Int?, isPrimary: Bool = true,
    rooted: Bool = false,
    screen: UIViewController? = nil
  ) {
    switch UIApplication.shared.startup {
    case .canvas, .failed: session = nil
    case .origin, .account: session = nil
    case .standalone: session = raw
    }
    self.frame = frame
    viewport = frame.size
  }
  let wake = Wake()
  func sessionError() -> String { "timer" }
  func refuse(_ reason: String) { fatalError(reason) }
  func restoreWindowActivity(_: String) -> Bool { false }
  func open(_ location: String, launching: Bool = false) {
    _ = openAppSession(self, raw, location, launching: launching)
  }
  func dispose() {}
  func setNeedsLayout() {}
  func take() { engine.frames.append(viewport) }
}
final class Engine {
  var clock: () -> Double = { 0 }
  var boot = 0.0
  var due: Double?
  var next: String?
  var fired = 0.0
  var url = ""
  var kept: Data?
  var transports = 0
  var frames: [CGSize] = []
  var sizes: [CGSize] = []
}
let engine = Engine()
let raw = UnsafeMutableRawPointer(bitPattern: 1)!
let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
let file = folder.appendingPathComponent("exact-kept.bin")
final class TransportOwner {
  init() { engine.transports += 1 }
  var persistKept = true
  static func readKeptData() -> Data? { try? Data(contentsOf: file) }
}
enum URLCarrier {
  static func openKept(session: UnsafeMutableRawPointer, location: String, kept: Data) -> Bool {
    guard engine.url.isEmpty else { return false }
    engine.boot = engine.clock()
    engine.kept = kept
    engine.url = location
    return true
  }
}
func exact_session_open(_ id: UnsafeMutableRawPointer, _ url: UnsafePointer<UInt8>?, _ count: Int)
  -> Bool
{
  engine.url = String(decoding: UnsafeBufferPointer(start: url, count: count), as: UTF8.self)
  return true
}
func exact_session_resize(_ id: UnsafeMutableRawPointer, _ w: Float, _ h: Float, _ font: Float)
  -> Bool
{
  engine.sizes.append(CGSize(width: CGFloat(w), height: CGFloat(h)))
  return true
}
func exact_session_tool(
  _ s: UnsafeMutableRawPointer, _ a: UInt32, _ r: UInt32, _ f: UInt32,
  _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ value: inout Double, _ failed: inout Bool
) -> Int {
  value = engine.clock()
  engine.due = value + 1
  return 1
}
func widgetFolder() -> URL? { folder }
let widgetValues = [("note.values", ["note"], "count"), ("list.rows", ["list"], "items")]
final class WidgetCenter {
  static let shared = WidgetCenter()
  var kinds: [String] = []
  func reloadTimelines(ofKind kind: String) { kinds.append(kind) }
}
func exact_session_widget_values(
  _ session: UnsafeMutableRawPointer, _ names: [UInt8], _ length: Int,
  _ bytes: inout UnsafePointer<UInt8>?, _ count: inout Int
) -> Int {
  let value: StaticString = names == Array("count".utf8) ? "1" : "Book"
  bytes = value.utf8Start
  count = value.utf8CodeUnitCount
  return 1
}

@main struct Check {
  @MainActor static func main() async throws {
    var failures = [String]()
    func check(_ ok: Bool, _ name: String) {
      if !ok { failures.append(name) }
    }
    let ui = UIApplication.shared
    let app = ui.delegate as! AppDelegate
    let data = Data("answer".utf8)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
    try data.write(to: file)
    defer { try? FileManager.default.removeItem(at: folder) }
    let scene = SceneDelegate()
    let screen = scene.rootViewController as! ScreenController
    ui.connectedScenes = [scene]
    guard wakeSession() == nil else { exit(1) }
    let modules = AppModuleHost()
    app.modules = modules
    let before = hostNow()
    guard wakeSession(start: true) != nil else {
      print("connected scene before layout")
      exit(1)
    }
    ui.connectedScenes = []
    let (time, _) = try await Intent().callTool(1, 2, 3, ToolArguments())
    let first = app.pendingSession!
    check(
      before <= engine.boot && engine.boot <= time && time <= hostNow(), "live clock before open")
    check(first.transport == nil && !first.carrier, "carriers before mount")
    if first.wake.timer != nil {
      let limit = ContinuousClock.now + .seconds(2)
      while engine.fired == 0 && ContinuousClock.now < limit { await Task.yield() }
    }
    check(engine.fired >= time + 1, "timer after tool")
    check(first.actions == ["timer"], "timer pump")
    engine.next = "answer"
    first.publish()
    engine.next = "decline"
    first.reply()
    check(engine.frames.isEmpty, "pending frame")
    check(engine.kept == data, "cold kept read")
    check(engine.transports == 0, "created a transport to read the cache")
    for (name, value) in [("note.values", "1"), ("list.rows", "Book")] {
      let saved = try? Data(contentsOf: folder.appendingPathComponent(name))
      check(saved == Data(value.utf8), name)
    }
    check(
      WidgetCenter.shared.kinds.sorted() == ["list", "note"] && engine.frames.isEmpty, "reload")
    ui.connectedScenes = [SceneDelegate(), SceneDelegate()]
    check(wakeSession() == nil, "multiple scenes")
    ui.connectedScenes = [scene]
    screen.open("/note")
    check(
      screen.restorationActivity == nil && !screen.rootedLaunch,
      "explicit URL overrides restoration")
    let frame = CGRect(x: 0, y: 0, width: 480, height: 320)
    check(app.windowlessSession() === first && app.count == 1, "reuse")
    check(adoptPendingSession(AppDelegate(), frame) == nil, "other app")
    screen.mountSessions(0..<1, location: screen.location) { _ in frame }
    check(screen.soleSession === first && first.frame == frame && app.count == 1, "handoff")
    check(app.pendingSession == nil, "second handoff")
    check(first.carrier && first.transport != nil, "carriers at mount")
    check(openCallSession(modules) && app.pendingSession == nil, "reopened after adoption")
    engine.next = "end"
    first.pumpAppModules()
    check(
      first.modules === modules && first.actions == ["timer", "answer", "decline", "end"],
      "action order")
    check(engine.url == "/note", "launch address")
    let external = SceneDelegate()
    external.owned = false
    ui.connectedScenes = [external, scene]
    check(wakeSession() === first, "unowned scene")
    ui.connectedScenes = []
    first.take()
    if first.viewport != frame.size {
      first.viewport = frame.size
      first.take()
    }
    check(engine.sizes == [frame.size] && engine.frames == [frame.size], "one frame at window size")
    ui.startup = .failed
    app.modules = modules
    check(!openCallSession(modules) && app.pendingSession == nil, "session failure")
    for startup in [UIApplication.Startup.origin, .account, .canvas] {
      ui.startup = startup
      app.modules = modules
      check(
        openCallSession(modules) && app.modules === modules && app.pendingSession == nil,
        "queue for \(startup)")
      ui.requests = 0
      do { _ = try await Intent().callTool(1, 2, 3, ToolArguments()) } catch {}
      check(ui.requests == 1 && app.pendingSession == nil, "foreground continuation for \(startup)")
    }
    if !failures.isEmpty {
      print(failures)
      exit(1)
    }
  }
}
