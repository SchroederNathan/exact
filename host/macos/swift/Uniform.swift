import AppKit
import IOSurface
import QuartzCore

// What the uniform renderer's pages ask of AppKit (LLP 1172.023.007 D11).

typealias PlatformView = NSView
typealias PlatformColour = NSColor
@available(macOS 26, *)
typealias PlatformContinuation = NSBackgroundExtensionView
/// Below every layer that has a `z-index`.
let uniformDepth = -CGFloat(1 << 34)
/// Whether a link that is not paused always fires. That of a covered window does not.
let uniformLinkIsSteady = false
/// For how many refreshes after a change AppKit still moves what is in a window.
let uniformSettling = 2
/// What says that a window shows other colours or pixels, as on another display or with another accent.
let uniformDisplayChanges = [
  NSWindow.didChangeBackingPropertiesNotification, NSColor.systemColorsDidChangeNotification,
]

extension UniformPages {
  /// A Mac app draws whether its windows are covered or not.
  func watch() {
    #if UNIFORM_CARDS
      bordersSetting = observeMacBorders { [weak self] in self?.settingsChanged() }
    #endif
  }

  /// Has the page drawn with the system's colours as they are now.
  func readColours() {
    #if UNIFORM_SELECTION
      for (top, part) in parts { exact_uniform_idle(view, top, uniformIsIdle(part.view?.window)) }
    #endif
    #if UNIFORM_CARDS
      exact_uniform_bordered(view, macShowsBorders())
    #endif
    #if MAC_SYSTEM_BACKGROUNDS || VECTOR_SYSTEM_COLOURS
      // Its name also says whether the contrast is raised.
      let appearance = NSApp.effectiveAppearance.name.rawValue
      guard coloured != appearance else { return }
      coloured = appearance
      exact_uniform_colours(view, uniformSystemColour)
    #endif
  }
}

#if MAC_SYSTEM_BACKGROUNDS || VECTOR_SYSTEM_COLOURS
  private let uniformSystemColour: @convention(c) (UInt32, Bool, Bool) -> UInt32 = {
    role, dark, idle in
    MainActor.assumeIsolated {
      var appearance = NSApp.effectiveAppearance
      if macAppearanceIsDark(appearance) != dark {
        appearance = NSAppearance(named: dark ? .darkAqua : .aqua)!
      }
      var rgba: UInt32 = 0
      appearance.performAsCurrentDrawingAppearance {
        #if UNIFORM_SELECTION
          let own = idle ? uniformIdleColour(role) : nil
        #else
          let own: NSColor? = nil
        #endif
        guard let colour = (own ?? systemColour(role))?.usingColorSpace(.sRGB) else { return }
        let opaque = uniformColour(
          colour.redComponent, colour.greenComponent, colour.blueComponent)
        rgba = opaque & ~255 | UInt32((colour.alphaComponent * 255).rounded())
      }
      return rgba
    }
  }
#endif

@MainActor func uniformIsOpen(_ host: SessionView) -> Bool { !host.retired && host.layer != nil }

/// Whether the person asks for less motion.
@MainActor var uniformIsStill: Bool {
  NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
}

@MainActor func uniformDrawings(_ host: SessionView) -> Data { macUniformDrawings() }

/// The engine's font for a face and a size that its lines of glyphs name.
let uniformFont: UniformFont = { session, face, size in
  session.flatMap { macTier2FontRef($0, face, size) }
}

/// The font of a face in the lines of a text that the renderer draws, for the text's own view.
@MainActor func drawnMacFont(_ host: SessionView?, _ face: UInt32, _ size: UInt32)
  -> UnsafeRawPointer?
{ host.flatMap(UniformPages.of)?.font(face, size) }

@MainActor func uniformLink(_ host: SessionView, _ target: Any, _ step: Selector)
  -> CADisplayLink
{
  host.displayLink(target: target, selector: step)
}

/// The views that show a page or a sheet of their own, by the node that each shows.
@MainActor func uniformParts(_ host: SessionView) -> [UInt32: NSView] {
  var parts = host.routeOwners.panes
  for node in macUniformDialogs(host) where isExternallyHostedAppDialog(host, node) {
    parts[node] = host.views[node]
  }
  return parts
}

/// The view that a part is drawn in, and where the corner of the part's node is in it, if the scene
/// does not say.
@MainActor func uniformHome(_ host: SessionView, _ top: UInt32, _ view: NSView)
  -> (NSView, CGPoint?)
{
  guard top != 0 else { return (view, nil) }
  // A scroll view would move the drawing.
  if let own = host.views[top], !(own is NSScrollView), own.isDescendant(of: view) {
    return (own, .zero)
  }
  return (view, host.snapshot.map { host.placement(top, in: $0).frame.origin })
}

/// Gives the pictures that were decoded before their views were on a page, or in views that are on none.
@MainActor func uniformOffer(_ host: SessionView) {
  for view in host.views.values { offerMacPicture(view, host) }
}

@MainActor func uniformLayer(_ view: NSView) -> CALayer? { view.layer }

/// Holds the drawing over the effect of a material.
private final class UniformFace: NSView {
  override var isFlipped: Bool { true }
}

/// The view for a drawing over the material of another view.
@MainActor func uniformMaterial(_ host: SessionView, _ view: NSView) -> NSView? {
  guard macosHasMaterial, let box = view as? SceneBoxView,
    let backdrop = box.paintSurface.subviews.first, isAppBackdropSubview(backdrop)
  else { return nil }
  // Glass in a group holds the content of its box. Any other effect is behind that.
  if let content = box.childContainer, content.isDescendant(of: backdrop) { return content }
  if let face = backdrop.subviews.last as? UniformFace { return face }
  let face = UniformFace(frame: backdrop.bounds)
  face.autoresizingMask = [.width, .height]
  face.wantsLayer = true
  backdrop.addSubview(face)
  return face
}

/// The layer of all that is in the view's window.
@MainActor func uniformScreen(_ view: NSView) -> CALayer? { view.window?.contentView?.layer }

/// How much farther than the scene says a scroller's view goes, or nil for any other view.
@MainActor func uniformOverhang(_ host: SessionView, _ id: UInt32, _ view: NSView)
  -> NSEdgeInsets?
{
  uniformScroller(view) == nil ? nil : NSEdgeInsets()
}

/// The layer that a scroller moves with what it holds, and how far it has scrolled.
@MainActor func uniformMoved(_ view: NSView) -> (CALayer, CGPoint)? {
  guard let (clip, document) = uniformScroller(view), let layer = document.layer
  else { return nil }
  let (to, at) = (clip.bounds.origin, document.frame.origin)
  return (layer, CGPoint(x: to.x - at.x, y: to.y - at.y))
}

/// The scroll view says itself when it has moved.
@MainActor func uniformFollow(_: NSView, _: @escaping @MainActor (NSView) -> Void)
  -> NSObjectProtocol?
{
  nil
}

@MainActor func uniformLook(_ host: SessionView, _ view: NSView, _ last: UniformLook?)
  -> UniformLook
{
  let (appearance, window, dark) = (view.effectiveAppearance, view.window, host.isDarkAppearance)
  let colour = window?.isOpaque == true ? window?.backgroundColor : nil
  if let last, last.traits === appearance, last.window === window, last.dark == dark,
    last.behind.first === colour
  {
    return last
  }
  var ground: UInt32 = 0
  if let colour {
    appearance.performAsCurrentDrawingAppearance {
      guard let colour = colour.usingColorSpace(.sRGB) else { return }
      ground = uniformColour(colour.redComponent, colour.greenComponent, colour.blueComponent)
    }
  }
  return UniformLook(
    scale: view.convertToBacking(NSSize(width: 1, height: 1)).width, dark: dark,
    ground: ground, space: window?.colorSpace?.cgColorSpace, window: window, traits: appearance,
    behind: colour.map { [$0] } ?? [])
}

/// Makes the view of a node, or the window's, ready for AppKit's picture of it, of `scale` pixels to a
/// point. AppKit leaves out what the page draws below the view and what a GPU has drawn in it, and draws
/// the layers in a view before all of its subviews. Returns what puts everything back.
@MainActor func uniformStill(
  _ host: SessionView, _ view: NSView, _ node: UInt32?, _ scale: CGFloat?
) -> () -> Void {
  UniformPages.of(host)?.finish()
  let own = CALayer()
  if node != nil { uniformOffer(host) }
  if let node, let still = uniformStill(host, node, view.bounds.size, scale, whole: false) {
    own.contents = still.cgImage
    own.frame = CGRect(origin: view.bounds.origin, size: still.size)
    view.layer?.insertSublayer(own, at: 0)
  }
  let shades = uniformShades(view)
  var drawn: [(CALayer, Any?)] = []
  var layers = [view.layer].compactMap { $0 }
  while let layer = layers.popLast() {
    layers += layer.sublayers ?? []
    // A view's layer has the view as its delegate, and the renderer's have none.
    guard layer.delegate == nil, let contents = layer.contents,
      CFGetTypeID(contents as CFTypeRef) == IOSurfaceGetTypeID()
    else { continue }
    drawn.append((layer, contents))
    layer.contents = uniformImage(contents as! IOSurfaceRef, view.window?.colorSpace?.cgColorSpace)
  }
  return {
    for (layer, contents) in drawn { layer.contents = contents }
    for shade in shades { shade.close() }
    own.removeFromSuperlayer()
  }
}

/// What the page draws of a node, by itself.
@MainActor func uniformStill(
  _ host: SessionView, _ node: UInt32, _ size: CGSize, _ scale: CGFloat?, whole: Bool
) -> NSBitmapImageRep? {
  let scale = scale ?? host.window?.backingScaleFactor ?? 1
  let dark = host.isDarkAppearance
  let pages = UniformPages.of(host)
  guard let image = pages?.still(node, size, scale: scale, dark: dark, whole: whole)
  else { return nil }
  let still = NSBitmapImageRep(cgImage: image)
  still.size = CGSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
  return still
}

/// Stands for a layer that is over a subview, for as long as a picture takes.
private final class UniformShade: NSView {
  private let shown: CALayer, under: CALayer
  override var isFlipped: Bool { true }

  init(_ shown: CALayer, over subview: NSView, _ under: CALayer, in view: NSView) {
    (self.shown, self.under) = (shown, under)
    super.init(frame: view.bounds)
    wantsLayer = true
    view.addSubview(self, positioned: .above, relativeTo: subview)
    layer?.zPosition = shown.zPosition
    layer?.addSublayer(shown)
  }

  required init?(coder: NSCoder) { nil }

  func close() {
    superview?.layer?.insertSublayer(shown, above: under)
    removeFromSuperview()
  }
}

@MainActor private func uniformShades(_ view: NSView) -> [UniformShade] {
  var shades = view.subviews.flatMap(uniformShades)
  var last: NSView?
  var under: CALayer?
  for layer in view.layer?.sublayers ?? [] {
    if let owner = view.subviews.first(where: { $0.layer === layer }) {
      last = owner
    } else if let subview = last, let under, layer.delegate == nil {
      shades.append(UniformShade(layer, over: subview, under, in: view))
      last = shades.last
    }
    under = layer
  }
  return shades
}

/// `window` has the colours of a surface that does not say its own.
private func uniformImage(_ surface: IOSurfaceRef, _ window: CGColorSpace?) -> CGImage? {
  IOSurfaceLock(surface, .readOnly, nil)
  defer { IOSurfaceUnlock(surface, .readOnly, nil) }
  let (rows, height) = (IOSurfaceGetBytesPerRow(surface), IOSurfaceGetHeight(surface))
  let bytes = Data(bytes: IOSurfaceGetBaseAddress(surface), count: rows * height)
  let info =
    CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
  let own = IOSurfaceCopyValue(surface, kIOSurfaceColorSpace)
    .flatMap { CGColorSpace(propertyListPlist: $0) }
  guard let provider = CGDataProvider(data: bytes as CFData), let space = own ?? window
  else { return nil }
  return CGImage(
    width: IOSurfaceGetWidth(surface), height: height, bitsPerComponent: 8, bitsPerPixel: 32,
    bytesPerRow: rows, space: space, bitmapInfo: CGBitmapInfo(rawValue: info), provider: provider,
    decode: nil, shouldInterpolate: false, intent: .defaultIntent)
}
