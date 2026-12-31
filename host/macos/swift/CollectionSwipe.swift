extension MacHistoryInput {
  func beginBack(_ event: NSEvent, _ host: SessionView) -> Bool {
    func top(_ view: SessionView) -> UInt64? {
      guard appMenuAllowsBack(view),
        let page = view.routeRoots.backRoute
      else { return nil }
      return view.snapshot?.entries.first { $0.node == page }?.visit
    }
    guard event.hasPreciseScrollingDeltas, NSEvent.isSwipeTrackingFromScrollEventsEnabled,
      event.phase == .began || event.phase == .changed, let visit = top(host)
    else { return false }
    cancel()
    var stopped = false
    cancelTracking = { stopped = true }
    // AppKit animates a released swipe to either edge. Only the far edge commits.
    event.trackSwipeEvent(
      options: [.lockDirection, .clampGestureAmount], dampenAmountThresholdMin: 0, max: 1
    ) { [weak self, weak host] amount, phase, complete, stop in
      guard let self, !stopped else {
        stop.pointee = true
        return
      }
      guard complete || phase == .cancelled else { return }
      self.cancel()
      guard phase != .cancelled, amount >= 1, let host, top(host) == visit else { return }
      _ = host.performNavigationBack()
    }
    return true
  }
}
