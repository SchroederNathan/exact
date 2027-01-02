import UIKit

@MainActor func wakeSession(start: Bool = false) -> SessionView? {
  guard let app = UIApplication.shared.delegate as? AppDelegate else { return nil }
  let scenes = UIApplication.shared.connectedScenes.compactMap { $0.delegate as? SceneDelegate }
  guard scenes.count <= 1 else { return nil }
  if let pending = app.pendingSession { return pending }
  let window = scenes.first?.window
  // UIKit can connect a background scene without laying out its first window.
  if let screen = window?.rootViewController as? ScreenController, !screen.sessions.isEmpty {
    return screen.soleSession
  }
  return start ? app.windowlessSession() : nil
}

extension AppDelegate {
  private var pendingKey: UnsafeRawPointer {
    unsafeBitCast(SessionView.self, to: UnsafeRawPointer.self)
  }

  fileprivate(set) var pendingSession: SessionView? {
    get { objc_getAssociatedObject(self, pendingKey) as? SessionView }
    set {
      objc_setAssociatedObject(self, pendingKey, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  func windowlessSession() -> SessionView? {
    if let pendingSession { return pendingSession }
    // Leave the first publication for the window. No display link runs before adoption.
    let view = SessionView(
      frame: UIScreen.main.bounds, identity: allocateSessionId(), openAtCreation: false,
      exactApp: sharedExactApp())
    return openPending(view)
  }

  func openPending(_ view: SessionView) -> SessionView? {
    guard let raw = view.session else {
      NSLog("Cannot open windowless session. %@", view.sessionError())
      view.dispose()
      return nil
    }
    #if CLOCK && !RESIDENT
      guard exact_session_live_clock(raw, { hostNow() }) else {
        NSLog("Cannot open windowless session. %@", view.sessionError())
        view.dispose()
        return nil
      }
      view.wake.live = true
    #endif
    guard openWindowless(view, raw) else {
      NSLog("Cannot open windowless session. %@", view.sessionError())
      view.dispose()
      return nil
    }
    pendingSession = view
    return view
  }
}

@MainActor func adoptPendingSession(_ app: AppDelegate?, _ area: @autoclosure () -> CGRect)
  -> SessionView?
{
  adoptPendingSession(app, area(), font: nil)
}

@MainActor func adoptPendingSession(
  _ app: AppDelegate?, _ area: @autoclosure () -> CGRect, font: Float?
)
  -> SessionView?
{
  guard let app, let view = app.pendingSession else { return nil }
  app.pendingSession = nil
  // Only the first open can hydrate kept answers, even if the file appears later.
  objc_setAssociatedObject(view, adoptionKey, true, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  let frame = area()
  view.frame = frame
  let font = font ?? view.font
  if view.viewport != frame.size || view.font != font, let raw = view.session {
    let size = frame.size
    if exact_session_resize(raw, Float(size.width), Float(size.height), font) {
      view.font = font
      view.viewport = size
    }
  }
  view.setNeedsLayout()
  return view
}

private func openWindowless<T>(_: T, _ raw: UnsafeMutableRawPointer) -> Bool {
  let root: StaticString = "/"
  return exact_session_open(raw, root.utf8Start, root.utf8CodeUnitCount)
}

private var adoptionKey: UnsafeRawPointer {
  unsafeBitCast(AppDelegate.self, to: UnsafeRawPointer.self)
}

func openedWithoutWindow(_ view: SessionView) -> Bool {
  objc_getAssociatedObject(view, adoptionKey) != nil
}

@MainActor private func saveWidgetValues<T>(_: T, immediately: Bool) {}

@MainActor func finishWindowlessTurn(_ host: SessionView) {
  pumpWindowlessModules(host)
  #if CLOCK && !RESIDENT
    host.wake.rearm(host)
  #endif
  saveWidgetValues(host, immediately: true)
}

// A timer or HTTP reply can run the app before the first window takes its revision.
func finishWindowlessWake(_ host: SessionView) -> Bool {
  MainActor.assumeIsolated {
    guard (UIApplication.shared.delegate as? AppDelegate)?.pendingSession === host else {
      return false
    }
    finishWindowlessTurn(host)
    return true
  }
}
