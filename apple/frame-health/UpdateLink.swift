import UIKit

@available(iOS 18.0, *)
extension UIUpdateLink {
  /// A new link is passive by default. Do not change `requiresContinuousUpdates`.
  func observeCommits(_ record: @escaping (Double, UIUpdateInfo, Bool) -> Void) {
    for phase in [
      UIUpdateActionPhase.afterCATransactionCommit, .afterLowLatencyCATransactionCommit,
    ] {
      let lowLatency = phase == .afterLowLatencyCATransactionCommit
      addAction(to: phase) { _, info in
        record(CACurrentMediaTime(), info, lowLatency)
      }
    }
    isEnabled = true
  }
}
