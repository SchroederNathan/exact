#if os(macOS)
  import AppKit
  typealias ArrivalImage = CGImage
  typealias ArrivalLoad = MacLoadedImage
#else
  import UIKit
  typealias ArrivalImage = UIImage
  typealias ArrivalLoad = LoadedImage
#endif

// Only a view waiting for a picture owns a second interest. Its lifetime also
// identifies the request when a row changes hands during a decode.
@MainActor
private final class ImageArrival {
  static let key = Unmanaged.passUnretained(ImageArrival.self as AnyObject).toOpaque()
  let name: String
  var fade: Float
  var started: CFTimeInterval?
  var cancel: (() -> Void)?
  var bitmap: (ArrivalImage, CGSize)?

  init(_ name: String, _ fade: Float) {
    (self.name, self.fade) = (name, fade)
  }

  deinit {
    guard let cancel else { return }
    if Thread.isMainThread { cancel() } else { DispatchQueue.main.async { cancel() } }
  }
}

extension SceneImageView {
  fileprivate var arrival: ImageArrival? {
    get { objc_getAssociatedObject(self, ImageArrival.key) as? ImageArrival }
    set {
      objc_setAssociatedObject(self, ImageArrival.key, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  func prepareArrival(_ source: String, _ kind: UInt32, _ name: String, _ fade: Float) {
    #if os(macOS)
      let same = photoSource.utf8.elementsEqual(source.utf8) && loadedKind == kind
      if same && currentImage != nil { return }
    #else
      let same = symbolSource.utf8.elementsEqual(source.utf8) && loadedKind == kind
      if same && displayedImage != nil { return }
    #endif
    if same, let arrival, arrival.name.utf8.elementsEqual(name.utf8) {
      arrival.fade = fade
      return
    }
    let started = same ? arrival?.started : nil
    #if !os(macOS)
      let painted = arrival?.bitmap != nil
    #endif
    clearArrival(self)
    #if !os(macOS)
      if painted { refreshStandIn() }
    #endif
    guard !source.isEmpty, kind != 2, !name.isEmpty || fade > 0 else { return }
    let next = ImageArrival(name, fade)
    next.started = started
    arrival = next
  }

  fileprivate var arrivalLayer: CALayer {
    #if os(macOS)
      imageLayer
    #else
      symbolFace.layer
    #endif
  }
}

@MainActor func clearArrival(_ view: SceneImageView) {
  view.arrival = nil
  view.arrivalLayer.removeAnimation(forKey: "transition")
}

/// The picture that shows until the view's own is there, with its natural size and its source.
@MainActor func standIn(_ view: SceneImageView) -> (ArrivalImage, CGSize, String)? {
  view.arrival.flatMap { arrival in arrival.bitmap.map { ($0, $1, arrival.name) } }
}

@MainActor func wantsStandIn(_ view: SceneImageView) -> Bool { view.arrival?.name.isEmpty == false }

// Both loaders call back synchronously on a decoded hit. Only a miss gets here
// with a pending arrival.
@MainActor func awaitPicture(
  _ view: SceneImageView, _ pixels: CGSize, _ fit: UInt32, _ scale: CGFloat
) {
  guard let state = view.arrival, let loader = view.loader else { return }
  if state.started == nil { state.started = CACurrentMediaTime() }
  guard !state.name.isEmpty, state.cancel == nil, state.bitmap == nil else { return }
  let done: (Result<ArrivalLoad, Error>) -> Void = { [weak view, weak state] result in
    guard let view, let state, view.arrival === state, case .success(let loaded) = result else {
      return
    }
    #if os(macOS)
      state.bitmap = (loaded.cgImage, loaded.natural)
      view.applyImageLayer()
    #else
      state.bitmap = (loaded.image, loaded.natural)
      view.refreshStandIn()
    #endif
  }
  let name = state.name
  let address = name.drop(while: \.isWhitespace)
  let prefix = address.prefix(8).lowercased()
  if prefix == "https://" || prefix.hasPrefix("http://"), let url = URL(string: String(address)) {
    #if os(macOS)
      let ticket = loader.loadRemote(url, pixels: pixels, fit: fit, done: done)
      state.cancel = { [weak loader] in loader?.cancel(url, ticket, kind: 0) }
    #else
      let ticket = loader.load(
        url, pixels: pixels, fit: fit, scale: scale, priority: view.loadPriority, done: done)
      state.cancel = { [weak loader] in loader?.cancel(url, ticket) }
    #endif
  } else {
    #if os(macOS)
      state.cancel = {}
      loader.loadBundledAsset(name, pixels: pixels, fit: fit, done: done)
    #else
      if let (key, ticket) = loader.loadAsset(
        name, pixels: pixels, fit: fit, priority: view.loadPriority, done: done)
      {
        state.cancel = { [weak loader] in loader?.cancelAsset(key, ticket) }
      }
    #endif
  }
}

@MainActor func pictureArrived(_ view: SceneImageView) {
  guard let state = view.arrival else { return }
  view.arrival = nil
  guard let start = state.started, state.fade > 0, state.fade.isFinite else { return }
  #if os(macOS)
    let reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
  #else
    let reduced = UIAccessibility.isReduceMotionEnabled
  #endif
  guard shouldFadeImage(after: CACurrentMediaTime() - start, reduced: reduced) else { return }
  if fadesDrawing(view, state.fade / 1000) { return }
  let transition = CATransition()
  transition.type = .fade
  transition.duration = Double(state.fade) / 1000
  view.arrivalLayer.add(transition, forKey: "transition")
}

// An app that the uniform renderer draws links the concrete overload.
@inline(__always) private func fadesDrawing<T>(_: T, _: Float) -> Bool { false }

func shouldFadeImage(after elapsed: CFTimeInterval, reduced: Bool) -> Bool {
  !reduced && elapsed > 0.05
}
