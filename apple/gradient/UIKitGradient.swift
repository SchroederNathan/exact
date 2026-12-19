import UIKit

// A mount can precede trait propagation. Forcing an update here reenters the host's style pass.
@MainActor func gradientIsDark(_ view: UIView) -> Bool {
  // Before iOS 17 ordinary view overrides did not cross controller boundaries.
  guard #available(iOS 17, *) else { return view.traitCollection.userInterfaceStyle == .dark }
  var root = view
  for ancestor in sequence(first: view, next: \.superview) {
    root = ancestor
    if ancestor.traitOverrides.contains(UITraitUserInterfaceStyle.self) {
      return ancestor.traitOverrides.userInterfaceStyle == .dark
    }
    let local = ancestor.overrideUserInterfaceStyle
    if local != .unspecified { return local == .dark }
    guard let controller = ancestor.next as? UIViewController else { continue }
    if controller.traitOverrides.contains(UITraitUserInterfaceStyle.self) {
      return controller.traitOverrides.userInterfaceStyle == .dark
    }
    let inherited = controller.parent?.overrideTraitCollection(forChild: controller)?
      .userInterfaceStyle
    if let inherited, inherited != .unspecified { return inherited == .dark }
    let style = controller.overrideUserInterfaceStyle
    if style != .unspecified { return style == .dark }
    if controller.presentingViewController != nil && controller.parent == nil {
      // UIKit resolves presentation overrides differently when a sheet has its own window.
      let traits = controller.presentationController?.traitOverrides
      if traits?.contains(UITraitUserInterfaceStyle.self) != true { root = ancestor.window ?? root }
      break
    }
  }
  return root.traitCollection.userInterfaceStyle == .dark
}

extension NativeGradient {
  fileprivate func pendingStyle(_ view: UIView) -> Bool {
    let dark = gradientIsDark(view)
    // UIKit may coalesce a later main-queue reversal without sending a trait change.
    if pendingAppearance == nil, dark != (view.traitCollection.userInterfaceStyle == .dark) {
      pendingAppearance = CFRunLoopObserverCreateWithHandler(
        nil, CFRunLoopActivity.beforeWaiting.rawValue, false, CFIndex.max
      ) { [weak self, weak view] _, _ in
        self?.pendingAppearance = nil
        if let view { self?.refresh(dark: gradientIsDark(view), keepBounds: true) }
      }
      CFRunLoopAddObserver(CFRunLoopGetMain(), pendingAppearance, .commonModes)
    }
    return dark
  }
}

@MainActor func syncGradient(_ host: SessionView, _ id: UInt32, _ snapshot: Snapshot) {
  guard let view = host.views[id] else { return }
  NativeGradient.configure(view, snapshot, id)
  guard let gradient = NativeGradient.current(view) else { return }
  let owner = host.layers[id] ?? view.layer
  gradient.paint(
    owner, dark: gradient.pendingStyle(view),
    bounds: owner === view.layer ? host.paintBounds(id, view) : owner.bounds)
}

@MainActor func resetGradient(_ view: UIView) { NativeGradient.clear(view) }

@MainActor func refreshGradient(_ view: UIView, keepBounds: Bool = false) {
  guard let gradient = NativeGradient.current(view) else { return }
  gradient.refresh(dark: gradient.pendingStyle(view), keepBounds: keepBounds)
}

@MainActor func refreshGradientForTraits(_ view: UIView) {
  NativeGradient.current(view)?.refresh(
    dark: view.traitCollection.userInterfaceStyle == .dark, keepBounds: true)
}

extension SceneScroll {
  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    refreshGradientForTraits(self)
  }
}
