import UIKit

extension AppDelegate {
  func application(
    _ application: UIApplication, didReceiveRemoteNotification userInfo: [AnyHashable: Any],
    fetchCompletionHandler completion: @escaping (UIBackgroundFetchResult) -> Void
  ) {
    let deadline = DispatchTime.now() + 25
    guard let aps = userInfo["aps"] as? [String: Any],
      let flag = aps["content-available"] as? NSNumber, flag == 1,
      CFGetTypeID(flag) != CFBooleanGetTypeID(),
      aps["alert"] == nil, aps["sound"] == nil, aps["badge"] == nil
    else { return completion(.noData) }

    guard
      let data = try? JSONSerialization.data(
        withJSONObject: userInfo["data"] ?? NSNull(), options: [.fragmentsAllowed, .sortedKeys])
    else { return completion(.failed) }
    runPush("", String(decoding: data, as: UTF8.self), deadline, completion)
  }

  @discardableResult fileprivate func runPush(
    _ action: String, _ data: String, _ deadline: DispatchTime,
    _ completion: @escaping (UIBackgroundFetchResult) -> Void
  ) -> PushWake? {
    guard let body = try? JSONEncoder().encode(["action": action, "data": data]),
      let view = wakeSession(start: true), let raw = view.session
    else {
      completion(.failed)
      return nil
    }

    var first: UInt64 = 0
    var end: UInt64 = 0
    let accepted = body.withUnsafeBytes {
      exact_push_wake(raw, $0.bindMemory(to: UInt8.self).baseAddress, $0.count, &first, &end)
    }
    guard accepted else {
      completion(.failed)
      return nil
    }
    if pendingSession === view {
      #if TRANSPORT
        if view.transport == nil { view.installTransport(persistKept: true) }
        pumpAppTransport(view)
      #endif
      finishWindowlessTurn(view)
    } else {
      view.take()
    }
    let wake = PushWake(completion)
    wake.wait(view, first, end, deadline)
    return wake
  }
}

@MainActor @discardableResult func wakeAfterAnswer(
  _ app: AppDelegate, _ action: String, _ data: String, _ deadline: DispatchTime,
  _ done: @escaping () -> Void
) -> (() -> Void)? {
  guard let wake = app.runPush(action, data, deadline, { _ in done() }) else { return nil }
  return { [weak wake] in wake?.finish(.failed) }
}

// Keep the first publication for the scene even when HTTP answers before it connects.
func finishPushTurn(_ view: SessionView) -> Bool {
  MainActor.assumeIsolated {
    guard (UIApplication.shared.delegate as? AppDelegate)?.pendingSession === view else {
      return false
    }
    finishWindowlessTurn(view)
    return true
  }
}

@MainActor private final class PushWake {
  private var completion: ((UIBackgroundFetchResult) -> Void)?
  private var observer: CFRunLoopObserver?
  private let timer = DispatchSource.makeTimerSource(flags: .strict, queue: .main)

  init(_ completion: @escaping (UIBackgroundFetchResult) -> Void) {
    self.completion = completion
  }

  func wait(_ view: SessionView, _ first: UInt64, _ end: UInt64, _ deadline: DispatchTime) {
    // Replies and cancellations enter on main. Check after the carriers drain each turn.
    observer = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, CFIndex.max
    ) { [weak view] _, _ in
      MainActor.assumeIsolated {
        guard let raw = view?.session else { return self.finish(.failed) }
        if DispatchTime.now() >= deadline { return self.finish(.failed) }
        if !exact_push_pending(raw, first, end) { self.finish(.newData) }
      }
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
    timer.setEventHandler { [weak self] in self?.finish(.failed) }
    timer.schedule(deadline: deadline)
    timer.activate()
  }

  func finish(_ result: UIBackgroundFetchResult) {
    guard let reply = completion else { return }
    completion = nil
    timer.cancel()
    if let observer { CFRunLoopObserverInvalidate(observer) }
    observer = nil
    reply(result)
  }
}
