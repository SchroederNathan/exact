import UIKit

// UIKit lays out a covered header's children at zero size. Use the scene's
// paint and the decoded picture, never the hidden view's frame.
private struct BarFace: Equatable {
  static let edge: CGFloat = 36
  let fill: UIColor
  let radius: CGFloat
  let scale: CGFloat
  let picture: UIImage?
  let mode: UIView.ContentMode
  let ink: UIColor
  let text: String
  let font: UIFont

  @MainActor
  init?(_ host: SessionView, _ id: UInt32) {
    guard let scene = host.snapshot else { return nil }
    let children = scene.children(id)
    guard children.count == 1, let box = children.first,
      scene.node(box)?.kind == SceneKind.box.rawValue,
      let paint: ExactScenePaint = scene.row(box, .paint),
      host.views[box]?.isHidden != true
    else { return nil }
    let parts = scene.children(box)
    guard parts.count == 1, let part = parts.first, let view = host.views[part], !view.isHidden
    else { return nil }
    let r = paint.top_left_x
    guard r == paint.top_left_y, r == paint.top_right_x, r == paint.top_right_y,
      r == paint.bottom_left_x, r == paint.bottom_left_y,
      r == paint.bottom_right_x, r == paint.bottom_right_y
    else { return nil }
    let traits = host.traitCollection
    fill = host.packedColour(paint.background_light, paint.background_dark)
    guard fill.cgColor.alpha > 0 else { return nil }
    radius = min(Self.edge / 2, CGFloat(max(0, r)))
    scale = max(1, traits.displayScale)
    if let image = view as? UIImageView {
      picture = resolvedSceneImage(image)
      mode = image.contentMode
      ink = image.tintColor.resolvedColor(with: traits)
      text = ""
      font = .systemFont(ofSize: 15)
    } else if let label = view as? UILabel, scene.node(part)?.kind == SceneKind.text.rawValue,
      let value = label.text, !value.isEmpty
    {
      picture = nil
      mode = .center
      ink = label.textColor.resolvedColor(with: traits)
      text = value
      font = label.font
    } else {
      return nil
    }
  }

  private func fitted(_ size: CGSize, in rect: CGRect) -> CGRect {
    guard size.width > 0, size.height > 0 else { return .zero }
    let factor: CGFloat
    switch mode {
    case .scaleAspectFit: factor = min(rect.width / size.width, rect.height / size.height)
    case .scaleAspectFill: factor = max(rect.width / size.width, rect.height / size.height)
    case .center: factor = 1
    default: return rect
    }
    let w = size.width * factor
    let h = size.height * factor
    return CGRect(x: rect.midX - w / 2, y: rect.midY - h / 2, width: w, height: h)
  }

  @MainActor
  func render() -> UIImage {
    let format = UIGraphicsImageRendererFormat()
    format.scale = scale
    let rect = CGRect(x: 0, y: 0, width: Self.edge, height: Self.edge)
    return UIGraphicsImageRenderer(bounds: rect, format: format).image { ctx in
      UIBezierPath(roundedRect: rect, cornerRadius: radius).addClip()
      fill.setFill()
      ctx.fill(rect)
      if let picture {
        let image =
          picture.renderingMode == .alwaysTemplate
          ? picture.withTintColor(ink, renderingMode: .alwaysOriginal) : picture
        image.draw(in: fitted(image.size, in: rect))
      } else if !text.isEmpty {
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink]
        let size = text.size(withAttributes: attrs)
        text.draw(
          at: CGPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2),
          withAttributes: attrs)
      }
    }.withRenderingMode(.alwaysOriginal)
  }
}

private final class BadgeButton: ProjectedBarButton {
  var faceCache: (title: String?, image: UIImage?, face: BarFace)?
}

@MainActor func chromeButton(_: SessionView) -> ProjectedBarButton { BadgeButton() }

// Keep the highlighted button while its spoken action changes.
@MainActor
func relabelBadge(
  _ prior: ChromeBarSignature, _ next: ChromeBarSignature, _ cache: ChromeBarCache,
  _ owned: () -> Bool
) -> Bool {
  guard let (id, before, after) = prior.changedSpec(to: next),
    let item = cache.itemsByNode[id] as? BadgeButton, item.faceCache != nil,
    item.primaryAction != nil, item.menu == nil, owned()
  else { return false }
  let (oldTitle, oldSymbol, _) = decodeChromeItemSpec(before)
  let (title, symbol, label) = decodeChromeItemSpec(after)
  guard oldTitle == title, oldSymbol.isEmpty, symbol.isEmpty, !label.isEmpty else { return false }
  item.faceCache?.title = title.isEmpty ? label : title
  item.accessibilityLabel = label
  return true
}

// A plan without materials omits GlassHost and the material table.
@inline(__always) private func barHasGlass<T: UIView>(_: T, _: UInt32) -> Bool { false }

@MainActor
func projectChromeBadge(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) {
  guard item.customView == nil else { return }
  let face = BarFace(host, id)
  if #available(iOS 26, *) {
    // The bar supplies the glass itself. A filled face without glass needs
    // only its image. A glass button keeps its own capsule beside a group.
    let glass = barHasGlass(host, id)
    let hides = face != nil && !glass
    if item.hidesSharedBackground != hides { item.hidesSharedBackground = hides }
    if item.sharesBackground == glass { item.sharesBackground = !glass }
  }
  guard let item = item as? BadgeButton else { return }
  let old = item.faceCache
  guard let face else {
    if let old {
      item.image = old.image
      item.title = old.title
      item.faceCache = nil
    }
    return
  }
  guard old?.face != face else { return }
  item.faceCache = old.map { ($0.title, $0.image, face) } ?? (item.title, item.image, face)
  item.title = nil
  item.image = face.render()
}

@MainActor
func refreshChromeBadges(_ host: SessionView, _ touched: Set<UInt32>?, _ ancestors: Set<UInt32>?) {
  for (id, item) in host.projectedBarItems
  where touched == nil || touched?.contains(id) == true || ancestors?.contains(id) == true {
    projectChromeBadge(host, id, item)
  }
}

@MainActor
func refreshChromeImage(_ host: SessionView, _ id: UInt32, _ generation: UInt32) {
  guard let scene = host.snapshot, scene.node(id)?.generation == generation,
    let box = UInt32(exactly: scene.parent(id)), let button = UInt32(exactly: scene.parent(box)),
    let item = host.projectedBarItems[button]
  else { return }
  projectChromeBadge(host, button, item)
}

@MainActor @inline(__always)
private func resolvedSceneImage<T: UIImageView>(_ view: T) -> UIImage? { view.image }
