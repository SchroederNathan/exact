import UIKit

extension KeyboardResizeMain {
  static func motion(
    _ controller: ScreenController, _ session: SessionView, _ window: KeyboardWindow
  ) {
    let root = controller.view!
    let panel = UIView(frame: root.bounds)
    session.addSubview(panel)
    defer { panel.removeFromSuperview() }
    let change = UIResponder.keyboardWillChangeFrameNotification
    func send(_ y: CGFloat, duration: Double, local: Bool = true) {
      let end = CGRect(x: 0, y: y, width: 390, height: 844 - y)
      NotificationCenter.default.post(
        name: change, object: window.screen,
        userInfo: [
          UIResponder.keyboardFrameEndUserInfoKey: NSValue(cgRect: end),
          UIResponder.keyboardIsLocalUserInfoKey: local,
          UIResponder.keyboardAnimationDurationUserInfoKey: duration,
          UIResponder.keyboardAnimationCurveUserInfoKey: 2,
        ])
    }
    func frames(_ view: SessionView, enabled: Bool = true) -> Double {
      let wasEnabled = UIView.areAnimationsEnabled
      UIView.setAnimationsEnabled(false)
      defer { UIView.setAnimationsEnabled(wasEnabled) }
      var observed = [Double]()
      applyKeyboardLayout(view, enabled: enabled) {
        observed.append(UIView.areAnimationsEnabled ? UIView.inheritedAnimationDuration : 0)
      }
      check(observed.count == 1 && !UIView.areAnimationsEnabled, "keyboard layout escaped its pass")
      return observed.first ?? -1
    }
    // The window, owner and retained frame pass can run on separate main turns.
    let start = CACurrentMediaTime()
    send(508, duration: 2)
    finishQueuedWork()
    check(frames(session) == 0, "a non-geometry revision borrowed the keyboard animation")
    reportKeyboardResize(session, source: session, changed: true)
    finishQueuedWork()
    let duration = frames(session)
    let earliest = 2 - (CACurrentMediaTime() - start)
    check(
      duration > 0 && duration + 0.001 >= earliest && duration <= 2,
      "a queued viewport lost the keyboard duration")
    check(frames(session) == 0, "a later revision replayed the keyboard animation")
    reportKeyboardResize(session, source: session, changed: true)
    check(frames(session) == 0, "a duplicate viewport restarted keyboard motion")
    send(508, duration: 0.71)
    reportKeyboardResize(session, source: panel, changed: true)
    send(556, duration: 0, local: false)
    check(frames(session) > 0, "a full-height sheet lost its keyboard animation")
    send(556, duration: 0.68)
    reportKeyboardResize(session, source: panel, changed: true)
    send(621, duration: 0)
    reportKeyboardResize(session, source: panel, changed: true)
    check(frames(session) == 0, "interactive keyboard movement inherited a previous duration")
    send(540, duration: 0.68)
    reportKeyboardResize(session, source: panel, changed: true)
    check(
      frames(session, enabled: false) == 0 && frames(session) == 0,
      "navigation or replacement left a keyboard animation pending")
    reportKeyboardResize(session, source: session, changed: false)
    check(frames(session) == 0, "an unchanged resize animated the next update")
    send(510, duration: 0.68)
    reportKeyboardResize(session, source: panel, changed: true)
    controller.sessions = []
    check(frames(session) == 0, "a detached session retained keyboard motion")
    controller.sessions = [session]
    send(532, duration: 0.68)
    reportKeyboardResize(session, source: panel, changed: true)
    postKeyboard(
      UIResponder.keyboardDidChangeFrameNotification,
      screenRect: CGRect(x: 0, y: 532, width: 390, height: 312))
    check(frames(session) == 0, "settled keyboard motion leaked into a later layout")
    NotificationCenter.default.post(
      name: UIResponder.keyboardWillHideNotification, object: window.screen,
      userInfo: [
        UIResponder.keyboardAnimationDurationUserInfoKey: 0.5,
        UIResponder.keyboardAnimationCurveUserInfoKey: 7,
      ])
    reportKeyboardResize(session, source: panel, changed: true)
    check(frames(session) > 0, "keyboard dismissal lost its native timing")
    postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)

    // A pending frame normally completes before the run loop sleeps. The
    // keyboard has to finish that same frame during the notification.
    session.viewportUpdatePending = true
    defer {
      session.viewportUpdatePending = false
      session.measure = nil
      session.acknowledgement.map(CFRunLoopObserverInvalidate)
      session.acknowledgement = nil
    }
    var measurements = 0
    session.measure = {
      measurements += 1
      reportKeyboardResize(session, source: session, changed: true)
      session.take()
      reportKeyboardResize(session, source: panel, changed: true)
      session.take()
    }
    let previous = session.takes
    send(481, duration: 0.72)
    check(
      measurements == 1 && session.takes == previous + 1,
      "the viewport and owner must publish together")
    // Deliver a terminal command through the same boundary as a real frame.
    let old = observeLayoutFrame { _ in }
    let current = observeLayoutFrame { _ in }
    session.acknowledgement = current
    defer {
      old.map(CFRunLoopObserverInvalidate)
      current.map(CFRunLoopObserverInvalidate)
    }
    var blur: (() -> Void)?
    let ack = ExactSceneAcknowledgement(revision: 10)
    session.applyFieldCommands(session.session!, ack, afterFrame: { blur = $0 })
    var blurs = 0
    let beforeBlur = session.takes
    session.onBlur = {
      blurs += 1
      check(session.acknowledgement == nil, "terminal blur still held the frame")
      send(597, duration: 0.68)
    }
    check(
      !releaseLayoutFrame(session, old, afterFrame: blur)
        && session.acknowledgement === current && blurs == 0,
      "a stale frame dismissed the keyboard")
    check(
      releaseLayoutFrame(session, current, afterFrame: blur)
        && !releaseLayoutFrame(session, current, afterFrame: blur)
        && blurs == 1 && session.takes == beforeBlur + 1,
      "terminal blur must publish one keyboard layout")
    session.onBlur = nil
    var fast = 0
    let stored = observePendingFrame(session) { observer, keyboard in
      check(keyboard && UIView.inheritedAnimationDuration > 0, "missed the keyboard transaction")
      fast += 1
      if fast == 1 { send(499, duration: 0.68) }
      CFRunLoopObserverInvalidate(observer)
    }
    session.acknowledgement = stored
    send(493, duration: 0.68)
    check(fast == 1, "the keyboard must finish its waiting frame once")
    send(510, duration: 0.68)
    check(fast == 1, "an invalidated observer accepted another frame")
    let other = observeLayoutFrame { _ in }
    session.acknowledgement = other
    defer { other.map(CFRunLoopObserverInvalidate) }
    send(536, duration: 0.68)
    check(fast == 1, "a replacement frame ran the retired callback")
    let beforeEdit = measurements
    session.applyingFieldRevision = true
    send(553, duration: 0.68)
    session.applyingFieldRevision = false
    check(measurements == beforeEdit, "keyboard capture interrupted a field revision")
    let untouched = observePendingFrame(session) { _, _ in
      check(false, "an unchanged keyboard update finished an unrelated frame")
    }
    session.acknowledgement = untouched
    session.measure = {
      reportKeyboardResize(session, source: session, changed: false)
      session.take()
    }
    send(520, duration: 0.68)
    withExtendedLifetime((stored, other, untouched)) {}
  }
}
