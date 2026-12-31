// Runs what a press shows against stand-ins for the server, the notification center and UIKit.
import Foundation
import UserNotifications

let exactPushAnswers = """
  {"swap": {"url": "https://a.example/answers", "headers": [{"name": "x-app", "value": "rota"}],
    "buttons": [{"id": "accept", "title": "Accept"}], "unconfirmed": "Not confirmed"}}
  """

final class Server: @unchecked Sendable {
  var next: (status: UInt16, body: Data)?
  var sent: [String] = []
  func send(_ request: Data, milliseconds: UInt64, limit: Int) async -> (
    status: UInt16, body: Data
  )? {
    precondition(milliseconds == 8000)
    sent.append(String(decoding: request, as: UTF8.self))
    await MainActor.run {
      let ui = UIApplication.shared
      ui.now = ui.now + ui.postSeconds
    }
    return next
  }
}
let exactPushSender = Server()

// The probe substitutes this clock for DispatchTime.now() at the two delivery boundaries.
func testTime() -> DispatchTime {
  MainActor.assumeIsolated { UIApplication.shared.now }
}

enum UIBackgroundTaskIdentifier { case invalid, answer }
enum UIBackgroundFetchResult {
  case noData, failed, received

  @MainActor static var newData: Self {
    precondition(UIApplication.shared.wakeSeconds == 0, "reported success after the press deadline")
    return .received
  }
}
@MainActor final class AppDelegate {
  var pendingSession: SessionView?
}
@MainActor final class UIApplication {
  static let shared = UIApplication()
  let delegate: AnyObject? = AppDelegate()
  var events = [[String: String]]()
  var open = 0
  var now = DispatchTime.now() + 60
  var postSeconds = 0.0
  var wakeSeconds = 0.0
  var expireDuringWake = false
  var expiration: (() -> Void)?
  func beginBackgroundTask(expirationHandler: (() -> Void)? = nil) -> UIBackgroundTaskIdentifier {
    expiration = expirationHandler
    open += 1
    return .answer
  }
  func endBackgroundTask(_: UIBackgroundTaskIdentifier) {
    open -= 1
    expiration = nil
  }
}

@MainActor final class SessionView {
  let session = UnsafeMutableRawPointer(bitPattern: 1)
  func take() { preconditionFailure("published before a scene connected") }
}

@MainActor func wakeSession(start: Bool) -> SessionView? {
  let app = UIApplication.shared.delegate as! AppDelegate
  if start && app.pendingSession == nil { app.pendingSession = SessionView() }
  return app.pendingSession
}
func finishWindowlessTurn(_: SessionView) {}

@MainActor func exact_push_wake(
  _: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int, _: inout UInt64,
  _: inout UInt64
) -> Bool {
  let event = try! JSONDecoder().decode(
    [String: String].self, from: Data(bytes: bytes!, count: count))
  let ui = UIApplication.shared
  ui.events.append(event)
  ui.now = ui.now + ui.wakeSeconds
  if ui.expireDuringWake {
    DispatchQueue.main.async {
      ui.expiration?()
      precondition(ui.open == 0, "kept an expired background task")
    }
  }
  return true
}

@MainActor func exact_push_pending(_: UnsafeMutableRawPointer, _: UInt64, _: UInt64) -> Bool {
  UIApplication.shared.expireDuringWake
}

final class UNPushNotificationTrigger: NSObject {}
final class UNNotificationRequest: NSObject {
  let identifier: String
  let content: UNNotificationContent
  let trigger: NSObject?
  init(identifier: String, content: UNNotificationContent, trigger: NSObject?) {
    (self.identifier, self.content, self.trigger) = (identifier, content, trigger)
  }
}
final class UNNotification: NSObject {
  let request: UNNotificationRequest
  init(_ request: UNNotificationRequest) { self.request = request }
}
final class UNNotificationResponse: NSObject {
  let notification: UNNotification
  let actionIdentifier: String
  init(_ notification: UNNotification, _ action: String) {
    (self.notification, actionIdentifier) = (notification, action)
  }
}
final class UNUserNotificationCenter: @unchecked Sendable {
  private static let shared = UNUserNotificationCenter()
  static func current() -> UNUserNotificationCenter { shared }
  var categories: Set<UNNotificationCategory> = []
  var added: [UNNotificationRequest] = []
  func setNotificationCategories(_ all: Set<UNNotificationCategory>) { categories = all }
  func add(_ request: UNNotificationRequest) async throws { added.append(request) }
}
func pushPath(_ notification: UNNotification) -> String? {
  notification.request.content.userInfo["navigate"] as? String
}

@main @MainActor struct Probe {
  /// The notice that a press posts, or nil without one.
  static func press(
    _ status: UInt16?, _ body: String = "", action: String = "accept", answer: Any? = "17",
    category: String = "swap", encoding: String.Encoding = .utf8
  ) async -> UNNotificationRequest? {
    let content = UNMutableNotificationContent()
    content.title = "Swap"
    content.categoryIdentifier = category
    content.userInfo = ["navigate": "/requests/17"]
    content.userInfo["answer"] = answer
    let request = UNNotificationRequest(
      identifier: "swap-17", content: content, trigger: UNPushNotificationTrigger())
    exactPushSender.next = status.map { ($0, body.data(using: encoding)!) }
    let center = UNUserNotificationCenter.current()
    center.added = []
    let response = UNNotificationResponse(UNNotification(request), action)
    let taken = await withCheckedContinuation { done in
      if !answerPush(response, { done.resume(returning: true) }) { done.resume(returning: false) }
    }
    precondition(taken == (action == "accept" && category == "swap"), "took another response")
    return center.added.last
  }

  static func main() async {
    declarePushAnswers(AppDelegate())
    let category = UNUserNotificationCenter.current().categories.first!
    precondition(category.identifier == "swap" && category.actions.map(\.title) == ["Accept"])
    precondition(category.actions[0].options == .authenticationRequired, "answers while locked")

    let good = #"{"title":"Accepted","body":"Friday is yours"}"#
    let notice = await press(200, good)!
    precondition(notice.content.title == "Accepted" && notice.content.body == "Friday is yours")
    precondition(
      notice.identifier == "swap-17" && answerNotice(UNNotification(notice)),
      "not the same notification")
    precondition(notice.content.userInfo["navigate"] as? String == "/requests/17", "lost its page")
    precondition(notice.content.categoryIdentifier.isEmpty, "a notice has buttons")
    let parts = exactPushSender.sent[0].components(separatedBy: "\n\n")
    precondition(
      parts[0] == "https://a.example/answers\ncontent-type\napplication/json\nx-app\nrota")
    let body = try! JSONDecoder().decode([String: String].self, from: Data(parts[1].utf8))
    precondition(body == ["action": "accept", "answer": "17"])

    precondition(
      UIApplication.shared.events == [["action": "accept", "data": good]], "lost the server reply")

    let refused = await press(409, #"{"body":"Taken"}"#)!
    precondition(refused.content.title == "Swap" && refused.content.body == "Taken", "refusal lost")
    let quiet = await press(204)
    precondition(quiet == nil, "an empty answer shows a notice")
    for (status, body) in [
      (nil, ""), (500, good), (302, good), (200, ""), (200, "<html>"), (200, #"{"title":"x"}"#),
      (200, #"{"body":""}"#),
    ] as [(UInt16?, String)] {
      let notice = await press(status, body)
      precondition(notice?.content.body == "Not confirmed", "claimed an outcome: \(body)")
    }
    for encoding in [String.Encoding.utf16, .utf16LittleEndian] {
      let notice = await press(200, good, encoding: encoding)
      precondition(notice?.content.body == "Not confirmed", "confirmed a non-UTF-8 reply")
    }
    let sent = exactPushSender.sent.count
    for answer in [nil, 17] as [Any?] {
      let notice = await press(200, good, answer: answer)
      precondition(notice?.content.body == "Not confirmed")
    }
    let tap = await press(200, good, action: UNNotificationDefaultActionIdentifier)
    let other = await press(200, good, category: "other")
    precondition(tap == nil && other == nil)
    precondition(exactPushSender.sent.count == sent, "sent without an answer")
    precondition(UIApplication.shared.open == 0, "a background task stays open")
    precondition(
      UIApplication.shared.events == [
        ["action": "accept", "data": good],
        ["action": "accept", "data": #"{"body":"Taken"}"#],
        ["action": "accept", "data": "null"],
      ], "delivered an unconfirmed answer")
    let ui = UIApplication.shared
    ui.expireDuringWake = true
    _ = await press(200, good)
    ui.expireDuringWake = false
    precondition(ui.open == 0 && ui.events.count == 4)

    ui.postSeconds = 25
    _ = await press(200, good)
    precondition(ui.events.count == 4, "started a wake after the press deadline")
    ui.postSeconds = 8
    ui.wakeSeconds = 17
    _ = await press(200, good)
    precondition(ui.open == 0 && ui.events.count == 5)

    ui.wakeSeconds = 0
    _ = await press(200, "\u{FEFF}" + good)
    precondition(
      ui.events.last?["data"] == good && ui.events.count == 6, "forwarded a byte-order mark")
    print("ok")
  }
}
