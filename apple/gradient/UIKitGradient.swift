import UIKit

// A mount can precede trait propagation. Forcing an update here reenters the host's style pass.
@MainActor private func gradientIsDark(_ view: UIView) -> Bool {
  var current = view
  while true {
    let style = current.overrideUserInterfaceStyle
    if style != .unspecified { return style == .dark }
    if let controller = current.next as? UIViewController,
      controller.overrideUserInterfaceStyle != .unspecified
    {
      return controller.overrideUserInterfaceStyle == .dark
    }
    guard let parent = current.superview else {
      return current.traitCollection.userInterfaceStyle == .dark
    }
    current = parent
  }
}

@MainActor func syncGradient(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) {
  guard let view = host.views[id] else { return }
  NativeGradient.configure(view, snapshot, id)
  guard let gradient = NativeGradient.current(view) else { return }
  gradient.paint(host.layers[id] ?? view.layer, dark: gradientIsDark(view))
}

@MainActor func resetGradient(_ view: UIView) {
  NativeGradient.clear(view)
}

@MainActor func refreshGradient(_ view: UIView) {
  guard let gradient = NativeGradient.current(view) else { return }
  gradient.refresh(dark: gradientIsDark(view))
}
