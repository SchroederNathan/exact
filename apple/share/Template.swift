import UIKit

func templateScale(_ snapshot: Snapshot, _ id: UInt32) -> CGFloat? {
  guard let site: ExactSceneSite = snapshot.row(id, .site), site.grouped_edges & 256 == 0
  else { return nil }
  let scale = site.grouped_edges >> 14 & 3
  return scale == 0 ? nil : CGFloat(scale)
}

/// Descendants use this view as their ordinary placement parent. The root
/// itself never joins the window, even for the frame in which it is shared.
@MainActor func detachTemplate(_ host: SessionView, _ id: UInt32) -> Bool {
  guard let scene = host.snapshot, templateScale(scene, id) != nil else { return false }
  if let view = host.views[id], let node = scene.node(id) {
    view.removeFromSuperview()
    view.accessibilityElementsHidden = true
    view.bounds = CGRect(origin: .zero, size: node.frame.size)
  }
  return true
}

@MainActor func templateRenderer(
  _ host: SessionView, _ id: UInt32, _ scale: CGFloat, ready: (UIView) -> Bool
) -> (() -> UIImage)? {
  func loaded(_ view: UIView) -> Bool {
    ready(view) && view.subviews.allSatisfy(loaded)
  }
  guard let view = host.views[id], view.superview == nil, !view.bounds.isEmpty else { return nil }
  let width = ceil(view.bounds.width * scale)
  let height = ceil(view.bounds.height * scale)
  guard width <= 16384, height <= 16384, width * height <= 16_777_216, loaded(view)
  else { return nil }
  return {
    let traits = UITraitCollection(traitsFrom: [
      host.traitCollection, UITraitCollection(displayScale: scale),
    ])
    if #available(iOS 17, *) {
      view.traitOverrides.userInterfaceStyle = traits.userInterfaceStyle
      view.traitOverrides.preferredContentSizeCategory = traits.preferredContentSizeCategory
      view.traitOverrides.displayScale = scale
      view.updateTraitsIfNeeded()
    } else {
      view.overrideUserInterfaceStyle = traits.userInterfaceStyle
    }
    let format = UIGraphicsImageRendererFormat.preferred()
    format.scale = scale
    let drawn = host.drawnPicture(id, view.bounds.size, scale, whole: true)
    return UIGraphicsImageRenderer(bounds: view.bounds, format: format).image { output in
      drawn?.draw(at: view.bounds.origin)
      traits.performAsCurrent {
        view.layoutIfNeeded()
        var restore: [() -> Void] = []
        prepareLayers(view.layer, scale, &restore)
        view.layer.render(in: output.cgContext)
        for undo in restore.reversed() { undo() }
      }
    }
  }
}

/// CALayer.render draws in array order even when siblings have different z positions.
@MainActor private func prepareLayers(
  _ layer: CALayer, _ scale: CGFloat, _ restore: inout [() -> Void]
) {
  if let view = layer.delegate as? UIView, view.contentScaleFactor != scale {
    let previous = view.contentScaleFactor
    restore.append { view.contentScaleFactor = previous }
    view.contentScaleFactor = scale
  }
  guard let children = layer.sublayers else { return }
  if children.contains(where: { $0.zPosition != 0 }) {
    restore.append { layer.sublayers = children }
    layer.sublayers = children.sorted { $0.zPosition < $1.zPosition }
  }
  for child in children { prepareLayers(child, scale, &restore) }
}
