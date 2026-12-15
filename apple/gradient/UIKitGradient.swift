import UIKit

// A mount can precede trait propagation. Forcing an update here reenters the host's style pass.
@MainActor private func gradientIsDark(_ view: UIView) -> Bool {
  var style = view.overrideUserInterfaceStyle
  if style == .unspecified, let controller = view.next as? UIViewController {
    style = controller.overrideUserInterfaceStyle
    if #available(iOS 17, *), controller.traitOverrides.contains(UITraitUserInterfaceStyle.self) {
      style = controller.traitOverrides.userInterfaceStyle
    }
  }
  if style != .unspecified { return style == .dark }
  return view.superview.map(gradientIsDark) ?? (view.traitCollection.userInterfaceStyle == .dark)
}

@MainActor func syncGradient(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) {
  guard let view = host.views[id] else { return }
  NativeGradient.configure(view, snapshot, id)
  NativeGradient.current(view)?.paint(host.layers[id] ?? view.layer, dark: gradientIsDark(view))
}

@MainActor func resetGradient(_ view: UIView) { NativeGradient.clear(view) }

@MainActor func refreshGradient(_ view: UIView) {
  NativeGradient.current(view)?.refresh(dark: gradientIsDark(view))
}
