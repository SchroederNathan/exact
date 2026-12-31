import UIKit
import UserNotifications

/// A push whose `category` has a row in `notification_actions` of app.json.
struct PushAnswer: Decodable {
  struct Header: Decodable { let name, value: String }
  struct Button: Decodable { let id, title: String }
  struct Reply: Decodable {
    var title: String?
    let body: String
  }

  let url: String
  let headers: [Header]?
  let buttons: [Button]
  let unconfirmed: String

  /// The rows that the build checked, by category.
  static func rows() -> [String: Self] {
    try! JSONDecoder().decode([String: Self].self, from: Data(exactPushAnswers.utf8))
  }

  /// What the person reads after a press, or nil when the server has nothing to say. A lost reply
  /// does not mean that the server refused, so any other outcome is `unconfirmed`.
  func reply(to action: String, _ answer: String?) async -> (notice: Reply?, data: String?) {
    let unknown = (Reply(body: unconfirmed), String?.none)
    guard let answer,
      let body = try? JSONEncoder().encode(["action": action, "answer": answer])
    else { return unknown }
    var head = [url, "content-type", "application/json"]
    for header in headers ?? [] { head += [header.name, header.value] }
    let request = Data((head.joined(separator: "\n") + "\n\n").utf8) + body
    guard
      let (status, text) = await exactPushSender.send(request, milliseconds: 8000, limit: 64 << 10)
    else { return unknown }
    if status == 204 { return (nil, "null") }
    guard 200..<300 ~= status || 400..<500 ~= status,
      // JSONDecoder also accepts UTF-16. Contract needs the same reply as UTF-8 JSON.
      !text.contains(0), let data = String(data: text, encoding: .utf8),
      let reply = try? JSONDecoder().decode(Reply.self, from: text), !reply.body.isEmpty
    else { return unknown }
    return (reply, data)
  }
}

/// iOS needs the categories before the app finishes launching.
@MainActor func declarePushAnswers(_: AppDelegate) {
  let categories = PushAnswer.rows().map { name, row in
    let actions = row.buttons.map {
      UNNotificationAction(identifier: $0.id, title: $0.title, options: .authenticationRequired)
    }
    return UNNotificationCategory(identifier: name, actions: actions, intentIdentifiers: [])
  }
  UNUserNotificationCenter.current().setNotificationCategories(Set(categories))
}

/// Whether the host posted this notification after a press.
func answerNotice(_ notification: UNNotification) -> Bool {
  notification.request.content.userInfo["exact.answered"] != nil
}

// PushWake.swift supplies the concrete overload when the root binds pushmessage.
@MainActor private func wakeAfterAnswer<T>(
  _: T, _: String, _: String, _: DispatchTime, _ done: @escaping () -> Void
) -> (() -> Void)? {
  done()
  return nil
}

@MainActor private final class AnswerTask {
  var cancelWake: (() -> Void)?
  private var task: UIBackgroundTaskIdentifier?
  private let done: () -> Void

  init(_ deadline: DispatchTime, _ done: @escaping () -> Void) {
    self.done = done
    task = UIApplication.shared.beginBackgroundTask { [weak self] in self?.finish() }
    DispatchQueue.main.asyncAfter(deadline: deadline) { [weak self] in self?.finish() }
  }

  var active: Bool { task != nil }

  func finish() {
    guard let id = task else { return }
    task = nil
    cancelWake?()
    done()
    if id != .invalid { UIApplication.shared.endBackgroundTask(id) }
  }
}

/// Takes the press of a declared button, and calls `done` once the person can read the outcome.
func answerPush(_ response: UNNotificationResponse, _ done: @escaping @Sendable () -> Void) -> Bool
{
  let request = response.notification.request
  let action = response.actionIdentifier
  guard request.trigger is UNPushNotificationTrigger,
    let row = PushAnswer.rows()[request.content.categoryIdentifier],
    row.buttons.contains(where: { $0.id == action })
  else { return false }
  let (id, title) = (request.identifier, request.content.title)
  let answer = request.content.userInfo["answer"] as? String
  let path = pushPath(response.notification) ?? ""
  let deadline = DispatchTime.now() + 25
  Task { @MainActor in
    let task = AnswerTask(deadline, done)
    let outcome = await row.reply(to: action, answer)
    guard task.active else { return }
    if let reply = outcome.notice {
      let notice = UNMutableNotificationContent()
      notice.title = reply.title ?? title
      notice.body = reply.body
      notice.userInfo = ["exact.answered": true, "navigate": path]
      // The server's push with the same collapse id replaces the notice.
      let request = UNNotificationRequest(identifier: id, content: notice, trigger: nil)
      try? await UNUserNotificationCenter.current().add(request)
    }
    guard task.active, let data = outcome.data,
      let app = UIApplication.shared.delegate as? AppDelegate, DispatchTime.now() < deadline
    else { return task.finish() }
    task.cancelWake = wakeAfterAnswer(app, action, data, deadline, task.finish)
  }
  return true
}
