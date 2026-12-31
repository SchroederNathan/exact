extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let host = sessionView, let visible = window.screen?.visibleFrame,
      let registry = windowRegistryStorage as? MacWindowRegistry
    else { fatalError("missing windows") }

    func open(_ target: String?) -> ExactWindow {
      registry.openAuxiliaryWindow(
        planData: planData, url: "/all", title: "", size: NSSize(width: 800, height: 500),
        targetId: target, reuse: false, epoch: exact_app_auth_epoch(appHandle))
    }

    func checkZoom(_ win: ExactWindow) {
      win.layoutIfNeeded()
      let before = win.frame
      let page = win.sessionView!
      let inset = before.height - page.frame.height
      let ideal = NSSize(width: min(900, visible.width), height: min(700, visible.height - inset))
      win.performZoom(nil)
      win.layoutIfNeeded()
      guard page.frame.size == ideal, win.isZoomed, visible.contains(win.frame) else {
        fatalError("Zoom gave the page \(page.frame.size) with \(inset) points above it")
      }
      win.performZoom(nil)
      precondition(win.frame == before)
    }

    precondition(window.styleMask.contains(.fullSizeContentView))
    precondition(
      host.frame.height == window.contentLayoutRect.height
        && host.frame.height < window.frame.height)
    checkZoom(window)
    precondition(host.performAccessiblePress(host.testIds.first { $0.value == "cover" }!.key))
    window.layoutIfNeeded()
    precondition(host.frame.height == window.frame.height)
    checkZoom(window)

    checkZoom(open("exact:window:draft"))
    let unnamed = open(nil)
    precondition(unnamed.windowWillUseStandardFrame(unnamed, defaultFrame: visible) == visible)
  }
}
