import UIKit

@MainActor
func drawDisplayedExit(
  _ view: UIView, over paint: CALayer?, from presented: CALayer?, bounds: CGRect,
  in context: CGContext
) -> Bool {
  // Layer rendering omits shadows and the backdrop behind a scroll-edge title.
  func needsDisplayCapture(_ layer: CALayer) -> Bool {
    if layer.shadowOpacity > 0 { return true }
    if #available(iOS 26.0, *), let owner = layer.delegate as? UIView,
      owner.interactions.contains(where: { $0 is UIScrollEdgeElementContainerInteraction })
    {
      return true
    }
    return layer.sublayers?.contains(where: needsDisplayCapture) == true
  }
  guard presented?.bounds == bounds, needsDisplayCapture(view.layer) else { return false }
  paint?.render(in: context)
  let rect = CGRect(origin: .zero, size: bounds.size)
  if view.drawHierarchy(in: rect, afterScreenUpdates: false) { return true }
  // Discard partial pixels before the caller redraws both layers.
  context.clear(rect)
  return false
}
