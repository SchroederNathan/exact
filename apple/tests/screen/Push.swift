import CoreGraphics
import Foundation

enum UIBackgroundFetchResult { case noData, newData, failed }
@MainActor final class UIApplication {
  static let shared = UIApplication()
  var delegate: AnyObject? = AppDelegate()
  var connectedScenes = [SceneDelegate]()
}
class UIResponder: NSObject {}
class UIViewController: UIResponder {}
@MainActor final class AppDelegate: TransportAppDelegate {
  func allocateSessionId() -> UInt64 { 1 }
  func sharedExactApp() -> Int { 1 }
}
enum UIScreen {
  static let main = (bounds: CGRect.zero, scale: 1)
}
final class SceneDelegate {
  var delegate: AnyObject? { self }
  var window: SceneDelegate? { self }
  let rootViewController: AnyObject? = ScreenController()
}
final class ScreenController: TransportScreen {
  let isPrimaryScene = true
  var rootedLaunch = false
  var location = "/"
  var restorationActivity: String?
  var sessions = [SessionView]()
  var soleSession: SessionView? { sessions.first }
  func shouldAttachTransport() -> Bool { true }
}
final class SessionView: NSObject {
  let session = UnsafeMutableRawPointer(bitPattern: 1)
  let identity: UInt64 = 1
  var frame = CGRect.zero
  var viewport = CGSize.zero
  var font: Float = 17
  var transport: TransportOwner?
  var bodies = [String]()
  var actions = [String]()
  var pending = Set<UInt64>()
  var frames = 0
  var turns = 0
  init(frame: CGRect, identity: UInt64, openAtCreation: Bool, exactApp: Int) {}
  func sessionError() -> String { "" }
  func dispose() {}
  func setNeedsLayout() {}
  func take() { frames += 1 }
}
func pumpWindowlessModules(_ view: SessionView) { view.turns += 1 }
func exact_session_open(_: UnsafeMutableRawPointer, _: UnsafePointer<UInt8>?, _: Int) -> Bool {
  true
}
func exact_session_resize(_: UnsafeMutableRawPointer, _: Float, _: Float, _: Float) -> Bool { true }

final class URLCarrier {
  var pumped: (() -> Void)?
  var changed: (() -> Void)?
  var closed = false
  var pumps = 0
  init(queue: DispatchQueue) {}
  func attach(session: UnsafeMutableRawPointer, changed: @escaping () -> Void) {
    self.changed = changed
  }
  func install() {}
  func close() { closed = true }
  func pump() { pumps += 1 }
  func takeKept() -> Data? { nil }
  static func openKept(session: UnsafeMutableRawPointer, location: String, kept: Data) -> Bool {
    true
  }
  func preload(exlsURL: URL, planURL: URL?) {}
  func preload(planURL: URL?, location: String) {}
  func preload(planData: Data, location: String) {}
}
@MainActor func exact_push_wake(
  _: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ first: inout UInt64,
  _ end: inout UInt64
) -> Bool {
  let view = wakeSession(start: false)!
  let record = try! JSONDecoder().decode(
    [String: String].self, from: Data(bytes: bytes!, count: count))
  view.bodies.append(record["data"]!)
  view.actions.append(record["action"]!)
  first = UInt64(view.bodies.count)
  end = first + 1
  view.pending.insert(first)
  return true
}
@MainActor func exact_push_pending(_: UnsafeMutableRawPointer, _ first: UInt64, _ end: UInt64)
  -> Bool
{
  precondition(end == first + 1)
  return wakeSession(start: false)!.pending.contains(first)
}

@main struct Check {
  @MainActor static func main() {
    let ui = UIApplication.shared
    let app = ui.delegate as! AppDelegate
    var replies = [[UIBackgroundFetchResult]](repeating: [], count: 4)
    func send(_ index: Int, _ aps: [String: Any]) {
      app.application(ui, didReceiveRemoteNotification: ["aps": aps, "data": ["visitor": index]]) {
        replies[index].append($0)
      }
    }
    send(0, ["content-available": true])
    send(1, ["content-available": 1, "alert": "Visitor"])
    precondition(app.pendingSession == nil)
    send(2, ["content-available": 1])
    send(3, ["content-available": 1])
    let view = app.pendingSession!
    precondition(view.bodies == [#"{"visitor":2}"#, #"{"visitor":3}"#])
    precondition(replies[2].isEmpty && replies[3].isEmpty)
    var answers = 0
    wakeAfterAnswer(app, "approve", #"{"body":"Approved"}"#, .now() + 1) { answers += 1 }
    precondition(ui.connectedScenes.isEmpty && view.actions == ["", "", "approve"])
    precondition(view.bodies.last == #"{"body":"Approved"}"# && answers == 0)
    view.pending.remove(3)
    let carrier = view.transport!.carrier
    precondition(carrier.pumps == 3)
    view.pending.remove(2)
    carrier.changed!()
    guard view.frames == 0 && view.turns == 4 else {
      print("published before adoption")
      exit(1)
    }
    let scene = SceneDelegate()
    ui.connectedScenes = [scene]
    let screen = scene.rootViewController as! ScreenController
    prepareAppTransport(screen)
    let unused = screen.launchTransports[0].carrier
    screen.sessions = [adoptPendingSession(app, .zero)!]
    installAppTransport(screen, screen.sessions[0])
    guard view.transport?.carrier === carrier && !carrier.closed && unused.closed else {
      print("lost transport")
      exit(1)
    }
    carrier.changed!()
    precondition(view.frames == 1)
    let limit = Date().addingTimeInterval(5)
    while replies[2].isEmpty && Date() < limit {
      RunLoop.main.run(mode: .default, before: limit)
    }
    view.pending.remove(1)
    // Let a late answer and the deadline of the answered send both reach the run loop.
    let pass = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, false, CFIndex.max
    ) { _, _ in CFRunLoopStop(CFRunLoopGetMain()) }
    CFRunLoopAddObserver(CFRunLoopGetMain(), pass, .commonModes)
    CFRunLoopRunInMode(.defaultMode, 1, false)
    precondition(answers == 1)
    guard replies == [[.noData], [.noData], [.failed], [.newData]] else {
      print(replies)
      exit(1)
    }
  }
}
