extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker,
      let registry = windowRegistryStorage as? MacWindowRegistry
    else { fatalError("missing windows or wrong owner") }
    let other = registry.openAuxiliaryWindow(
      planData: planData, url: "/", title: "", size: NSSize(width: 720, height: 510),
      targetId: "exact:window:other", reuse: false, epoch: exact_app_auth_epoch(appHandle))
    defer { other.close() }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func inset() -> CGFloat {
      CGFloat(find("top").flatMap { host.snapshot?.node($0)?.height } ?? -1)
    }
    func library(_ win: NSWindow) -> Bool {
      win.toolbar?.isVisible == true && win.toolbar?.items.map(\.label) == ["Review"]
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline {
          fatalError(
            "\(label), toolbar \(String(describing: window.toolbar?.items.map(\.label))), inset \(inset()), safe \(host.safeAreaInsets.top)"
          )
        }
        window.layoutIfNeeded()
        other.layoutIfNeeded()
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
      fputs("\(label) inset \(inset())\n", stderr)
    }
    until("library") {
      library(window) && library(other) && inset() == host.safeAreaInsets.top && inset() > 0
        && other.contentView?.safeAreaInsets.top == inset()
    }
    let frame = window.frame
    let toolbar = window.toolbar!
    let initial = inset()
    let second = other.toolbar!
    let secondInset = other.contentView!.safeAreaInsets.top
    func checkWindows() {
      precondition(window.frame == frame && window.titleVisibility == .hidden)
      for type in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
        let button = window.standardWindowButton(type)!
        precondition(
          !button.isHidden && frame.height - button.convert(button.bounds, to: nil).minY <= inset())
      }
      precondition(
        other.toolbar === second && library(other)
          && other.contentView!.safeAreaInsets.top == secondInset)
    }
    precondition(host.performAccessiblePress(find("review")!))
    until("review") {
      find("done") != nil && window.toolbar == nil && inset() > 0 && inset() < initial
        && inset() == host.safeAreaInsets.top
    }
    checkWindows()
    let title = inset()
    // Simulate AppKit restoring the old toolbar when leaving its full-screen Space.
    let center = NotificationCenter.default
    func exitSpace() { center.post(name: NSWindow.didExitFullScreenNotification, object: window) }
    let proposed: NSApplication.PresentationOptions = [
      .fullScreen, .autoHideMenuBar, .autoHideDock,
    ]
    func options() -> NSApplication.PresentationOptions {
      window.delegate?.window?(window, willUseFullScreenPresentationOptions: proposed) ?? proposed
    }
    precondition(options() == proposed)
    window.toolbar = toolbar
    exitSpace()
    precondition(window.toolbar == nil && host.safeAreaInsets.top == title)
    var changes: [CGFloat] = []
    let observation = window.observe(\.contentLayoutRect, options: [.old, .new]) { win, change in
      if change.oldValue != change.newValue {
        changes.append(frame.height - win.contentLayoutRect.maxY)
      }
    }
    precondition(host.performAccessiblePress(find("done")!))
    until("library restored") { library(window) && inset() == initial }
    exitSpace()
    observation.invalidate()
    precondition(changes == [initial] && window.toolbar === toolbar)
    checkWindows()
    // Done can also run before AppKit finishes the transition.
    toolbar.isVisible = false
    exitSpace()
    until("exit after Done") { library(window) && inset() == initial }
    checkWindows()
    // Only the worker fixture opts into hover. The two windows share a delegate.
    precondition(options() == (expectsWorker ? proposed.union(.autoHideToolbar) : proposed))
    if expectsWorker {
      func enterSpace(_ win: NSWindow) {
        center.post(name: NSWindow.willEnterFullScreenNotification, object: win)
      }
      toolbar.isVisible = false
      enterSpace(window)
      enterSpace(other)
      toolbar.isVisible = true
      exitSpace()
      precondition(!toolbar.isVisible)
      second.isVisible = false
      center.post(name: NSWindow.didExitFullScreenNotification, object: other)
      precondition(!toolbar.isVisible && second.isVisible)

      // A late exit after a failed entry must leave the user's new choice intact.
      enterSpace(window)
      window.delegate?.windowDidFailToEnterFullScreen?(window)
      toolbar.isVisible = true
      exitSpace()
      precondition(toolbar.isVisible)
      until("library visible") { library(window) && inset() == initial }
      checkWindows()
    }
    precondition(host.performAccessiblePress(find("page")!))
    until("ordinary push") { find("done") != nil && toolbar.items.isEmpty }
    precondition(window.toolbar === toolbar && toolbar.isVisible && inset() == initial)
    precondition(options() == proposed)
    checkWindows()
  }
}
