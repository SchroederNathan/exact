import UIKit

extension SceneBox {
  // Hits, previews and visible rectangles follow the authored clip even when
  // Core Animation can draw the children without a mask.
  override var clipsToBounds: Bool {
    get { super.clipsToBounds || roundedClip }
    set { super.clipsToBounds = newValue }
  }

  fileprivate var roundedClip: Bool {
    guard layer.cornerRadius > 0, layer.mask == nil, boxEdgeContent(self) === self,
      let id = UInt32(exactly: tag),
      let _: ExactSceneClipRect = host?.snapshot?.row(id, .cliprect)
    else { return false }
    return true
  }
}

private func boxEdgeContent(_ view: some UIView) -> UIView { view }
private func hasActiveHatch(_: some UIView, _: UIView) -> Bool { false }
@inline(__always) private func looseLeading<T>(_: T) -> Bool { false }
private func hasHoverLook<T>(_: T, _: UInt32) -> Bool { false }

@MainActor func settleRoundedClips(
  _ host: SessionView, _ touched: Set<UInt32>, _ ancestors: Set<UInt32> = [],
  _ frames: Set<UInt32> = [], _ revision: Revision? = nil
) {
  guard let scene = host.snapshot else { return }
  func settle(_ id: UInt32) {
    guard let box = host.views[id] as? SceneBox, box.roundedClip,
      box.layer.maskedCorners == [
        .layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner,
      ]
    else { return }
    let needsMask = !paintFits(box, id, host, scene)
    if box.layer.masksToBounds != needsMask { box.layer.masksToBounds = needsMask }
  }
  for id in touched { settle(id) }
  for id in ancestors where !touched.contains(id) { settle(id) }

  // Pixel snapping and transform-only revisions can move a child without restyling it.
  var visited = Set<UInt32>()
  func changed(_ id: UInt32) {
    var next: UInt32? = id
    while let at = next, !ancestors.contains(at), !touched.contains(at), visited.insert(at).inserted
    {
      settle(at)
      next = UInt32(exactly: scene.parent(at))
    }
  }
  for id in frames { changed(id) }
  #if NATIVE_HINTS
    guard let revision else { return }
    for row in revision.transforms { changed(row.node) }
    for row in revision.positions { changed(row.node) }
    for row in revision.removals where row.table == SceneTable.transform.rawValue {
      changed(UInt32(truncatingIfNeeded: row.key))
    }
  #endif
}

@MainActor private func paintFits(
  _ box: SceneBox, _ root: UInt32, _ host: SessionView, _ scene: Snapshot
) -> Bool {
  let bounds = box.bounds
  let radius = box.layer.cornerRadius
  guard box.superview != nil, bounds.size == scene.node(root)?.frame.size,
    radius <= min(bounds.width, bounds.height) / 2, scene.firstChild(root) != nil
  else { return false }
  // The middle bands admit full-width rows. The inset rectangle also admits
  // padding narrower than the radius, with a pixel to spare at each curve.
  let inset = radius / 2 + 1 / max(1, box.traitCollection.displayScale)
  let inner = bounds.insetBy(dx: inset, dy: inset)
  let horizontal = bounds.insetBy(dx: radius, dy: 0)
  let vertical = bounds.insetBy(dx: 0, dy: radius)
  var pending = [root]
  var unaccounted = 0
  while let id = pending.popLast() {
    guard let node = scene.node(id),
      node.flags & (SceneFlag.scrolls | SceneFlag.stickyTopHeader) == 0
    else { return false }
    #if NATIVE_HINTS
      // An idle policy can take the layer without publishing another revision.
      if scene.row(id, .transform) as ExactSceneTransform? != nil
        || scene.row(id, .keyframeanim) as ExactSceneKeyframeAnim? != nil
        || scene.row(id, .gesture) as ExactSceneGesture? != nil
        || scene.row(id, .pressfeedback) as ExactScenePressFeedback? != nil
        || scene.row(id, .boxshadow) as ExactSceneBoxShadow? != nil
        || scene.row(id, .material) as ExactSceneMaterial? != nil
        || scene.row(id, .foregroundblur) as ExactSceneForegroundBlur? != nil
        || scene.row(id, .reorder) as ExactSceneReorder? != nil
      {
        return false
      }
    #endif
    #if IMAGES
      let image: ExactSceneImageStyle? = scene.row(id, .imagestyle)
      let source: ExactSceneImageSource? = scene.row(id, .imagesource)
      if source?.kind == 2 || (image?.fit ?? 0) > 2 || (image?.extend ?? 0) != 0 { return false }
    #endif
    pending.append(contentsOf: scene.children(id))
    let paint: ExactScenePaint? = scene.row(id, .paint)
    guard let view = host.views[id] else {
      if node.kind != SceneKind.box.rawValue || paint != nil { return false }
      continue
    }
    let layer = view.layer
    guard view.isDescendant(of: box), !hasActiveHatch(host, view), !hasHoverLook(scene, id),
      layer.cornerCurve == .circular || layer.cornerRadius == 0,
      CATransform3DIsIdentity(layer.transform), CATransform3DIsIdentity(layer.sublayerTransform),
      layer.animationKeys()?.isEmpty != false, layer.shadowOpacity == 0
    else { return false }
    unaccounted += layer.sublayers?.count ?? 0
    if id != root { unaccounted -= 1 }
    switch SceneKind(rawValue: node.kind) {
    case .box:
      guard type(of: view) == SceneBox.self, boxEdgeContent(view) === view else { return false }
      if id == root { continue }
      if paint == nil && layer.backgroundColor == nil && layer.contents == nil { continue }
    case .text:
      guard let label = view as? UILabel, label.shadowColor == nil else { return false }
      #if TYPOGRAPHY || NATIVE_HINTS
        if let style: ExactSceneTextStyle = scene.row(id, .textstyle), style.line_height_set != 0,
          CGFloat(style.line_height) < label.font.lineHeight, !looseLeading(style.line_height)
        {
          return false
        }
      #endif
    #if IMAGES
      case .image:
        guard let image = view as? UIImageView,
          [.scaleToFill, .scaleAspectFit].contains(image.contentMode)
        else { return false }
    #endif
    default: return false
    }
    let frame = view.convert(view.bounds, to: box)
    guard inner.contains(frame) || horizontal.contains(frame) || vertical.contains(frame) else {
      return false
    }
  }
  // An outline, an independent paint layer or a departing child's snapshot
  // can still be on screen without a corresponding view in this revision.
  return unaccounted == 0
}
