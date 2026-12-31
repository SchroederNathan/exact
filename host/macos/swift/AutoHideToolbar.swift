extension MacWindowRegistry {
  @MainActor func window(
    _ window: NSWindow,
    willUseFullScreenPresentationOptions proposed: NSApplication.PresentationOptions
  ) -> NSApplication.PresentationOptions {
    guard ExactWindow.options["autoHideToolbar"] as? Bool == true,
      let bar = window.toolbar, bar.isVisible, !bar.items.isEmpty,
      !proposed.contains(.hideMenuBar)
    else { return proposed }
    // AppKit requires an auto-hidden menu bar and a hidden or auto-hidden Dock.
    var options = proposed.union([.fullScreen, .autoHideMenuBar, .autoHideToolbar])
    if !options.contains(.hideDock) { options.insert(.autoHideDock) }
    return options
  }

  @MainActor func windowWillEnterFullScreen(_ note: Notification) {
    guard ExactWindow.options["autoHideToolbar"] as? Bool == true,
      let window = note.object as? ExactWindow, let bar = window.toolbar, !bar.items.isEmpty
    else { return }
    objc_setAssociatedObject(
      window, ToolbarVisibility.key, bar.isVisible, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  @MainActor func windowDidFailToEnterFullScreen(_ window: NSWindow) {
    _ = takeToolbarVisibility(window)
  }
}

// The same delegate can have several windows in different Spaces.
private enum ToolbarVisibility {
  static let key = unsafeBitCast(ToolbarVisibility.self, to: UnsafeRawPointer.self)
}

@MainActor private func takeToolbarVisibility(_ window: NSWindow) -> Bool? {
  let key = ToolbarVisibility.key
  guard let visible = objc_getAssociatedObject(window, key) as? Bool else { return nil }
  objc_setAssociatedObject(window, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  return visible
}
