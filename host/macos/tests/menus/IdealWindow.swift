extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    guard let window, let visible = window.screen?.visibleFrame,
      let item = NSApp.windowsMenu?.items.first(where: {
        $0.action == #selector(NSWindow.performZoom(_:))
      }),
      let zoom = item.action, item.target == nil
    else { fatalError("missing window or Zoom command") }
    precondition(window.contentView!.frame.size == NSSize(width: 600, height: 500))
    precondition(window.contentMinSize == NSSize(width: 320, height: 240))
    precondition(window.contentMaxSize.width > 1024)

    func checkZoom() {
      let before = window.frame
      let available = window.contentRect(forFrameRect: visible).size
      let ideal = NSSize(width: min(900, available.width), height: min(700, available.height))
      precondition(NSApp.sendAction(zoom, to: window, from: item))
      let content = window.contentView!.frame.size
      guard content == ideal, visible.contains(window.frame), window.isZoomed
      else { fatalError("Zoom from \(before) gave content \(content) in \(visible)") }
      window.performZoom(nil)
      precondition(window.frame == before)
    }
    checkZoom()
    window.toolbar = NSToolbar(identifier: "document")
    window.setContentSize(NSSize(width: 1024, height: 600))
    precondition(window.contentView!.frame.width == 1024)
    window.setFrameOrigin(visible.origin)
    checkZoom()

    let small = NSRect(x: -820, y: 28, width: 800, height: 650)
    precondition(window.windowWillUseStandardFrame(window, defaultFrame: small) == small)
  }
}
