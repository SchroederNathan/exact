import ExactAppModules
import ObjectiveC
import UIKit
import UserNotifications

// https://developer.apple.com/documentation/usernotifications/unusernotificationcenter/delegate
extension AppDelegate: ExactAPNsDelegate {
  @objc func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    guard exactReceivesPush(), Bundle.main.bundleURL.pathExtension == "app" else { return true }
    let center = UNUserNotificationCenter.current()
    let recipient = RemotePush()
    objc_setAssociatedObject(
      self, RemotePush.key(), recipient, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    if center.delegate == nil { center.delegate = recipient }
    return true
  }

  var apns: ExactRemoteNotifications? { installedPush()?.registration }

  @objc func application(
    _ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    apns?.finish(.success(deviceToken))
  }

  @objc func application(
    _ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    apns?.finish(.failure(error))
  }
}

@MainActor
private final class RemotePush: NSObject, UNUserNotificationCenterDelegate {
  private static let token = NSObject()
  static func key() -> UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())
  }
  let registration = ExactRemoteNotifications()
  let pending = NSMapTable<ScreenController, NSMutableArray>.weakToStrongObjects()
  weak var opening: SessionView?

  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
    withCompletionHandler complete: @escaping @Sendable (UNNotificationPresentationOptions) -> Void
  ) {
    let request = notification.request
    guard request.trigger is UNPushNotificationTrigger else { return complete([]) }
    complete(request.content.sound == nil ? [.banner, .list] : [.banner, .list, .sound])
  }

  nonisolated func userNotificationCenter(
    _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
    withCompletionHandler complete: @escaping @Sendable () -> Void
  ) {
    guard let tap = remoteTap(response) else { return complete() }
    let target = response.targetScene
    DispatchQueue.main.async {
      defer { complete() }
      guard installedPush() === self else { return }
      self.receive(tap, target: target, on: nil)
    }
  }

  func receive(_ tap: ExactRemoteTap, target: UIScene?, on launch: ScreenController?) {
    let chosen: ScreenController
    if let launch {
      chosen = launch
    } else if let target {
      // An early callback leaves the receipt for willConnectTo.
      guard target.activationState != .unattached,
        let controller = (target.delegate as? SceneDelegate)?.window?.rootViewController
          as? ScreenController
      else { return }
      chosen = controller
    } else {
      let screens = UIApplication.shared.connectedScenes.compactMap {
        ($0.delegate as? SceneDelegate)?.window?.rootViewController as? ScreenController
      }
      guard screens.count == 1, let screen = screens.first else { return }
      chosen = screen
    }
    guard let path = registration.location(for: tap), let location = localPushLocation(path)
    else { return }
    if chosen.sessions.isEmpty {
      chosen.restorationActivity = nil
      let queue = pending.object(forKey: chosen) ?? NSMutableArray()
      if queue.count < 128 { queue.add(location) }
      pending.setObject(queue, forKey: chosen)
    } else if let destination = chosen.sessions.first, destination.session != nil {
      open(destination, location, launching: false)
    }
  }

  func open(_ view: SessionView, _ location: String, launching: Bool) {
    opening = view
    defer { opening = nil }
    view.open(location, launching: launching)
  }
}

// Keep the notification and its untyped userInfo on the delivery queue.
private func remoteTap(_ response: UNNotificationResponse) -> ExactRemoteTap? {
  let notification = response.notification
  let request = notification.request
  return ExactRemoteTap(
    remote: request.trigger is UNPushNotificationTrigger,
    opened: response.actionIdentifier == UNNotificationDefaultActionIdentifier,
    request: request.identifier, date: notification.date, info: request.content.userInfo)
}

// Bypass scheme, callback and external URL handlers. Rust owns the URL spelling.
private func localPushLocation(_ text: String) -> String? {
  let input = Array(text.utf8)
  var result = [UInt8](repeating: 0, count: 1 + 3 * input.count)
  let count = result.withUnsafeMutableBufferPointer { output in
    exact_app_modules_location(input, input.count, output.baseAddress, output.count)
  }
  return count == 0 ? nil : String(decoding: result.prefix(count), as: UTF8.self)
}

@MainActor private func installedPush() -> RemotePush? {
  guard let app = UIApplication.shared.delegate as? AppDelegate,
    let recipient = objc_getAssociatedObject(app, RemotePush.key()) as? RemotePush
  else { return nil }
  return recipient
}

@MainActor func stageRemoteTap(_ screen: ScreenController, _ options: UIScene.ConnectionOptions) {
  if let response = options.notificationResponse, let tap = remoteTap(response) {
    installedPush()?.receive(tap, target: nil, on: screen)
  }
}

@MainActor func openRemoteTap(_ screen: ScreenController, _ view: SessionView) -> Bool {
  guard let recipient = installedPush(),
    let locations = recipient.pending.object(forKey: screen) as? [String]
  else { return false }
  recipient.pending.removeObject(forKey: screen)
  for (index, location) in locations.enumerated() {
    recipient.open(view, location, launching: index == 0)
  }
  return true
}

@MainActor func openingError(_ view: SessionView, _ message: () -> String) -> String {
  guard installedPush()?.opening === view else { return message() }
  return "The notification link could not open. Open the destination from the app."
}
