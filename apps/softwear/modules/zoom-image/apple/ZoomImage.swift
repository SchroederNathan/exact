import ExactAppModules
#if os(macOS)
import AppKit
#else
import UIKit
#endif

final class ZoomImageModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [ZoomImage.tag: ZoomImage.factory { _, events in ZoomImage(events: events) }]
  }
}

private final class ZoomImage: LocalZoomImage_ZoomImage {
  private let zoom = ZoomView(frame: .zero)
  private var source = ""

  override var view: ExactNativeView { zoom }

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    #if !os(macOS)
    zoom.pulledDown = { [weak self] in try? self?.emitDismissed() }
    #endif
  }

  override func update(_ props: Props) {
    guard props.source != source, let root = Bundle.main.resourceURL else { return }
    source = props.source
    let path = root.appendingPathComponent(source).path
    #if os(macOS)
    zoom.magnification = 1
    zoom.photo.image = NSImage(contentsOfFile: path)
    #else
    zoom.image = UIImage(contentsOfFile: path)
    #endif
  }
}

#if os(macOS)
private final class ZoomView: NSScrollView {
  let photo = NSImageView()

  override init(frame: NSRect) {
    super.init(frame: frame)
    drawsBackground = false
    allowsMagnification = true
    minMagnification = 1
    maxMagnification = 4
    hasVerticalScroller = true
    hasHorizontalScroller = true
    autohidesScrollers = true
    photo.imageScaling = .scaleProportionallyUpOrDown
    photo.setAccessibilityLabel("Product photo")
    documentView = photo
    let double = NSClickGestureRecognizer(target: self, action: #selector(doubleClicked(_:)))
    double.numberOfClicksRequired = 2
    addGestureRecognizer(double)
  }

  required init?(coder: NSCoder) { nil }

  override func layout() {
    super.layout()
    // AppKit magnifies the document relative to the unzoomed viewport.
    let size = contentView.bounds.size
    photo.setFrameSize(
      NSSize(width: size.width * magnification, height: size.height * magnification))
  }

  @objc private func doubleClicked(_ gesture: NSClickGestureRecognizer) {
    setMagnification(magnification > 1.001 ? 1 : 2.5, centeredAt: gesture.location(in: photo))
  }
}

#else
private final class ZoomView: UIScrollView, UIScrollViewDelegate {
  let imageView = UIImageView()
  var pulledDown: (() -> Void)?
  private var fitted = CGSize.zero

  override init(frame: CGRect) {
    super.init(frame: frame)
    delegate = self
    minimumZoomScale = 1
    maximumZoomScale = 4
    bouncesZoom = true
    alwaysBounceVertical = true
    showsVerticalScrollIndicator = false
    showsHorizontalScrollIndicator = false
    contentInsetAdjustmentBehavior = .never
    backgroundColor = .clear
    imageView.contentMode = .scaleAspectFit
    addSubview(imageView)
    let double = UITapGestureRecognizer(target: self, action: #selector(doubleTapped(_:)))
    double.numberOfTapsRequired = 2
    addGestureRecognizer(double)
  }

  required init?(coder: NSCoder) { nil }

  var image: UIImage? {
    get { imageView.image }
    set {
      imageView.image = newValue
      zoomScale = 1
      setNeedsLayout()
    }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard let image = imageView.image, bounds.width > 0, bounds.height > 0 else { return }
    let scale = min(bounds.width / image.size.width, bounds.height / image.size.height)
    let next = CGSize(width: image.size.width * scale, height: image.size.height * scale)
    if next != fitted {
      fitted = next
      let zoom = zoomScale
      zoomScale = 1
      imageView.frame = CGRect(origin: .zero, size: fitted)
      contentSize = fitted
      zoomScale = zoom
    }
    centerImage()
  }

  private func centerImage() {
    let dx = max(0, (bounds.width - contentSize.width) / 2)
    let dy = max(0, (bounds.height - contentSize.height) / 2)
    contentInset = UIEdgeInsets(top: dy, left: dx, bottom: dy, right: dx)
  }

  func viewForZooming(in scrollView: UIScrollView) -> UIView? { imageView }
  func scrollViewDidZoom(_ scrollView: UIScrollView) { centerImage() }

  func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate decelerate: Bool) {
    guard zoomScale <= 1.001 else { return }
    if contentOffset.y + contentInset.top < -90 { pulledDown?() }
  }

  @objc private func doubleTapped(_ g: UITapGestureRecognizer) {
    if zoomScale > 1.001 {
      setZoomScale(1, animated: true)
      return
    }
    let at = g.location(in: imageView)
    let scale: CGFloat = 2.5
    let size = CGSize(width: bounds.width / scale, height: bounds.height / scale)
    let origin = CGPoint(x: at.x - size.width / 2, y: at.y - size.height / 2)
    zoom(to: CGRect(origin: origin, size: size), animated: true)
  }
}

#endif
