import AppKit

func macPreferredSymbol(_ scene: Snapshot, _ id: UInt32) -> Bool {
  guard let style: ExactSceneImageStyle = scene.row(id, .imagestyle) else { return false }
  return style.symbol_rendering >> 7 & 3 == 3
}

extension SceneImageView {
  @objc private func accentChanged(_ notification: Notification) {
    guard let host = enclosingSessionView(nodeId), !host.retired, host.views[nodeId] === self else {
      return
    }
    host.refreshAppearances(in: [nodeId])
  }

  func preferredInk(
    _ tint: NSColor?, _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ drawing: NSAppearance
  )
    -> NSColor?
  {
    let center = NotificationCenter.default
    let change = NSColor.systemColorsDidChangeNotification
    center.removeObserver(self, name: change, object: nil)
    guard macPreferredSymbol(scene, id), let tint else { return tint }
    center.addObserver(self, selector: #selector(accentChanged(_:)), name: change, object: nil)
    if let ink = macSidebarInk(host.sidebarLists, host.isWindowKey, scene, id) { return ink }
    // The bitmap cache must distinguish two resolutions of the same dynamic accent.
    let resolved = NSTintConfiguration(preferredColor: tint).equivalentContentTintColor ?? tint
    var ink: NSColor?
    drawing.performAsCurrentDrawingAppearance { ink = resolved.usingColorSpace(.extendedSRGB) }
    return ink ?? resolved
  }
}

@inline(__always) private func macSidebarInk<T>(_: T, _: Bool, _: Snapshot, _: UInt32) -> NSColor? {
  nil
}
