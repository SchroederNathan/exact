/// A start names the nearest occurrence of a wrapping millisecond on the session clock.
struct MacAnimationStart {
  let ms: UInt32?

  init(_ row: ExactSceneKeyframeAnim) {
    ms = row.flags & MotionAnimFlag.hasStart == 0 ? nil : row.start
  }

  @MainActor func elapsed(_ host: SessionView) -> Double? {
    guard let ms, let session = host.session else { return nil }
    let now = macHostNowMs() - macAnimationOrigin(session)
    let whole = now.rounded()
    let delta = Int32(bitPattern: UInt32(truncatingIfNeeded: Int64(whole)) &- ms)
    return (Double(delta) + now - whole) / 1000
  }
}

extension SessionView {
  // Core Animation stops during sleep. The session counts it.
  @objc func resumeTimedAnimations() {
    guard !retired, let snapshot else { return }
    fades.apply(self, snapshot, fades.timedNodes)
  }
}

extension MacFades {
  fileprivate var timedNodes: [UInt32] {
    states.compactMap { $0.value.start.ms == nil ? nil : $0.key }
  }
}
