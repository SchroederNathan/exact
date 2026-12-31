import AppKit

@inline(__always) private func macSidebarTitleBarInset<T>(_: T) -> CGFloat { 0 }

@MainActor func addMacWindowZoom(to menu: NSMenu) {
  // The build writes the two dimensions together. The shared host also runs apps without them.
  let options = ExactWindow.options
  let named = options["named"] as? [String: [String: Double]]
  guard
    options["idealWidth"] != nil
      || named?.values.contains(where: { $0["idealWidth"] != nil }) == true
  else { return }
  menu.addItem(
    withTitle: macMenuTitle("Zoom"), action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
}

extension ExactWindow {
  // AppKit asks the window itself when its delegate has no standard frame.
  // It keeps the user's frame for the next Zoom.
  @objc func windowWillUseStandardFrame(_ window: NSWindow, defaultFrame visible: NSRect) -> NSRect
  {
    guard let host = sessionView else { return visible }
    let name = macSidebarWindowName(host)
    guard host.isPrimaryWindow || (!name.isEmpty && name != "settings") else { return visible }
    let options = Self.options
    let named = options["named"] as? [String: [String: Double]]
    guard let width = named?[name]?["idealWidth"] ?? options["idealWidth"] as? Double,
      let height = named?[name]?["idealHeight"] ?? options["idealHeight"] as? Double
    else { return visible }
    let content = NSRect(x: 0, y: 0, width: width, height: height + macSidebarTitleBarInset(window))
    let size = frameRect(forContentRect: content).size.atLeast(minSize)
    let w = min(visible.width, size.width)
    let h = min(visible.height, size.height)
    let x = max(visible.minX, min(frame.minX, visible.maxX - w))
    let y = max(visible.minY, min(frame.maxY, visible.maxY) - h)
    return NSRect(x: x, y: y, width: w, height: h)
  }
}
