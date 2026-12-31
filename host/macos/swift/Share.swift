import AppKit

@inline(__always) private func macTemplatePixels<T>(_: T, _: UInt32, _: NSWindow, _: CGFloat)
  -> NSBitmapImageRep?
{ nil }

/// Assemble a single acknowledged command before entering the system picker.
@MainActor final class MacShare: NSObject, @MainActor NSSharingServicePickerDelegate {
  /// Whether a toolbar item needs a view of its own, so that the picker can open beside it.
  static let anchorsItems = true

  private var decoder = AppleShareDecoder()
  let results = MacShareResults()
  private var subject = ""
  private(set) var picker: NSSharingServicePicker?

  func apply(_ host: SessionView, _ kind: UInt32, _ arg: UInt32) {
    let request = decoder.read(kind, arg)
    guard kind == 15 else { return }
    let ticket = decoder.takeTicket()
    guard let request, picker == nil, present(request, in: host, ticket: ticket) else {
      results.refuse(host, ticket)
      AppleShareDecoder.refused()
      return
    }
  }

  /// The place of an element that has no view of its own.
  private func placeWithoutView(_ host: SessionView, _ id: UInt32, _ owner: NSWindow)
    -> (parent: NSView, frame: CGRect)?
  {
    guard host.views[id] == nil, let scene = host.snapshot else { return nil }
    let place = host.placement(id, in: scene)
    let parent = place.parent
    let frame = place.grid.snapRect(place.frame, origin: place.origin, in: parent)
    guard parent.window === owner, !parent.isHiddenOrHasHiddenAncestor, !isTransparent(parent),
      !frame.isEmpty
    else { return nil }
    return (parent, frame)
  }

  private func boxPixels(_ host: SessionView, _ id: UInt32, _ owner: NSWindow)
    -> NSBitmapImageRep?
  {
    guard let (parent, frame) = placeWithoutView(host, id, owner) else { return nil }
    let parts = host.snapshot?.pictureParts(
      id, in: parent.subviews, view: { mountedMacView(host, $0) },
      paint: { id in
        var views = appOuterShadowCarriers(host, id)
        if let background = host.fieldMaterials[id] { views.append(background) }
        return views
      })
    let views = (parts ?? []).filter { !$0.isHidden && $0.alphaValue > 0 }
    let drawn = drawnMacUniform(host, id, frame.size)
    guard drawn != nil || !views.isEmpty, views.allSatisfy(macPictureReady),
      let pixels = parent.bitmapImageRepForCachingDisplay(in: frame),
      let context = NSGraphicsContext(bitmapImageRep: pixels)?.cgContext
    else { return nil }
    context.clear(context.boundingBoxOfClipPath)
    // Draw in the parent's coordinates, and each view in its own.
    context.concatenate(context.ctm.inverted())
    context.scaleBy(
      x: CGFloat(pixels.pixelsWide) / frame.width, y: CGFloat(pixels.pixelsHigh) / frame.height)
    if parent.isFlipped {
      context.translateBy(x: 0, y: frame.height)
      context.scaleBy(x: 1, y: -1)
    }
    if let drawn = drawn?.cgImage {
      // An image is drawn from its bottom row up.
      context.saveGState()
      context.translateBy(x: 0, y: frame.height)
      context.scaleBy(x: 1, y: -1)
      context.draw(drawn, in: CGRect(origin: .zero, size: frame.size))
      context.restoreGState()
    }
    context.translateBy(x: -frame.minX, y: -frame.minY)
    for view in views {
      let origin = view.convert(CGPoint.zero, to: parent)
      let x = view.convert(CGPoint(x: 1, y: 0), to: parent)
      let y = view.convert(CGPoint(x: 0, y: 1), to: parent)
      context.saveGState()
      context.concatenate(
        CGAffineTransform(
          a: x.x - origin.x, b: x.y - origin.y, c: y.x - origin.x, d: y.y - origin.y,
          tx: origin.x, ty: origin.y))
      view.displayIgnoringOpacity(
        view.convert(frame, from: parent),
        in: NSGraphicsContext(cgContext: context, flipped: view.isFlipped))
      context.restoreGState()
    }
    return pixels
  }

  private func present(_ request: AppleShareDecoder.Request, in host: SessionView, ticket: UInt64?)
    -> Bool
  {
    guard let owner = macInputWindow(host), let content = owner.contentView else { return false }
    guard var items = request.initialItems() else { return false }
    func picture(_ id: UInt32) -> NSImage? {
      let pixels: NSBitmapImageRep?
      var size: NSSize?
      if let scene = host.snapshot, let scale = macTemplateScale(scene, id) {
        pixels = macTemplatePixels(host, id, owner, scale)
      } else if let view = host.mountedPictureView(id, in: owner) {
        pixels = picturePixels(host, id, view)
        size = view.bounds.size
      } else {
        pixels = boxPixels(host, id, owner)
      }
      guard let pixels else { return nil }
      let image = NSImage(size: size ?? pixels.size)
      image.addRepresentation(pixels)
      if !request.title.isEmpty { image.accessibilityDescription = request.title }
      return image
    }
    for id in request.pictures {
      guard let image = picture(id) else { return false }
      items.append(image)
    }
    let preview = request.preview.node.flatMap(picture)
    guard request.preview.node == nil || preview != nil else { return false }
    let retire: (@MainActor () -> Void)?
    do {
      retire = try request.files.insert(into: &items, pictures: request.pictures.count, mac: true) {
        $0
      }
    } catch {
      return false
    }
    guard !items.isEmpty else { return false }
    if let image = preview {
      let title = request.title.isEmpty ? nil : request.title
      items = items.map {
        NSPreviewRepresentingActivityItem(item: $0, title: title, image: image, icon: nil)
      }
    }
    // Capturing a picture can run layout. Choose the anchor after the last capture.
    func anchor(_ id: UInt32) -> (NSView, NSRect)? {
      guard let view = host.mountedPictureView(id, in: owner) else { return nil }
      let rect = view.visibleContentBounds
      return rect.isEmpty ? nil : (view, rect)
    }
    func boxAnchor(_ id: UInt32) -> (NSView, NSRect)? {
      guard let (parent, frame) = placeWithoutView(host, id, owner) else { return nil }
      let rect = frame.intersection(parent.visibleContentBounds)
      return rect.isEmpty ? nil : (parent, rect)
    }
    let source =
      request.origin.flatMap { anchor($0) ?? toolbarAnchor($0, owner) }
      ?? request.pictures.lazy.compactMap { anchor($0) ?? boxAnchor($0) }.first
    let (view, rect) =
      source ?? (
        content, NSRect(x: content.bounds.midX, y: content.bounds.midY, width: 1, height: 1)
      )
    let next = NSSharingServicePicker(items: items)
    next.delegate = results.observe(host, ticket, next, retire) ?? self
    subject = request.title
    picker = next
    next.show(relativeTo: rect, of: view, preferredEdge: .minY)
    return true
  }

  /// ShareToolbar.swift replaces this in an app with a toolbar.
  @inline(__always) private func toolbarAnchor<T>(_: T, _: NSWindow) -> (NSView, NSRect)? { nil }

  func sharingServicePicker(
    _ sender: AppKit.NSSharingServicePicker, didChoose service: NSSharingService?
  ) {
    guard sender === picker else { return }
    if !subject.isEmpty { service?.subject = subject }
    picker = nil
    subject = ""
  }
}
