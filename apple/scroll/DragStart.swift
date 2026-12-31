import UIKit

// UIKit drives keyboard scrolling through a press recognizer, without a drag delegate call.
// A wheel uses the scroll view's pan, with no touches. Either can bounce at a limit.
class DragInputScroll: DragInputScrollBase {
  fileprivate var origin: ScrollOrigins?
  fileprivate var keyMotion = false
  fileprivate var wheelCoasting = false
  fileprivate var key: (press: ObjectIdentifier, gesture: UIGestureRecognizer)?

  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    if superview == nil, (delegate as? SessionView)?.views[UInt32(clamping: tag)] !== self {
      resetDragInput(self)
    }
  }

  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    defer { super.pressesBegan(presses, with: event) }
    guard !isDragging else { return }
    for press in presses where press.key != nil {
      guard
        let gesture = press.gestureRecognizers?.first(where: {
          $0.view === self && ($0.state == .began || $0.state == .changed)
        }), key?.press != ObjectIdentifier(press)
      else { continue }
      releaseKey(true)
      let axis = mainAxis(self)
      guard axis.valid else { return }
      endWheelPan(self, coasting: false)
      key = (ObjectIdentifier(press), gesture)
      origin = axis.origins
      // Focus can move the responder chain away before the key comes up.
      gesture.addTarget(self, action: #selector(keyChanged))
      return
    }
  }

  @objc private func keyChanged(_ gesture: UIGestureRecognizer) {
    guard gesture === key?.gesture, gesture.state != .began, gesture.state != .changed else {
      return
    }
    releaseKey(gesture.state != .ended)
  }

  override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    finishKey(presses, cancelled: false)
    super.pressesEnded(presses, with: event)
  }

  override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    finishKey(presses, cancelled: true)
    super.pressesCancelled(presses, with: event)
  }

  private func finishKey(_ presses: Set<UIPress>, cancelled: Bool) {
    guard let key, presses.contains(where: { ObjectIdentifier($0) == key.press }) else { return }
    releaseKey(cancelled)
  }

  fileprivate func releaseKey(_ cancelled: Bool, handingOff: Bool = false) {
    guard key != nil else { return }
    let started = keyMotion && origin == nil
    clearKey()
    guard started, let host = delegate as? SessionView, let id = UInt32(exactly: tag),
      host.views[id] === self
    else { return }
    // UIKit keeps moving after key-up without an animation-end callback.
    if !handingOff { host.scheduleProgrammaticSettle(id, self) }
    scrollDragEndHook(host, self, id, cancelled, false)
  }

  fileprivate func clearKey() {
    key?.gesture.removeTarget(self, action: #selector(keyChanged))
    key = nil
    origin = nil
  }
}

@MainActor func resetDragInput(_ scroll: UIScrollView) {
  guard let port = scroll as? DragInputScroll else { return }
  port.clearKey()
  setScrollDrag(port, UInt32(clamping: port.tag), nil)
  port.keyMotion = false
  port.wheelCoasting = false
}

@MainActor func endWheelPan(_ scroll: UIScrollView, coasting: Bool) {
  guard let port = scroll as? DragInputScroll, port.key == nil else { return }
  port.wheelCoasting = coasting && port.origin != nil
  if !coasting, port.origin != nil {
    port.origin = nil
    setScrollDrag(port, UInt32(clamping: port.tag), nil)
  }
}

@MainActor func keyScrollActive(_ scroll: UIScrollView, ending: Bool) -> Bool {
  guard let port = scroll as? DragInputScroll else { return false }
  if ending && (port.key == nil || port.origin != nil) { port.keyMotion = false }
  return !ending && port.keyMotion
}

@MainActor func scrollDragStartHook(_ view: SessionView, _ id: UInt32) {
  guard let scroll = view.views[id] as? DragInputScroll else { return }
  scroll.releaseKey(true, handingOff: true)
  guard view.views[id] === scroll else { return }
  resetDragInput(scroll)
  let pan = scroll.panGestureRecognizer
  if pan.numberOfTouches == 0 && (pan.state == .began || pan.state == .changed) {
    let axis = mainAxis(scroll)
    if axis.valid {
      scroll.origin = axis.origins
      setScrollDrag(scroll, id, view.snapshot?.node(id)?.generation, pending: true)
    }
    return
  }
  postDragStart(view, id, scroll)
}

@MainActor func indirectScrollMoved(
  _ view: SessionView, _ id: UInt32, _ scroll: UIScrollView, animating: @autoclosure () -> Bool
) -> Bool {
  guard let port = scroll as? DragInputScroll, let origin = port.origin,
    view.views[id] === port
  else { return true }
  if let gesture = port.key?.gesture, gesture.state != .began && gesture.state != .changed {
    port.clearKey()
    return true
  }
  let now = mainAxis(port)
  guard now.valid else { return true }
  if view.reports.applying || animating() {
    port.origin = now.origins
    return true
  }
  let position = now.origins.position
  guard position != origin.position, position != mainAxis(port, at: origin.raw).origins.position
  else { return true }
  port.origin = nil
  let generation = view.snapshot?.node(id)?.generation
  func current() -> Bool {
    view.views[id] === port && view.snapshot?.node(id)?.generation == generation
  }
  if view.reports.pending[id]?.completed == true {
    view.flushReports(finishedOnly: true)
    guard current() else { return false }
  }
  postDragStart(view, id, port)
  if port.wheelCoasting, current() {
    port.wheelCoasting = false
    markScrollDragMoved(port)
    scrollDragEndHook(view, port, id, false, true)
  }
  return current()
}

@MainActor private func postDragStart(_ view: SessionView, _ id: UInt32, _ scroll: DragInputScroll)
{
  guard let snapshot = view.snapshot,
    let row: ExactSceneScrollExtent = snapshot.row(id, .scrollextent),
    row.scroll_events & 1 != 0, let target = snapshot.nativeTarget(id)
  else { return }
  if scroll.key != nil {
    view.reports.settleWork.removeValue(forKey: id)?.cancel()
    scroll.keyMotion = true
  }
  // Posting the start can synchronously replace the scroller.
  setScrollDrag(scroll, id, target.target.generation)
  if !view.nativeInput(target, .scrolldragstart) {
    scroll.keyMotion = false
    setScrollDrag(scroll, id, nil)
  }
}

private func setScrollDrag(_: some UIView, _: UInt32, _: UInt32?, pending: Bool = false) {}
private func scrollDragEndHook(_: some UIView, _: UIScrollView, _: UInt32, _: Bool, _: Bool) {}
private func markScrollDragMoved(_: some UIScrollView) {}
