func macListBase(_ r: ExactSceneTransform, _ size: CGSize) -> CATransform3D {
  let base = CATransform3DMakeTranslation(
    CGFloat(r.tx) + CGFloat(r.tx_pct) * size.width / 100,
    CGFloat(r.ty) + CGFloat(r.ty_pct) * size.height / 100, 0)
  let turn = CATransform3DRotate(base, r.planarAngle * .pi / 180, 0, 0, 1)
  return CATransform3DScale(turn, r.factors.x, r.factors.y, 1)
}

@MainActor func placeList(_ view: NSView, _ row: ExactSceneTransform?, _ size: CGSize) -> Bool {
  guard let layer = view.layer else { return false }
  guard let r = row, r.has_list != 0 else {
    clearMacList(layer)
    return false
  }
  let centre = CGPoint(x: size.width / 2, y: size.height / 2)
  let scaled = macListBase(r, size)
  let matrix = MotionList(r, centre: centre).applying(to: scaled, replacing: MotionList())
  holdMacList(layer, matrix)
  return true
}

@MainActor func clearMacList(_ layer: CALayer) {
  guard let previous = layer.value(forKey: "exactList") as? NSKeyValueObservation else { return }
  previous.invalidate()
  layer.setValue(nil, forKey: "exactList")
  if macListTransitions { layer.setValue(nil, forKey: "exactFunctions") }
  layer.transform = CATransform3DIdentity
}

@MainActor func holdMacList(_ layer: CALayer, _ matrix: CATransform3D) {
  let previous = layer.value(forKey: "exactList") as? NSKeyValueObservation
  if previous != nil, CATransform3DEqualToTransform(layer.transform, matrix) { return }
  previous?.invalidate()
  layer.transform = matrix
  // AppKit resets the backing layer on attachment and frame changes, even
  // when the box needs no repaint. Only a listed box owns this observation.
  let observation = layer.observe(\.transform) { layer, _ in
    if CATransform3DIsIdentity(layer.transform), !CATransform3DIsIdentity(matrix) {
      layer.transform = matrix
    }
  }
  layer.setValue(observation, forKey: "exactList")
}

@MainActor func listHit(_ view: NSView, _ local: CGPoint) -> CGPoint? {
  guard let layer = view.layer, layer.value(forKey: "exactList") != nil else { return local }
  let m = (layer.presentation() ?? layer).transform
  if CATransform3DIsAffine(m) {
    let affine = CATransform3DGetAffineTransform(m)
    guard affine.a * affine.d != affine.b * affine.c else { return nil }
    return local.applying(affine.inverted())
  }
  // Solve for the point on the box (z = 0) after the perspective divide.
  // Inverting the full transform at screen z = 0 would pick a different plane.
  let a = m.m11 - local.x * m.m14
  let b = m.m12 - local.y * m.m14
  let c = m.m21 - local.x * m.m24
  let d = m.m22 - local.y * m.m24
  let x = local.x * m.m44 - m.m41
  let y = local.y * m.m44 - m.m42
  let det = a * d - b * c
  guard abs(det) > CGFloat.ulpOfOne * max(a * a + b * b, c * c + d * d) else { return nil }
  let p = CGPoint(x: (x * d - y * c) / det, y: (y * a - x * b) / det)
  guard p.x.isFinite, p.y.isFinite, p.x * m.m14 + p.y * m.m24 + m.m44 > 0 else { return nil }
  return p
}

@MainActor func listWindowPoint(_ view: NSView, _ point: CGPoint) -> CGPoint? {
  let parent = view.superview
  guard let p = parent.map({ listWindowPoint($0, point) }) ?? point else { return nil }
  return listHit(view, view.convert(p, from: parent))
}

class MacListView: NSView {
  override func accessibilityFrame() -> NSRect {
    projectedFrame() ?? super.accessibilityFrame()
  }
}

extension NSView {
  func projectedFrame(_ region: NSRect? = nil) -> NSRect? {
    guard let window, let page = window.contentView,
      let root = page.layer, let layer
    else { return nil }
    var ancestor: CALayer? = layer
    while let current = ancestor, current !== root {
      if current.value(forKey: "exactList") != nil {
        let rect: CGRect
        if let live = layer.presentation(), let target = root.presentation() {
          rect = live.convert(region ?? live.bounds, to: target)
        } else {
          rect = layer.convert(region ?? layer.bounds, to: root)
        }
        return window.convertToScreen(page.convert(rect, to: nil))
      }
      ancestor = current.superlayer
    }
    return nil
  }
}
