import AppKit

extension SessionView {
  func mountedPictureView(_ id: UInt32, in owner: NSWindow) -> NSView? {
    guard let view = mountedMacView(self, id), view.window === owner,
      !view.isHiddenOrHasHiddenAncestor,
      !view.bounds.isEmpty, snapshot?.node(id) != nil
    else { return nil }
    return view
  }

  func clipboardPictureView(_ id: UInt32) -> NSView? {
    guard let owner = macInputWindow(self), let view = mountedPictureView(id, in: owner),
      !isTransparent(view)
    else { return nil }
    return view
  }

  func clipboardPNG(_ id: UInt32) -> Data? {
    guard let view = clipboardPictureView(id) else { return nil }
    return picturePixels(self, id, view)?.representation(using: .png, properties: [:])
  }
}

/// Whether the opacity of the view or of an ancestor hides it.
@MainActor func isTransparent(_ view: NSView) -> Bool {
  sequence(first: view, next: \.superview).contains { $0.alphaValue <= 0 }
}

@MainActor func picturePixels(_ host: SessionView, _ id: UInt32, _ view: NSView)
  -> NSBitmapImageRep?
{
  guard macPictureReady(view), let pixels = view.bitmapImageRepForCachingDisplay(in: view.bounds)
  else { return nil }
  let restore = stillMacUniform(host, view, id)
  defer { restore() }
  view.cacheDisplay(in: view.bounds, to: pixels)
  return pixels
}
