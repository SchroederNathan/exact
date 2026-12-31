import UIKit

private func variableSymbol<T>(_: String, _: T, _: UIImage.SymbolConfiguration?) -> UIImage? { nil }

@inline(__always) private func scaledSymbol<T>(_ font: T, _: UInt32) -> T { font }

@inline(__always) private func updateBorrowedPicture<T>(_: T) {}

final class SceneImageView: UIImageView {
  #if IMAGE_CONTROL_HIT
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
      // A picture inside a control contributes its pixels and size. The enclosing control takes the tap.
      var ancestor = superview
      while let view = ancestor {
        if view is UIControl { return false }
        ancestor = view.superview
      }
      return super.point(inside: point, with: event)
    }
  #endif
  var edgeBindings: [NSLayoutConstraint] = []
  private var backdrop: (UIView, UIImageView)?
  // The variable value uses 30 bits. The remaining two hold the optical scale.
  private var symbolKey: UInt32 = 0
  var imageEdges: UInt32 = 0 {
    didSet { if imageEdges != oldValue { remountEdges() } }
  }
  override var preferredSymbolConfiguration: UIImage.SymbolConfiguration? {
    didSet { backdrop?.1.preferredSymbolConfiguration = preferredSymbolConfiguration }
  }
  private var lastBlurBounds: CGSize = .zero
  var imageBlur: (radius: CGFloat, render: (UIImage, CGSize, UIView.ContentMode) -> UIImage?)? {
    didSet { refreshBitmap() }
  }
  // Keep the decoded pixels so clearing either effect restores the other.
  var displayedImage: UIImage? {
    didSet { refreshBitmap() }
  }
  #if UNIFORM
    /// The renderer resamples the whole picture, whatever its fit is.
    private static let wholeFit: UInt32 = 4
    /// What the renderer draws in place of this view, by the name that the scene gives it. A template
    /// without a tint has the colour that UIKit gives it.
    var uniformPicture: (source: String, image: CGImage)? {
      let shown = displayedImage.map { (source, $0) } ?? standIn(self).map { ($0.2, $0.0) }
      guard kind != 2, let (name, image) = shown,
        image.renderingMode != .alwaysTemplate || authoredTint != nil, let pixels = image.cgImage
      else { return nil }
      return (name, pixels)
    }
    func lendPicture(to host: SessionView, standsIn: Bool = false) {
      guard let picture = uniformPicture else { return }
      UniformPages.of(host)?.give(picture.source, picture.image, standsIn: standsIn)
    }
  #else
    func lendPicture(to _: SessionView, standsIn _: Bool = false) {}
  #endif
  private func refreshBitmap() {
    lastBlurBounds = bounds.size
    var image = displayedImage ?? standIn(self)?.0
    #if UNIFORM
      if uniformPicture != nil { image = nil }
    #endif
    if let blur = imageBlur, let original = image, !bounds.isEmpty {
      image = blur.render(original, bounds.size, contentMode) ?? original
    }
    if kind == 1, authoredTint != nil { image = image?.withRenderingMode(.alwaysTemplate) }
    if let backdrop { backdrop.1.image = image } else { super.image = image }
  }
  override func didMoveToWindow() {
    super.didMoveToWindow()
    if imageEdges != 0 && (window == nil || backdrop == nil) { remountEdges() }
  }
  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    if imageEdges != 0 { remountEdges() }
  }
  private func remountEdges() {
    // Offset anchors can outlive the old backdrop during a navigation transition.
    NSLayoutConstraint.deactivate(edgeBindings)
    edgeBindings = []
    backdrop?.0.removeFromSuperview()
    backdrop = mountImageEdges(self, imageEdges)
    backdrop?.1.preferredSymbolConfiguration = preferredSymbolConfiguration
    if backdrop != nil { super.image = nil }
    refreshBitmap()
    updateMode()
  }

  #if VECTORS
    weak var templateCatalogue: VectorCatalogue?
    private func template(_ size: CGSize) -> UIImage? {
      templateCatalogue?.templateImage(
        source, points: max(17, size.width, size.height),
        scale: max(1, traitCollection.displayScale))
    }
  #endif
  private(set) weak var loader: ImageLoader? {
    didSet {
      guard waits, loader !== oldValue else { return }
      oldValue?.waiting.remove(self)
      loader?.waiting.add(self)
    }
  }
  private var interest: (URL, UUID)? { didSet { noteWait() } }
  private var assetInterest: (NSString, UUID)? { didSet { noteWait() } }
  var hasActiveImageInterest: Bool {
    interest != nil || (cacheOnlyImage(kind) && assetInterest != nil)
  }
  var hasDeferredLazyLoad: Bool { deferredLazySize != nil }
  private var deferredLazySize: CGSize? { didSet { noteWait() } }
  private var waits = false
  var waitsForPicture: Bool { interest != nil || assetInterest != nil }
  /// Keeps this view in the loader's list while it waits, so that a scroll need not look for it.
  private func noteWait() {
    if waits && !waitsForPicture { updateBorrowedPicture(self) }
    let now = waitsForPicture || deferredLazySize != nil
    guard now != waits else { return }
    waits = now
    if now { loader?.waiting.add(self) } else { loader?.waiting.remove(self) }
  }
  private var lazyLoading = false
  private var identity = UUID()
  private var source = "", label: String?, kind: UInt32 = 0, fit: UInt32 = 0
  var loadedKind: UInt32 { kind }
  var symbolSource: String { source }
  var symbolFace: UIImageView { backdrop?.1 ?? self }
  private var symbolFont: UIFont?
  private var pixels = CGSize.zero
  private(set) var natural = CGSize.zero
  var nearbySpec: (url: URL, pixels: CGSize, fit: UInt32, scale: CGFloat)? {
    guard kind == 0, !lazyLoading, pixels != .zero, let url = URL(string: source),
      url.scheme == "https" || url.scheme == "http", url.host != nil
    else { return nil }
    #if UNIFORM
      let fit = Self.wholeFit
    #endif
    return (url, pixels, fit, window?.screen.scale ?? UIScreen.main.scale)
  }
  private(set) var loadPriority: ImagePriority = .visible
  var renewed = false
  #if ACCEPTANCE
    weak var mountProbe: AnyObject?
  #endif
  #if DEVELOPMENT
    private var loadFailure = ""
    private func clearLoadFailure() { loadFailure = "" }
  #else
    private func clearLoadFailure() {}
  #endif
  private var onNatural: ((CGSize?) -> Void)?
  private var decodedOnMain = false
  private var authoredTint: UIColor? {
    didSet {
      if kind == 1 && (oldValue == nil) != (authoredTint == nil) { refreshBitmap() }
    }
  }
  private var hasCornerClip = false
  #if COLOUR_SCOPES
    var scopeTint: UIColor? { didSet { applyImageTint() } }
    func clearImageScopeTint() { scopeTint = nil }
    private func applyImageTint() {
      tintColor =
        (kind == 1 || kind == 2 || displayedImage?.renderingMode == .alwaysTemplate
          ? authoredTint : nil)
        ?? scopeTint
    }
  #endif
  deinit {
    guard let loader, interest != nil || assetInterest != nil else { return }
    let cancel = { [interest, assetInterest] in
      if let (url, ticket) = interest { loader.cancel(url, ticket) }
      if let (key, ticket) = assetInterest { loader.cancelAsset(key, ticket) }
    }
    if Thread.isMainThread { cancel() } else { DispatchQueue.main.async(execute: cancel) }
  }
  var listSymbol = false
  var recycledImage = false
  /// The view goes to another item: it returns to what a newly made view holds, whatever its
  /// previous source, so the entering item asks as a new view asks. The leaving item's request
  /// and natural-size callback are dropped by identity.
  func resetRecycledImage() {
    listSymbol = false
    imageBlur = nil
    preferredSymbolConfiguration = nil
    imageEdges = 0
    recycledImage = true
    frame = .zero
    cancelImage()
    source = ""
    label = nil
    kind = 0
    fit = 0
    loader = nil
    onNatural = nil
    deferredLazySize = nil
    lazyLoading = false
    decodedOnMain = false
    authoredTint = nil
    tintColor = nil
    clipCorners(from: nil)
    clearImageScopeTint()
    clearLoadFailure()
  }
  func shows(symbol: String, _ font: UIFont?, _ scale: UInt32) -> Bool {
    symbolFont == font && symbolKey >> 30 == scale && source.utf8.elementsEqual(symbol.utf8)
  }
  /// UIKit draws a symbol again when its image or size changes. A view whose next item shows
  /// the same symbol keeps both and drops the rest of what the leaving item set. The entering
  /// item has yet to hear the symbol's size, so its next configuration counts as renewed.
  func keepRecycledSymbol() {
    if imageBlur != nil { imageBlur = nil }
    imageEdges = 0
    (recycledImage, renewed, label, onNatural) = (true, true, nil, nil)
    cancelImageRequest()
    clipCorners(from: nil)
    clearImageScopeTint()
    clearLoadFailure()
  }
  func clipCorners(from layer: CALayer?) {
    if let m = layer?.mask as? CAShapeLayer, let p = m.path {
      let c = (self.layer.mask as? CAShapeLayer) ?? CAShapeLayer()
      (c.frame, c.contentsScale, c.path) = (m.frame, m.contentsScale, p)
      if self.layer.mask !== c { self.layer.mask = c }
      if self.layer.cornerRadius != 0 { self.layer.cornerRadius = 0 }
      hasCornerClip = true
    } else if let l = layer, l.cornerRadius > 0 {
      if self.layer.mask != nil { self.layer.mask = nil }
      if self.layer.cornerRadius != l.cornerRadius { self.layer.cornerRadius = l.cornerRadius }
      if self.layer.cornerCurve != l.cornerCurve { self.layer.cornerCurve = l.cornerCurve }
      if self.layer.maskedCorners != l.maskedCorners { self.layer.maskedCorners = l.maskedCorners }
      hasCornerClip = true
    } else if hasCornerClip {
      (hasCornerClip, self.layer.cornerRadius, self.layer.mask) = (false, 0, nil)
    }
    updateMode()
  }
  func cancelImage() {
    clearArrival(self)
    clearPicture()
  }
  private func clearPicture() {
    cancelImageRequest()
    deferredLazySize = nil
    symbolFont = nil
    symbolKey = 0
    (source, displayedImage, pixels, natural) = ("", nil, .zero, .zero)
  }
  func retireImage(keepingDisplay: Bool) {
    guard keepingDisplay else { return cancelImage() }
    clearArrival(self)
    cancelImageRequest()
    loader = nil
    onNatural = nil
  }
  private func cancelImageRequest() {
    if !source.isEmpty { notifyImageMountRemoved(cancelled: interest != nil) }
    identity = UUID()
    if let (url, ticket) = interest { loader?.cancel(url, ticket) }
    interest = nil
    if let (key, ticket) = assetInterest { loader?.cancelAsset(key, ticket) }
    assetInterest = nil
  }
  func setImagePriority(_ priority: ImagePriority) {
    loadPriority = priority
    if let (url, ticket) = interest {
      loader?.updatePriority(url, ticket, to: priority)
    } else if cacheOnlyImage(kind), let (key, ticket) = assetInterest {
      loader?.updateAssetPriority(key, ticket, to: priority)
    } else if let sz = deferredLazySize, priority != .behind, kind != 2 {
      deferredLazySize = nil
      requestIfSized(true, in: sz)
    }
  }
  func configure(
    source: String, kind: UInt32, fit: UInt32, tint: UIColor?, label: String,
    loader: ImageLoader, initialSize: CGSize? = nil, lazy: Bool = false,
    symbolFont: UIFont? = nil, symbolValue: UInt32 = 0, symbolScale: UInt32 = 0,
    onNatural: ((CGSize?) -> Void)? = nil
  ) {
    self.lazyLoading = lazy
    let refit = self.fit != fit
    self.onNatural = onNatural
    self.fit = fit
    if self.label != label {
      self.label = label
      accessibilityLabel = label
      isAccessibilityElement = !label.isEmpty
      accessibilityTraits = .image
    }
    authoredTint = tint
    #if !COLOUR_SCOPES
      let nextTint =
        kind == 1 || kind == 2 || displayedImage?.renderingMode == .alwaysTemplate ? tint : nil
      if tintColor != nextTint { tintColor = nextTint }
    #endif
    let changed = self.kind != kind || !self.source.utf8.elementsEqual(source.utf8)
    let wasRenewed = renewed
    renewed = false
    if changed {
      let previous = displayedImage
      let previousSize = natural
      let retain =
        !wasRenewed && !source.isEmpty && self.kind != 2 && kind != 2 && !cacheOnlyImage(kind)
      clearPicture()
      self.source = source
      self.kind = kind
      self.loader = loader
      if retain && !wantsStandIn(self) {
        displayedImage = previous
        natural = previousSize
      }
      if source.isEmpty { onNatural?(nil) }
    }
    let key = symbolValue | symbolScale << 30
    let fontChanged =
      kind == 2 && (self.symbolFont != symbolFont || symbolKey >> 30 != symbolScale)
    if kind == 2, !source.isEmpty, changed || fontChanged || symbolKey != key {
      self.symbolFont = symbolFont
      symbolKey = key
      let configuration = scaledSymbol(
        symbolFont.map { UIImage.SymbolConfiguration(font: $0) }, symbolScale)
      func symbol() -> UIImage? {
        symbolNamed(source) {
          variableSymbol($0, symbolValue, configuration)
            ?? UIImage(systemName: $0, withConfiguration: configuration)
        }
      }
      #if VECTORS
        displayedImage = template(initialSize ?? bounds.size) ?? symbol()
      #else
        displayedImage = symbol()
      #endif
      if displayedImage == nil {
        NSLog(
          "Exact refused image: unknown system symbol %@; choose an installed system symbol",
          plainSymbol(source))
      }
      var size = displayedImage?.size ?? .zero
      // Symbols of one font share its line height, so labels below a row of them line up.
      if let image = displayedImage, image.isSymbolImage {
        let line = (symbolFont ?? .systemFont(ofSize: UIFont.labelFontSize)).lineHeight
        size.height = max(size.height, ceil(line * image.scale) / image.scale)
      }
      if changed || wasRenewed || (fontChanged && size != natural) {
        natural = size
        onNatural?(displayedImage == nil ? nil : natural)
      }
    } else if wasRenewed, kind == 2 {
      onNatural?(natural)
    }
    #if COLOUR_SCOPES
      applyImageTint()
    #endif
    updateMode()
    if kind != 2 {
      requestIfSized(changed || refit, in: initialSize ?? bounds.size)
    }
  }
  override func layoutSubviews() {
    if let (background, photo) = backdrop {
      rebindEdgeBands(self, imageEdges, background, photo, &edgeBindings)
    }
    super.layoutSubviews()
    #if VECTORS
      if kind == 2, !source.isEmpty, let icon = template(bounds.size), displayedImage !== icon {
        displayedImage = icon
      }
    #endif
    if kind != 2 { requestIfSized(false, in: bounds.size) }
    updateMode()
    updateBorrowedPicture(self)
  }
  func refreshStandIn() {
    updateMode()
    refreshBitmap()
    #if UNIFORM
      if let given = uniformPicture { uniformPages(self)?.give(given.source, given.image) }
    #endif
  }
  private func updateMode() {
    let mode: UIView.ContentMode
    switch fit {
    // The slot aligns titles. UIKit draws its configured symbol at its own size.
    case 2 where listSymbol && displayedImage?.isSymbolImage == true: mode = .center
    case 2: mode = .scaleAspectFit
    case 3: mode = .scaleAspectFill
    case 4: mode = .center
    case 5:
      let natural = standIn(self)?.1 ?? self.natural
      mode =
        natural.width <= bounds.width && natural.height <= bounds.height ? .center : .scaleAspectFit
    default: mode = displayedImage?.isSymbolImage == true ? .scaleAspectFit : .scaleToFill
    }
    let changed = contentMode != mode
    if changed { contentMode = mode }
    if imageBlur != nil && (changed || bounds.size != lastBlurBounds) { refreshBitmap() }
    if let backdrop, backdrop.1.contentMode != mode { backdrop.1.contentMode = mode }
    let clip = ((fit == 3 || fit == 4) && backdrop == nil) || hasCornerClip
    if clipsToBounds != clip { clipsToBounds = clip }
  }
  private func requestIfSized(_ changed: Bool, in points: CGSize) {
    guard let loader = loader, !source.isEmpty else { return }
    let deferLoad = lazyLoading && loadPriority == .behind && kind == 0 && displayedImage == nil
    deferredLazySize = deferLoad ? points : nil
    if deferLoad { return }
    let scale = window?.screen.scale ?? UIScreen.main.scale
    #if UNIFORM
      let (fit, size) = (Self.wholeFit, ImagePixels.whole)
    #else
      let size = CGSize(
        width: max(1, ceil((points.width > 0 ? points.width : 512) * scale)),
        height: max(1, ceil((points.height > 0 ? points.height : 512) * scale)))
    #endif
    // A fade without a placeholder still times the request while the previous image shows.
    defer { awaitPicture(self, size, fit, scale) }
    guard changed || size != pixels else { return }
    if kind == 0 {
      notifyImageMountRequested(from: pixels, to: size, replacing: interest != nil)
    }
    pixels = size
    identity = UUID()
    let expected = identity
    let finish: (Result<LoadedImage, Error>) -> Void = { [weak self] result in
      guard let self = self, self.identity == expected else {
        return
      }
      self.interest = nil
      self.assetInterest = nil
      if case .success = result { pictureArrived(self) }
      switch result {
      case .success(let loaded):
        self.displayedImage = loaded.image
        #if COLOUR_SCOPES
          self.applyImageTint()
        #else
          self.tintColor =
            self.kind == 1 || self.displayedImage?.renderingMode == .alwaysTemplate
            ? self.authoredTint : nil
        #endif
        self.natural = loaded.natural
        self.decodedOnMain = loaded.decodedOnMain
        if self.fit == 5 { self.updateMode() }
        self.onNatural?(loaded.natural)
      case .failure(let error):
        guard (error as? URLError)?.code != .cancelled,
          (error as NSError).code != NSURLErrorCancelled
        else { return }
        if cacheOnlyImage(self.kind) {
          self.clearLoadFailure()
          self.displayedImage = nil
          self.natural = .zero
          self.onNatural?(nil)
          return
        }
        self.onNatural?(nil)
        #if DEVELOPMENT
          self.loadFailure = error.localizedDescription
        #endif
        NSLog("Exact refused image: %@; check the source and response", error.localizedDescription)
      }
    }
    if kind == 0, let url = URL(string: source) {
      if let (old, ticket) = interest {
        loader.cancel(old, ticket)
      }
      // A decoded hit can finish and bind another source before load returns.
      interest = (url, expected)
      loader.load(
        url, pixels: size, fit: fit, scale: scale, priority: loadPriority, ticket: expected,
        done: finish)
    } else if cacheOnlyImage(kind) {
      if let (key, ticket) = assetInterest { loader.cancelAsset(key, ticket) }
      guard let url = URL(string: source) else {
        return finish(.failure(URLError(.badURL)))
      }
      let read = loader.loadCachedRemote(
        url, pixels: size, fit: fit, scale: scale, priority: loadPriority, done: finish)
      if identity == expected { assetInterest = read }
    } else if kind == 1 {
      if let (key, ticket) = assetInterest { loader.cancelAsset(key, ticket) }
      assetInterest = loader.loadAsset(
        source, pixels: size, fit: fit, priority: loadPriority, done: finish)
    } else if kind == 0 {
      onNatural?(nil)
    }
  }
  #if DEVELOPMENT
    func readback() -> [String: Any] {
      [
        "loadFailure": loadFailure, "source": source, "kind": kind, "fit": fit,
        "natural": [natural.width, natural.height],
        "imageTrait": accessibilityTraits.contains(.image),
        "class": String(describing: type(of: self)),
        "frame": [frame.minX, frame.minY, frame.width, frame.height],
        "mode": contentMode.rawValue, "clips": clipsToBounds, "accessible": isAccessibilityElement,
        "label": accessibilityLabel ?? "", "hasImage": displayedImage != nil,
        "pixelWidth": displayedImage?.cgImage?.width ?? 0,
        "pixelHeight": displayedImage?.cgImage?.height ?? 0,
        "decodeMain": decodedOnMain, "renderingMode": displayedImage?.renderingMode.rawValue ?? -1,
        "tintRed": tintColor == .red,
      ]
    }
  #endif
}

@MainActor @inline(__always)
func mountImageEdges<T: UIView>(_: T, _: UInt32) -> (UIView, UIImageView)? { nil }

@inline(__always) private func rebindEdgeBands<T>(
  _: UIView, _: T, _: UIView, _: UIView, _: inout [NSLayoutConstraint]
) {}

@MainActor func resolvedSceneImage(_ view: UIImageView) -> UIImage? {
  if let scene = view as? SceneImageView { return scene.displayedImage }
  return view.image
}

#if UNIFORM
  /// The drawing of the window that a view is in.
  @MainActor private func uniformPages(_ view: UIView) -> UniformPages? {
    let above = sequence(first: view, next: \.superview).lazy
    return above.compactMap { $0 as? SessionView }.first.flatMap(UniformPages.of)
  }

  /// Has the renderer fade the picture of an image in.
  @MainActor func fadesDrawing(_ view: SceneImageView, _ seconds: Float) -> Bool {
    uniformPages(view)?.arrives(UInt32(view.tag), in: seconds)
    return true
  }
#endif

@inline(__always) private func standIn<T>(_: T) -> (UIImage, CGSize, String)? { nil }
@inline(__always) private func clearArrival<T>(_: T) {}
@inline(__always) private func awaitPicture<T>(_: T, _: CGSize, _: UInt32, _: CGFloat) {}
@inline(__always) private func pictureArrived<T>(_: T) {}

@inline(__always) private func wantsStandIn<T>(_: T) -> Bool { false }
