import UIKit

/// The session clock counts sleep and Core Animation's clock stops, so a start stays in the
/// session's milliseconds and each use reads both clocks.
@MainActor final class AnimationClock: NSObject {
  private weak var view: SessionView?

  func attach(_ view: SessionView) {
    self.view = view
    NotificationCenter.default.addObserver(
      self, selector: #selector(resume), name: UIScene.willEnterForegroundNotification,
      object: nil)
  }

  func detach() { NotificationCenter.default.removeObserver(self) }

  @objc private func resume() {
    view.flatMap(MotionHost.attached(to:))?.followClock()
  }

  /// Choose the occurrence of the wrapping millisecond count within 24 days of now.
  func start(_ ms: UInt32, at now: CFTimeInterval) -> CFTimeInterval {
    guard let session = view?.session else { return now }
    let reading = hostNow() - animationClockOrigin(session)
    let whole = reading.rounded()
    let delta = Int32(bitPattern: ms &- UInt32(truncatingIfNeeded: Int64(whole)))
    return now + (Double(delta) + whole - reading) / 1000
  }
}
