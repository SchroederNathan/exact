// The colours of a selected item in an app with the uniform renderer: each part of the page has those of
// its own window.

extension SessionView {
  func observeSelectionWindows() {
    for name in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification] {
      NotificationCenter.default.addObserver(
        self, selector: #selector(selectionKeyChanged), name: name, object: nil)
    }
  }

  @objc private func selectionKeyChanged(_: Notification) { refreshSelectionColours(self) }
}

@MainActor func refreshSelectionColours(_ host: SessionView) {
  UniformPages.of(host)?.settingsChanged()
}

@MainActor func uniformIsIdle(_ window: NSWindow?) -> Bool {
  guard let window else { return false }
  return !((window as? ExactWindow)?.sessionView?.isWindowKey ?? window.isKeyWindow)
}

/// What a colour is in an idle window, if it is another one there.
func uniformIdleColour(_ role: UInt32) -> NSColor? {
  switch role << 8 {
  case macSelectedItem: return .unemphasizedSelectedContentBackgroundColor
  case macSelectedItemText: return .unemphasizedSelectedTextColor
  default: return nil
  }
}
