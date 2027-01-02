import UIKit

@MainActor private func followFrameCounts(_ view: SessionView) {
  guard #available(iOS 18.0, *), let window = view.window, let session = view.session else {
    return
  }
  if !attachFrameCounts(session, WindowFrames.of(window).handle) {
    view.refuse(view.sessionError())
  }
}

/// The window can outlive a session. Only a resource read crosses back into the engine.
@available(iOS 18.0, *)
@MainActor private final class WindowFrames {
  private static let key = unsafeBitCast(WindowFrames.self, to: UnsafeRawPointer.self)
  let handle = exact_frame_counts_create()!
  private var counts = UIUpdateCounts()
  private let link: UIUpdateLink

  static func of(_ window: UIWindow) -> WindowFrames {
    if let observer = objc_getAssociatedObject(window, key) as? WindowFrames { return observer }
    let observer = WindowFrames(window)
    objc_setAssociatedObject(window, key, observer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return observer
  }

  private init(_ window: UIWindow) {
    link = UIUpdateLink(view: window)
    link.observeCommits { [weak self] finish, info, lowLatency in
      guard let self else { return }
      counts.commit(at: finish, deadline: info.completionDeadlineTime, lowLatency: lowLatency)
      exact_frame_counts_set(
        handle, UInt32(truncatingIfNeeded: counts.updates), UInt32(truncatingIfNeeded: counts.late))
    }
  }

  deinit { exact_frame_counts_free(handle) }
}
