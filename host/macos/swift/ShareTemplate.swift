import AppKit

func hasTemplates(_: Snapshot) -> Bool { true }

func macTemplateScale(_ scene: Snapshot, _ id: UInt32) -> CGFloat? {
  guard let site: ExactSceneSite = scene.row(id, .site), site.grouped_edges & 256 == 0
  else { return nil }
  let scale = site.grouped_edges >> 14 & 3
  return scale == 0 ? nil : CGFloat(scale)
}

// A picture can start decoding before its view has a parent.
func macTemplateImageScale(_ scene: Snapshot, _ id: UInt32) -> CGFloat? {
  var parent = scene.parent(id)
  while let node = UInt32(exactly: parent) {
    if let scale = macTemplateScale(scene, node) { return scale }
    parent = scene.parent(node)
  }
  return nil
}

@MainActor private func captureScale(_ view: NSView) -> CGFloat? {
  guard view.window == nil else { return nil }
  var root = view
  while let parent = root.superview { root = parent }
  return root.layer?.value(forKey: "exactTemplateScale") as? CGFloat
}

@MainActor func macTemplateSpace(_ view: SceneIdentifiedView) -> CGColorSpace? {
  captureScale(view) == nil ? nil : CGColorSpace(name: CGColorSpace.sRGB)
}

// Only template apps link this overload. Detached layers have no screen.
@MainActor func macRasterScale(_ view: SceneIdentifiedView, _ backing: @autoclosure () -> CGFloat)
  -> CGFloat
{
  captureScale(view) ?? macRasterScale(view as NSView, backing())
}

@MainActor func macTemplatePixels(
  _ host: SessionView, _ id: UInt32, _ owner: NSWindow, _ scale: CGFloat
) -> NSBitmapImageRep? {
  func loaded(_ view: NSView) -> Bool {
    macPictureReady(view) && view.subviews.allSatisfy(loaded)
  }
  guard let scene = host.snapshot,
    let view = host.views[id], view.superview == nil, !view.bounds.isEmpty, loaded(view)
  else { return nil }
  let width = ceil(view.bounds.width * scale)
  let height = ceil(view.bounds.height * scale)
  guard width <= 16384, height <= 16384, width * height <= 16_777_216,
    let pixels = NSBitmapImageRep(
      bitmapDataPlanes: nil, pixelsWide: Int(width), pixelsHigh: Int(height),
      bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
      colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)?.retagging(with: .sRGB)
  else { return nil }
  pixels.size = view.bounds.size
  func prepare(_ child: NSView) {
    child.layer?.contentsScale = scale
    child.needsDisplay = true
    child.subviews.forEach(prepare)
  }
  view.layer?.setValue(scale, forKey: "exactTemplateScale")
  let previous = view.appearance
  defer {
    view.appearance = previous
    view.layer?.setValue(nil, forKey: "exactTemplateScale")
  }
  prepare(view)
  view.appearance = owner.effectiveAppearance
  host.refreshAppearances(in: scene.subtree([id]))
  view.layoutSubtreeIfNeeded()
  let restore = stillMacUniform(host, view, id, scale)
  defer { restore() }
  view.cacheDisplay(in: view.bounds, to: pixels)
  return pixels
}
