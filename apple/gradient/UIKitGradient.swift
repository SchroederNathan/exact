import UIKit

// A mount can precede trait propagation. Forcing an update here reenters the host's style pass.
@MainActor private func gradientIsDark(_ view: UIView) -> Bool {
  for ancestor in sequence(first: view, next: \.superview) {
    let local = ancestor.overrideUserInterfaceStyle
    if local != .unspecified { return local == .dark }
    guard let controller = ancestor.next as? UIViewController else { continue }
    if #available(iOS 17, *), controller.traitOverrides.contains(UITraitUserInterfaceStyle.self) {
      return controller.traitOverrides.userInterfaceStyle == .dark
    }
    if let inherited = controller.parent?.overrideTraitCollection(forChild: controller),
      inherited.userInterfaceStyle != .unspecified
    {
      return inherited.userInterfaceStyle == .dark
    }
    let style = controller.overrideUserInterfaceStyle
    if style != .unspecified { return style == .dark }
  }
  return view.traitCollection.userInterfaceStyle == .dark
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
